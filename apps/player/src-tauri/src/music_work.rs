//! Looking albums up at MusicBrainz, behind everything else, and the commands Settings → Online and an album's page
//! use (Plan 9, Round S). The films' shape (`online_work.rs`), without a key.
//!
//! Nothing is asked until the person switches "Look up my music" on (off at first), and never for a folder whose own
//! switch is off. What is sent: an album's artist and title, or the ids its files' tags carry; when those find
//! nothing, the artist and title its folder's name says. After the albums come their artists, by name or by the id an
//! album or a tag gave (`artist_lookup.rs`; their commands are in `artist_work.rs`). `music_lookup.rs` decides what an album is and what is kept; every call waits its turn on the one clock (`musicbrainz::wait_turn`).

use crate::album_pairs;
use crate::artist_lookup::{self, Here, Pair};
use crate::db::Db;
use crate::library::{self, LibTrack, Library};
use crate::music_groups;
use crate::music_lookup::{self, AlbumInfo, Candidate, Ctx, Kept, Own, TagIds};
use crate::music_score::{Mine, MySong};
use crate::musicbrainz::{Edition, Mb};
use crate::names;
use crate::online::{self, Http};
use crate::online_work::{self, PlaceSwitch, Then};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// The setting that switches this on ("1").
pub const SETTING: &str = "music_lookup";
const ANNOUNCE_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
struct Job {
    key: String,
    mine: Mine,
    ids: TagIds,
    want_genres: bool,
    /// Only its edition is asked for again, for its songs' credits (one kept before Round T).
    credits_only: bool,
}

/// What waits to be asked: the albums, then their artists.
#[derive(Clone, Debug, PartialEq)]
enum Work {
    Album(Job),
    Artist(Box<Here>),
}

impl Work {
    fn is_album(&self, key: &str) -> bool {
        matches!(self, Work::Album(j) if j.key == key)
    }
    fn is_artist(&self, key: &str) -> bool {
        matches!(self, Work::Artist(h) if h.key == key)
    }
}

#[derive(Default)]
pub struct Music {
    queue: Mutex<VecDeque<Work>>,
    known: Mutex<HashSet<String>>,
    wake: Condvar,
    started: AtomicBool,
    /// Why lookups stopped, when they did: "offline", or "service" (MusicBrainz has a fault).
    trouble: Mutex<Option<String>>,
    /// Counts the times everything was started over: a worker that rests wakes up, and lets go of what it held.
    round: AtomicU64,
    /// Names that are probably one artist, as the library was read last.
    pairs: Mutex<Vec<Pair>>,
    /// Albums that are probably one, and the keys of those that were made one with another.
    album_pairs: Mutex<Vec<album_pairs::Pair>>,
    also: Mutex<HashSet<String>>,
}

pub fn switched_on(conn: &Connection) -> bool {
    online::setting(conn, SETTING).as_deref() == Some("1")
}

/// What one album's files say, and whether it may be asked about.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub key: String,
    /// As it is asked about; nothing for an album that is never asked about (`music_lookup::said`).
    pub mine: Option<Mine>,
    /// As the library shows it: what a person's own pick is fitted to when the album is never asked about by itself.
    pub shown: Mine,
    pub ids: TagIds,
    pub own: Own,
    /// What the person wrote about it themselves.
    pub edited: crate::music_edits::Words,
    /// None of its files is in a folder whose music is not looked up.
    pub enabled: bool,
    /// Some of its files were not read for their ids and genre yet (`music_tags.rs`): it waits for that.
    pub unread: bool,
}

pub(crate) struct Tagged {
    album_artist: String,
    genre: Option<String>,
    label: Option<String>,
    release: Option<String>,
    group: Option<String>,
    /// The album artist's id, else the song's artist's.
    artist: Option<String>,
    enabled: bool,
    unread: bool,
}

fn file_id(track: &str) -> Option<i64> {
    track.strip_prefix('t')?.parse().ok()
}

/// What the songs' tags say beyond their names, by file; of these files only, when some are given.
fn tagged(conn: &Connection, only: Option<&[i64]>) -> HashMap<i64, Tagged> {
    let ids = serde_json::to_string(only.unwrap_or_default()).unwrap_or_else(|_| "[]".into());
    conn.prepare(
        "SELECT t.file_id, t.album_artist, t.genre, t.label, t.mb_release, t.mb_group, COALESCE(p.music_enabled, 1), t.tags_read = 0 AND f.missing = 0, t.mb_artist
         FROM tracks t JOIN files f ON f.id = t.file_id LEFT JOIN places p ON p.id = f.place_id
         WHERE f.removed_at IS NULL AND (?1 = 0 OR t.file_id IN (SELECT value FROM json_each(?2)))",
    )
    .and_then(|mut st| {
        st.query_map(params![only.is_some(), ids], |r| {
            Ok((r.get(0)?, Tagged { album_artist: r.get::<_, Option<String>>(1)?.unwrap_or_default(), genre: r.get(2)?, label: r.get(3)?, release: r.get(4)?, group: r.get(5)?, enabled: r.get(6)?, unread: r.get(7)?, artist: r.get(8)? }))
        })
        .map(|m| m.flatten().collect())
    })
    .unwrap_or_default()
}

/// What most of `of` files say: the value more than half of them carry.
fn most<'a>(values: impl Iterator<Item = &'a str>, of: usize) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = vec![];
    for v in values {
        match counts.iter_mut().find(|c| c.0 == v) {
            Some(c) => c.1 += 1,
            None => counts.push((v, 1)),
        }
    }
    counts.into_iter().max_by_key(|c| c.1).filter(|c| c.1 * 2 > of).map(|c| c.0.to_string())
}

/// What programs write where no genre is known.
const NO_GENRE: [&str; 6] = ["other", "misc", "miscellaneous", "unknown", "unknown genre", "none"];

/// The genres an album's files name, the most named first, five at most. A tag may hold several ("Folk; Pop"), or
/// say nothing ("Other").
fn genres_of<'a>(tags: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = vec![];
    for g in tags.flat_map(|t| t.split([';', '\0'])).map(str::trim).filter(|g| !g.is_empty() && !NO_GENRE.contains(&g.to_lowercase().as_str())) {
        match counts.iter_mut().find(|c| c.0.eq_ignore_ascii_case(g)) {
            Some(c) => c.1 += 1,
            None => counts.push((g.to_string(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    counts.into_iter().take(5).map(|c| c.0).collect()
}

/// The artists of the library, with what their files' tags say.
fn artists(lib: &Library, said: &HashMap<i64, Tagged>) -> Vec<Here> {
    artist_lookup::gather(lib).into_iter().map(|h| with_tags(h, said)).collect()
}

fn with_tags(mut here: Here, said: &HashMap<i64, Tagged>) -> Here {
    let tags = |ids: &[String]| -> Vec<&Tagged> { ids.iter().filter_map(|id| said.get(&file_id(id)?)).filter(|t| t.enabled).collect() };
    let (own, rest) = (tags(&here.own), tags(&here.rest));
    here.enabled = !own.is_empty() || !rest.is_empty();
    here.unread = own.iter().chain(&rest).any(|t| t.unread);
    let ids: Vec<&str> = own.iter().filter_map(|t| t.artist.as_deref()).collect();
    here.tag = most(ids.iter().copied(), ids.len());
    here.genres = genres_of(here.own.iter().filter_map(|id| said.get(&file_id(id)?)?.genre.as_deref()));
    here
}

/// One artist of the library as it is now, by their name.
pub(crate) fn artist_here(conn: &Connection, lib: &Library, name: &str) -> Option<Here> {
    let key = crate::albums::name_key(name);
    let here = artist_lookup::gather(lib).into_iter().find(|h| h.key == key)?;
    let files: Vec<i64> = here.own.iter().chain(&here.rest).filter_map(|id| file_id(id)).collect();
    Some(with_tags(here, &tagged(conn, Some(&files))))
}

/// What the library's albums say of themselves; of the one with this key only, when one is given.
pub fn facts(conn: &Connection, lib: &Library, only: Option<&str>) -> Vec<Facts> {
    let files: Option<Vec<i64>> = only.map(|key| lib.albums.iter().filter(|a| a.key == key).flat_map(|a| a.track_ids.iter().filter_map(|t| file_id(t))).collect());
    facts_of(conn, lib, only, &tagged(conn, files.as_deref()))
}

fn facts_of(conn: &Connection, lib: &Library, only: Option<&str>, said: &HashMap<i64, Tagged>) -> Vec<Facts> {
    let tracks: HashMap<&str, &LibTrack> = lib.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let albums: Vec<_> = lib.albums.iter().filter(|a| only.is_none_or(|key| a.key == key)).collect();
    let roots: HashSet<String> = conn
        .prepare("SELECT path FROM places")
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0)).map(|m| m.flatten().map(|p| music_groups::folder_key(&p)).collect()))
        .unwrap_or_default();
    albums
        .into_iter()
        .map(|a| {
            let songs: Vec<&LibTrack> = a.track_ids.iter().filter_map(|id| tracks.get(id.as_str()).copied()).collect();
            let tags: Vec<&Tagged> = a.track_ids.iter().filter_map(|id| said.get(&file_id(id)?)).collect();
            let (year, mine_songs) = (songs.iter().find_map(|t| t.year), songs.iter().map(|t| MySong { disc: t.disc, number: t.number, title: t.title.clone(), secs: t.duration }).collect::<Vec<_>>());
            // By the names it shows, the person's own among them: a wrong tag that was put right is looked up right.
            let by: Vec<&str> = if a.artist.is_empty() { tags.iter().map(|t| t.album_artist.as_str()).collect() } else { vec![a.artist.as_str()] };
            let folder = music_groups::album_folder(songs.iter().map(|t| t.path.as_str()), &roots).and_then(|(name, above)| names::from_folder(&name, above.as_deref()));
            // "Unknown Artist" says as much as no artist, and "Unknown Album" is never asked for.
            let by: Vec<&str> = by.into_iter().map(|b| if names::is_filler(b) { "" } else { b }).collect();
            let named = !names::is_filler(&a.title);
            let mine = match music_lookup::said(&a.title, &by, year, mine_songs.clone()).filter(|_| named) {
                Some(mine) => Some(Mine { folder, ..mine }),
                // Files without tags in "Joni Mitchell/1971 - Blue"
                None => folder.filter(|f| (!named || by.iter().all(|b| b.trim().is_empty())) && !a.title.trim().is_empty() && !f.artist.is_empty()).map(|f| Mine {
                    artist: f.artist,
                    title: f.album,
                    year: year.or(f.year),
                    songs: mine_songs.clone(),
                    guessed: true,
                    folder: None,
                }),
            };
            let own_tracks = songs.iter().map(|t| t.id.clone()).zip(mine_songs.iter().cloned()).collect();
            Facts {
                key: a.key.clone(),
                mine,
                shown: Mine { artist: a.artist.clone(), title: a.title.clone(), year, songs: mine_songs, guessed: false, folder: None },
                ids: TagIds { release: most(tags.iter().filter_map(|t| t.release.as_deref()), tags.len()), group: most(tags.iter().filter_map(|t| t.group.as_deref()), tags.len()) },
                own: Own {
                    genres: genres_of(tags.iter().filter_map(|t| t.genre.as_deref())),
                    label: most(tags.iter().filter_map(|t| t.label.as_deref()), 0),
                    songs: a.track_ids.len(),
                    tracks: own_tracks,
                },
                edited: a.own.clone(),
                enabled: tags.iter().all(|t| t.enabled),
                unread: tags.iter().any(|t| t.unread),
            }
        })
        .collect()
}

/// The albums to ask about, in the folders that allow it: those not asked yet and those that got no answer, then
/// those to ask again by their id (a pick whose details are not here yet), then those that are only brought up
/// to date, and last those whose edition was kept before songs had credits (asked for that edition alone, once).
/// What found nothing, what the person said has no match, and what was found are not asked again by themselves.
fn pending(conn: &Connection, all: Vec<Facts>, now: i64) -> Vec<Job> {
    let asked: HashMap<String, (String, i64, bool, Option<i64>)> = conn
        .prepare("SELECT key, state, tried_at, external_id IS NOT NULL, refresh_at FROM music_lookups WHERE kind = 'album'")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    let without_credits = music_lookup::without_credits(conn);
    let (mut first, mut again, mut later, mut last, mut seen) = (vec![], vec![], vec![], vec![], HashSet::new());
    for f in all {
        let Some(mine) = f.mine.filter(|_| f.enabled && !f.unread) else { continue };
        // Two albums of one name and artist are one to MusicBrainz too.
        if !seen.insert(f.key.clone()) {
            continue;
        }
        let (list, credits_only) = match asked.get(&f.key) {
            None => (&mut first, false),
            Some((state, tried_at, has_id, refresh_at)) => match state.as_str() {
                "failed" => (&mut first, false),
                "matched" | "chosen" if *has_id && *tried_at == 0 => (&mut again, false),
                "matched" | "chosen" if *has_id && refresh_at.is_none_or(|at| at <= now) => (&mut later, false),
                "matched" | "chosen" if without_credits.contains(&f.key) => (&mut last, true),
                _ => continue,
            },
        };
        list.push(Job { key: f.key, mine, ids: f.ids, want_genres: f.own.genres.is_empty(), credits_only });
    }
    first.extend(again);
    first.extend(later);
    first.extend(last);
    first
}

pub(crate) fn start(app: &AppHandle) {
    let state = app.state::<Music>();
    if !state.started.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::Builder::new().name("music".into()).spawn(move || worker(app)).ok();
    }
    state.wake.notify_one();
}

/// Called with each library the pages are given: albums and artists not asked about yet are queued.
pub fn after_library(app: &AppHandle, lib: &Library) {
    let state = app.state::<Music>();
    let (jobs, people) = {
        let db = app.state::<Db>();
        let Ok(conn) = db.conn() else { return };
        let _ = music_lookup::search_is_new(&conn);
        if !switched_on(&conn) {
            return;
        }
        let said = tagged(&conn, None);
        let (all, people) = (facts_of(&conn, lib, None, &said), artists(lib, &said));
        // What was asked about albums that left the library goes with them.
        if !all.is_empty() {
            // An album that was made one with another keeps what was asked about it: that is what makes them one.
            let here = all.iter().map(|f| f.key.clone()).chain(lib.albums.iter().flat_map(|a| a.also.iter().cloned())).collect();
            music_lookup::prune(&conn, &here);
            album_pairs::prune(&conn, &here);
        }
        if !people.is_empty() {
            artist_lookup::prune(&conn, &people.iter().map(|h| h.key.as_str()).collect());
        }
        *state.also.lock().unwrap() = lib.albums.iter().flat_map(|a| a.also.iter().cloned()).collect();
        *state.album_pairs.lock().unwrap() = album_pairs::pairs(&conn, lib);
        *state.pairs.lock().unwrap() = artist_lookup::pairs(&conn, &people);
        (pending(&conn, all, crate::db::now()), artist_lookup::pending(&conn, people, crate::db::now()))
    };
    if jobs.is_empty() && people.is_empty() {
        return;
    }
    {
        let mut queue = state.queue.lock().unwrap();
        let mut known = state.known.lock().unwrap();
        // Albums go before the artists that wait already: an artist is known best by their albums.
        let mut at = queue.iter().position(|w| matches!(w, Work::Artist(_))).unwrap_or(queue.len());
        for job in jobs {
            if known.insert(job.key.clone()) {
                queue.insert(at, Work::Album(job));
                at += 1;
            }
        }
        let waiting: HashSet<String> = queue.iter().filter_map(|w| if let Work::Artist(h) = w { Some(h.key.clone()) } else { None }).collect();
        for (name, here) in people {
            if !waiting.contains(&here.key) && known.insert(name) {
                queue.push_back(Work::Artist(Box::new(here)));
            }
        }
    }
    start(app);
}

/// The pages are told: an album has its details now, and its cover may be asked for by what it was matched with.
pub(crate) fn announce(app: &AppHandle) {
    library::forget_covers(app);
    online_work::announce(app);
}

/// Everything waiting is dropped and may be asked again (the switch, a folder's switch or "Look up now").
fn start_over(app: &AppHandle) {
    let state = app.state::<Music>();
    state.round.fetch_add(1, Ordering::SeqCst);
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
    *state.trouble.lock().unwrap() = None;
    state.wake.notify_all();
}

/// After a change in Settings: the pages are told, and the library is read here too, so lookups start at once.
fn restart(app: &AppHandle) {
    start_over(app);
    online_work::announce(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = library::library_get(app).await;
    });
}

fn worker(app: AppHandle) {
    let state = app.state::<Music>();
    let http = Http::new();
    let mb = Mb::new(&http);
    let mut conn: Option<Connection> = None;
    let (mut found, mut misses, mut announced) = (0usize, 0u32, Instant::now());
    loop {
        let (job, round) = {
            let mut queue = state.queue.lock().unwrap();
            loop {
                if let Some(next) = queue.pop_front() {
                    break (next, state.round.load(Ordering::SeqCst));
                }
                if found > 0 {
                    drop(queue);
                    announce(&app);
                    (found, announced) = (0, Instant::now());
                    queue = state.queue.lock().unwrap();
                    continue;
                }
                queue = state.wake.wait(queue).unwrap();
            }
        };
        if conn.is_none() {
            conn = app.state::<Db>().another().ok();
        }
        // Switched off since this was queued: nothing more is asked.
        let Some(db) = conn.as_ref().filter(|c| switched_on(c)) else {
            state.queue.lock().unwrap().clear();
            state.known.lock().unwrap().clear();
            continue;
        };
        let ctx = Ctx { conn: db, mb: &mb };
        let mut freed = vec![];
        let outcome = match &job {
            Work::Album(j) if j.credits_only => music_lookup::credits_again(&ctx, &j.key),
            Work::Album(j) => music_lookup::album(&ctx, &j.key, &j.mine, &j.ids, j.want_genres),
            Work::Artist(here) => artist_lookup::artist(&ctx, here, &mut freed),
        };
        if !freed.is_empty() {
            state.known.lock().unwrap().retain(|k| !freed.contains(k));
        }
        found += (outcome == Ok(Kept::Whole)) as usize;
        let next = online_work::then(&outcome, &mut misses);
        let current = || state.round.load(Ordering::SeqCst) == round;
        if misses == 0 && next == Then::Go {
            *state.trouble.lock().unwrap() = None;
        } else if let Some(trouble) = online_work::trouble_of(&outcome, misses).filter(|_| current()) {
            *state.trouble.lock().unwrap() = Some(trouble.into());
        }
        let wait = match next {
            Then::Go => Duration::ZERO,
            Then::Stop => {
                state.queue.lock().unwrap().clear();
                state.known.lock().unwrap().clear();
                Duration::ZERO
            }
            Then::Leave(wait) => {
                // No answer for this one: tried again another time. An album that was matched before keeps what it has.
                match &job {
                    Work::Album(j) => music_lookup::failed(db, "album", &j.key),
                    Work::Artist(here) => music_lookup::failed(db, artist_lookup::KIND, &here.key),
                }
                wait
            }
            Then::Again(wait) => {
                let mut queue = state.queue.lock().unwrap();
                if current() {
                    queue.push_front(job);
                }
                wait
            }
        };
        if !wait.is_zero() {
            if found > 0 {
                announce(&app);
                (found, announced) = (0, Instant::now());
            }
            online_work::rest(&state.queue, &state.wake, &state.round, round, wait);
        }
        if found > 0 && announced.elapsed() > ANNOUNCE_EVERY {
            announce(&app);
            (found, announced) = (0, Instant::now());
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Commands

/// The "Music" group of Settings → Online.
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "Look up my music" is on.
    pub on: bool,
    /// The folders that hold songs, each with its own switch.
    pub places: Vec<PlaceSwitch>,
    pub matched: u64,
    pub unmatched: u64,
    /// How many albums want a person's look: the unsure and the unfound ones, and two that are probably one.
    pub look: u64,
    /// How many artists are known, and how many want a look: the unsure ones, and names that are probably one artist.
    pub artists: u64,
    pub artist_look: u64,
    pub waiting: u64,
    /// "offline" or "service" (MusicBrainz has a fault), when lookups stopped.
    pub trouble: Option<String>,
}

pub fn status(app: &AppHandle, conn: &Connection) -> Status {
    let places = conn
        .prepare(
            "SELECT p.id, p.path, p.music_enabled FROM places p
             WHERE EXISTS (SELECT 1 FROM files f JOIN tracks t ON t.file_id = f.id WHERE f.place_id = p.id AND f.removed_at IS NULL) ORDER BY p.id",
        )
        .and_then(|mut st| {
            st.query_map([], |r| Ok(PlaceSwitch { id: r.get(0)?, path: library::shown(std::path::Path::new(&r.get::<_, String>(1)?)), enabled: r.get(2)? })).map(|m| m.flatten().collect())
        })
        .unwrap_or_default();
    let state = app.state::<Music>();
    let (matched, unmatched) = music_lookup::counts(conn);
    let waiting = state.queue.lock().unwrap().len() as u64;
    let trouble = state.trouble.lock().unwrap().clone();
    let look = music_lookup::look_count(conn, &state.also.lock().unwrap()) + state.album_pairs.lock().unwrap().len() as u64;
    let (artists, unsure) = artist_lookup::counts(conn);
    let artist_look = unsure + state.pairs.lock().unwrap().len() as u64;
    Status { on: switched_on(conn), places, matched, unmatched, look, artists, artist_look, waiting, trouble }
}

/// Settings → Online: "Look up my music". Switching it on looks up every folder that holds songs; what was found
/// stays when it is switched off.
#[tauri::command]
pub async fn music_set(app: AppHandle, on: bool) -> Result<online_work::Status, String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let was = switched_on(&conn);
        online::set_setting(&conn, SETTING, if on { "1" } else { "0" }).map_err(|e| e.to_string())?;
        if on && !was && online::setting(&conn, "music_lookup_begun").is_none() {
            // The first time: every folder, as the films' switch does. Later a folder's own switch is left as it is.
            conn.execute("UPDATE places SET music_enabled = 1", []).map_err(|e| e.to_string())?;
            online::set_setting(&conn, "music_lookup_begun", "1").map_err(|e| e.to_string())?;
        }
    }
    restart(&app);
    online_work::status(&app)
}

/// A music folder's own switch.
#[tauri::command]
pub async fn music_set_place(app: AppHandle, place_id: i64, enabled: bool) -> Result<online_work::Status, String> {
    library::ensure_ready(&app)?;
    app.state::<Db>().conn()?.execute("UPDATE places SET music_enabled = ?2 WHERE id = ?1", params![place_id, enabled]).map_err(|e| e.to_string())?;
    restart(&app);
    online_work::status(&app)
}

/// "Look up now": albums that found nothing, or got no answer, are asked again.
#[tauri::command]
pub async fn music_lookup_now(app: AppHandle) -> Result<online_work::Status, String> {
    library::ensure_ready(&app)?;
    music_lookup::ask_unfound_again(&*app.state::<Db>().conn()?).map_err(|e| e.to_string())?;
    restart(&app);
    online_work::status(&app)
}

/// What is known of an album's genres and label by itself: its files' own, else MusicBrainz's.
pub fn known(conn: &Connection, lib: &Library, key: &str) -> Option<AlbumInfo> {
    let f = facts(conn, lib, Some(key)).into_iter().next()?;
    Some(music_lookup::info(conn, key, &f.own))
}

/// The person gave an album another name: when nothing was found by the one it had, it is asked about again.
pub fn ask_again(app: &AppHandle, key: &str) -> Result<(), String> {
    app.state::<Db>().conn()?.execute("DELETE FROM music_lookups WHERE kind = 'album' AND key = ?1 AND state IN ('none', 'failed')", [key]).map_err(|e| e.to_string())?;
    let state = app.state::<Music>();
    state.queue.lock().unwrap().retain(|w| !w.is_album(key));
    state.known.lock().unwrap().remove(key);
    Ok(())
}

/// An artist whose page was opened is asked about before everything else.
pub(crate) fn ask_first(app: &AppHandle, here: Here) {
    let state = app.state::<Music>();
    {
        let mut queue = state.queue.lock().unwrap();
        let waiting = queue.iter().position(|w| w.is_artist(&here.key)).and_then(|at| queue.remove(at));
        match waiting {
            Some(work) => queue.push_front(work),
            None => {
                if state.known.lock().unwrap().insert(format!("{}\n{}", artist_lookup::KIND, here.key)) {
                    queue.push_front(Work::Artist(Box::new(here)));
                }
            }
        }
    }
    start(app);
}

/// The names that are probably one artist; `forget` takes one out that the person answered.
pub(crate) fn pairs(app: &AppHandle, forget: Option<(&str, &str)>) -> Vec<Pair> {
    let state = app.state::<Music>();
    let mut pairs = state.pairs.lock().unwrap();
    if let Some((a, b)) = forget {
        pairs.retain(|p| !((p.from.name == a && p.to.name == b) || (p.from.name == b && p.to.name == a)));
    }
    pairs.clone()
}

/// The albums that are probably one; `forget` takes a pair out that the person answered, by the two keys.
pub(crate) fn album_pairs(app: &AppHandle, forget: Option<(&str, &str)>) -> Vec<album_pairs::Pair> {
    let state = app.state::<Music>();
    let mut pairs = state.album_pairs.lock().unwrap();
    if let Some((a, b)) = forget {
        pairs.retain(|p| !((p.from.key == a && p.to.key == b) || (p.from.key == b && p.to.key == a)));
    }
    pairs.clone()
}

/// One album of the library as it is now, by its key.
async fn facts_for(app: &AppHandle, key: &str) -> Result<Option<Facts>, String> {
    let lib = library::library_get(app.clone()).await?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    Ok(facts(&conn, &lib, Some(key)).into_iter().next())
}

/// What an album's page shows beyond its songs: what its files say (genres, label), and what MusicBrainz says of
/// the album it was taken for. An album that was not asked about yet is asked first of all.
#[tauri::command]
pub async fn music_album(app: AppHandle, key: String) -> Result<Option<AlbumInfo>, String> {
    let Some(f) = facts_for(&app, &key).await? else { return Ok(None) };
    let (mut info, on) = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        (music_lookup::info(&conn, &key, &f.own), switched_on(&conn))
    };
    crate::music_edits::over(&mut info, &f.edited);
    info.on = on && f.enabled && f.mine.is_some();
    if let Some(mine) = f.mine.filter(|_| info.on && !f.unread && info.state.is_none()) {
        let state = app.state::<Music>();
        {
            let mut queue = state.queue.lock().unwrap();
            match queue.iter().position(|w| w.is_album(&key)) {
                Some(at) => {
                    if let Some(job) = queue.remove(at) {
                        queue.push_front(job);
                    }
                }
                None => {
                    if state.known.lock().unwrap().insert(key.clone()) {
                        queue.push_front(Work::Album(Job { key, mine, ids: f.ids, want_genres: f.own.genres.is_empty(), credits_only: false }));
                    }
                }
            }
        }
        start(&app);
    }
    Ok(Some(info))
}

/// What a command answers while "Look up my music" is off: nothing is sent anywhere then.
pub(crate) fn off() -> String {
    "music-off".to_string()
}

/// "Find it…": MusicBrainz's albums of that name. Asked only while "Look up my music" is on.
#[tauri::command]
pub async fn music_search(app: AppHandle, title: String, artist: String) -> Result<Vec<Candidate>, String> {
    library::ensure_ready(&app)?;
    if !switched_on(&*app.state::<Db>().conn()?) {
        return Err(off());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let http = crate::online::shared();
        music_lookup::search(&Mb::first(http), &artist, &title).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The person's own answer for an album: MusicBrainz's id of it, fetched before anything is changed, or `None` for
/// "this has no match" (what was taken for it is let go, and it is never asked about again).
#[tauri::command]
pub async fn music_set_match(app: AppHandle, key: String, external: Option<String>) -> Result<(), String> {
    let f = facts_for(&app, &key).await?.ok_or("this album is not in the library")?;
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = work.state::<Db>().another()?;
        let Some(group) = external else { return music_lookup::remove_match(&conn, &key).map_err(|e| e.to_string()) };
        if !switched_on(&conn) {
            return Err(off());
        }
        if !library::is_mbid(&group) {
            return Err("not an id of MusicBrainz's".into());
        }
        // An album that is never asked about by itself can still be said to be one: by the names it shows.
        let mine = f.mine.unwrap_or(f.shown);
        let http = crate::online::shared();
        music_lookup::rematch(&Ctx { conn: &conn, mb: &Mb::first(http) }, &key, &mine, &group, f.own.genres.is_empty()).map(|_| ()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    announce(&app);
    Ok(())
}

/// "Which edition?": the editions of the album this one was taken for. They are asked for only while "Look up my
/// music" is on; otherwise only what is here already is told.
#[tauri::command]
pub async fn music_editions(app: AppHandle, key: String) -> Result<Vec<Edition>, String> {
    library::ensure_ready(&app)?;
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = work.state::<Db>().another()?;
        let http = crate::online::shared();
        music_lookup::editions(&Ctx { conn: &conn, mb: &Mb::first(http) }, &key, switched_on(&conn)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The person picked an edition, or gave the choice back (`None`: the one their files fit best).
#[tauri::command]
pub async fn music_set_edition(app: AppHandle, key: String, release: Option<String>) -> Result<(), String> {
    let f = facts_for(&app, &key).await?.ok_or("this album is not in the library")?;
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = work.state::<Db>().another()?;
        if !switched_on(&conn) {
            return Err(off());
        }
        let http = crate::online::shared();
        music_lookup::set_edition(&Ctx { conn: &conn, mb: &Mb::first(http) }, &key, &f.mine.unwrap_or(f.shown), release.as_deref()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    online_work::announce(&app);
    Ok(())
}

/// An album that wants a person's look.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub key: String,
    /// The album as it is here: its id of this session (for its cover and its page), its title and its artist.
    pub album_id: String,
    pub name: String,
    pub artist: String,
    /// What it was taken for; nothing when nothing was found.
    pub found: Option<String>,
    pub found_artist: Option<String>,
    pub year: Option<u32>,
    pub reasons: Vec<String>,
}

/// "Needs a look": the unsure matches, then the albums nothing was found for, each by name.
#[tauri::command]
pub async fn music_look_list(app: AppHandle) -> Result<Vec<Look>, String> {
    let lib = library::library_get(app.clone()).await?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let mut out: Vec<Look> = music_lookup::to_look(&conn)
        .into_iter()
        .filter_map(|a| {
            let here = lib.albums.iter().find(|album| album.key == a.key)?;
            Some(Look { key: a.key, album_id: here.id.clone(), name: here.title.clone(), artist: here.artist.clone(), found: a.found, found_artist: a.found_artist, year: a.year, reasons: a.reasons })
        })
        .collect();
    out.sort_by(|a, b| (a.found.is_none(), a.name.to_lowercase()).cmp(&(b.found.is_none(), b.name.to_lowercase())));
    Ok(out)
}

/// The person looked: it is right as it is (or it has no match and needs none).
#[tauri::command]
pub async fn music_look_ok(app: AppHandle, key: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    music_lookup::seen_ok(&*app.state::<Db>().conn()?, &key).map_err(|e| e.to_string())
}

/// An album here beside the one it was taken for; nothing when it was taken for none.
#[tauri::command]
pub async fn music_compare(app: AppHandle, key: String) -> Result<Option<music_lookup::Compared>, String> {
    let Some(f) = facts_for(&app, &key).await? else { return Ok(None) };
    let db = app.state::<Db>();
    let conn = db.conn()?;
    Ok(music_lookup::compare(&conn, &key, &f.shown))
}

/// The cover of the album this one was taken for, by its hash in the image cache (`musicbrainz::group_cover`).
#[tauri::command]
pub async fn music_found_cover(app: AppHandle, key: String) -> Result<Option<String>, String> {
    library::ensure_ready(&app)?;
    let group = music_lookup::group_of(&*app.state::<Db>().conn()?, &key);
    let Some(group) = group else { return Ok(None) };
    tauri::async_runtime::spawn_blocking(move || crate::musicbrainz::group_cover(&app, &group)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_genre_that_says_nothing_is_none() {
        assert!(genres_of(["Other", "Miscellaneous", " "].into_iter()).is_empty());
        assert_eq!(genres_of(["Folk; Other", "Dark Ambient", "Folk"].into_iter()), ["Folk", "Dark Ambient"]);
    }

    /// A library of seven albums: its folders, its songs and what their tags say.
    fn library() -> Connection {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, kind_hint, created_at) VALUES (1, 'D:\\Music', 'mixed', 1), (2, 'D:\\Mine', 'mixed', 1);
             UPDATE places SET music_enabled = 0 WHERE id = 2;",
        )
        .unwrap();
        let mut id = 0;
        let mut album = |place: i64, folder: &str, artist: &str, title: &str, songs: u32, more: &str| {
            for n in 1..=songs {
                id += 1;
                conn.execute("INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (?1, ?2, ?3, 1, 1, 'audio', 1, 1)", params![id, place, format!("{folder}\\{n:02}.flac")]).unwrap();
                conn.execute(
                    "INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms, tags_read) VALUES (?1, ?2, ?3, ?3, ?4, ?5, 200000, 1)",
                    params![id, format!("Song {n}"), artist, title, n],
                )
                .unwrap();
                if !more.is_empty() {
                    conn.execute(&format!("UPDATE tracks SET {more} WHERE file_id = ?1"), [id]).unwrap();
                }
            }
        };
        album(1, "D:\\Music\\Blue", "Joni Mitchell", "Blue", 3, "year = 1971, genre = 'Folk; Singer-Songwriter', label = 'Reprise'");
        album(1, "D:\\Music\\Hejira", "Joni Mitchell", "Hejira", 3, "mb_release = 'e-hejira', mb_group = 'g-hejira'");
        album(1, "D:\\Music\\Court", "Joni Mitchell", "Court and Spark", 2, "");
        album(1, "D:\\Music\\Mingus", "Joni Mitchell", "Mingus", 2, "tags_read = 0");
        album(1, "D:\\Music\\Joni Mitchell - Clouds", "", "Joni Mitchell - Clouds", 2, "");
        album(1, "D:\\Music\\Recordings", "", "Recordings", 2, "");
        album(2, "D:\\Mine\\Demos", "Me", "Demos", 2, "");
        conn
    }

    #[test]
    fn what_an_albums_files_say_is_read_from_all_of_them() {
        let conn = library();
        // One of Hejira's three songs was tagged for another edition: the ids are what most files carry
        conn.execute("UPDATE tracks SET mb_release = 'e-other' WHERE title = 'Song 2' AND album = 'Hejira'", []).unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        let all = facts(&conn, &lib, None);
        let of = |title: &str| all.iter().find(|f| f.key.ends_with(&format!("|{title}"))).unwrap();
        let blue = of("blue");
        assert_eq!((blue.key.as_str(), blue.own.genres.clone(), blue.own.label.as_deref(), blue.own.songs), ("joni mitchell|blue", vec!["Folk".to_string(), "Singer-Songwriter".into()], Some("Reprise"), 3));
        let mine = blue.mine.as_ref().unwrap();
        assert_eq!((mine.artist.as_str(), mine.title.as_str(), mine.year, mine.songs.len(), mine.songs[2].number, mine.songs[0].secs), ("Joni Mitchell", "Blue", Some(1971), 3, Some(3), 200.0));
        assert_eq!(of("hejira").ids, TagIds { release: Some("e-hejira".into()), group: Some("g-hejira".into()) });
        assert!(of("mingus").unread && !of("blue").unread);
        assert!(!of("demos").enabled && of("blue").enabled);
        assert!(of("joni mitchell clouds").mine.as_ref().is_some_and(|m| m.guessed && m.title == "Clouds"));
        assert_eq!(of("recordings").mine, None);
        // One album alone, as its page asks
        let one = facts(&conn, &lib, Some("joni mitchell|hejira"));
        assert_eq!((one.len(), one[0].own.songs, one[0].shown.title.as_str()), (1, 3, "Hejira"));
        assert_eq!(facts(&conn, &lib, Some("nobody|nothing")).len(), 0);
    }

    #[test]
    fn only_what_was_not_asked_in_folders_that_allow_it_is_queued() {
        let conn = library();
        let (lib, _) = library::from_db(&conn).unwrap();
        let keys = |conn: &Connection| pending(conn, facts(conn, &lib, None), 1000).into_iter().map(|j| j.key).collect::<Vec<_>>();
        // Not the folder that is switched off, the album whose tags are not read yet, or the folder that names nobody
        assert_eq!(keys(&conn), ["|joni mitchell clouds", "joni mitchell|blue", "joni mitchell|court and spark", "joni mitchell|hejira"]);
        let jobs = pending(&conn, facts(&conn, &lib, None), 1000);
        assert_eq!((jobs[1].want_genres, jobs[2].want_genres), (false, true), "genres are asked for only when the files name none");
        conn.execute_batch(
            "INSERT INTO music_lookups(kind, key, state, external_id, tried_at, refresh_at) VALUES ('album', 'joni mitchell|blue', 'matched', 'g1', 5, 999999),
               ('album', 'joni mitchell|court and spark', 'none', NULL, 5, NULL), ('album', '|joni mitchell clouds', 'removed', NULL, 5, NULL);",
        )
        .unwrap();
        assert_eq!(keys(&conn), ["joni mitchell|hejira"], "found, not found and \"no match\" are not asked again by themselves");
        // No answer last time: asked again. A pick whose details are not here: next. One due to be brought up to date: last
        conn.execute_batch(
            "UPDATE music_lookups SET state = 'failed' WHERE key = 'joni mitchell|court and spark';
             UPDATE music_lookups SET refresh_at = 10 WHERE key = 'joni mitchell|blue';
             INSERT INTO music_lookups(kind, key, state, external_id, tried_at, refresh_at) VALUES ('album', 'joni mitchell|hejira', 'chosen', 'g2', 0, NULL);",
        )
        .unwrap();
        assert_eq!(keys(&conn), ["joni mitchell|court and spark", "joni mitchell|hejira", "joni mitchell|blue"]);
        // Not due, but its edition was kept before songs had credits: after everything else, for that alone
        conn.execute_batch(
            "UPDATE music_lookups SET refresh_at = 999999, edition = 'e1' WHERE key = 'joni mitchell|blue';
             INSERT INTO music_docs(kind, id, lang, json, fetched_at) VALUES ('release', 'e1', '', '{}', 1);",
        )
        .unwrap();
        let jobs = pending(&conn, facts(&conn, &lib, None), 1000);
        assert_eq!(jobs.iter().map(|j| (j.key.as_str(), j.credits_only)).collect::<Vec<_>>(), [("joni mitchell|court and spark", false), ("joni mitchell|hejira", false), ("joni mitchell|blue", true)]);
        conn.execute("UPDATE music_docs SET json = '{\"credits\":true}'", []).unwrap();
        assert_eq!(keys(&conn), ["joni mitchell|court and spark", "joni mitchell|hejira"]);
        // The folder's switch
        conn.execute("UPDATE places SET music_enabled = 0 WHERE id = 1", []).unwrap();
        assert_eq!(keys(&conn).len(), 0);
        assert!(!switched_on(&conn));
        online::set_setting(&conn, SETTING, "1").unwrap();
        assert!(switched_on(&conn));
    }

    #[test]
    fn a_songs_own_tags_are_never_replaced_and_only_an_empty_year_is_filled() {
        let conn = library();
        conn.execute_batch(
            r#"INSERT INTO music_lookups(kind, key, state, external_id, edition, tried_at) VALUES ('album', 'joni mitchell|blue', 'matched', 'g-blue', 'e-blue', 5), ('album', 'joni mitchell|hejira', 'chosen', 'g-hejira', NULL, 5);
               INSERT INTO music_docs(kind, id, lang, json, fetched_at) VALUES
                 ('group', 'g-blue', '', '{"id":"g-blue","title":"Blue (the album)","artists":[{"id":"a","name":"Mitchell, Joni"}],"primary":"Album","secondary":[],"first":"1970-01-01","genres":["pop"]}', 1),
                 ('group', 'g-hejira', '', '{"id":"g-hejira","title":"Hejira","artists":[],"primary":"Album","first":"1976-11"}', 1);"#,
        )
        .unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        let album = |key: &str| lib.albums.iter().find(|a| a.key == key).unwrap();
        // Blue's files say 1971 and "Joni Mitchell": that stays, whatever MusicBrainz calls it
        let blue = album("joni mitchell|blue");
        assert_eq!((blue.title.as_str(), blue.artist.as_str(), blue.year), ("Blue", "Joni Mitchell", Some(1971)));
        assert!(lib.tracks.iter().filter(|t| t.album == "Blue").all(|t| t.title.starts_with("Song ") && t.year == Some(1971)));
        // Hejira's files name no year: the album's first one is shown
        assert_eq!(album("joni mitchell|hejira").year, Some(1976));
        assert_eq!(album("joni mitchell|court and spark").year, None);
        // The files' genres are shown, not MusicBrainz's
        let own = &facts(&conn, &lib, Some("joni mitchell|blue"))[0].own;
        let of = music_lookup::info(&conn, "joni mitchell|blue", own);
        assert_eq!((of.genres.clone(), of.genres_online, of.label.as_deref()), (vec!["Folk".to_string(), "Singer-Songwriter".into()], false, Some("Reprise")));

        // Round T: a song with no number takes its place on the edition's track list, and a disc when the edition
        // has two; the number a file names stays. The album's songs are in order again.
        let song = |disc: u32, position: u32, title: &str| serde_json::json!({ "disc": disc, "position": position, "number": position.to_string(), "title": title, "length": 200_000 });
        let release = serde_json::json!({ "edition": { "id": "e-blue", "title": "Blue", "discs": [2, 1] }, "album": { "id": "g-blue", "title": "Blue", "artists": [] },
                                           "songs": [song(1, 1, "Song 1"), song(1, 2, "Song 2"), song(2, 1, "Song 3")], "credits": true });
        conn.execute("INSERT INTO music_docs(kind, id, lang, json, fetched_at) VALUES ('release', 'e-blue', '', ?1, 1)", [release.to_string()]).unwrap();
        conn.execute("UPDATE tracks SET track_no = NULL WHERE title = 'Song 2' AND album = 'Blue'", []).unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        let blue = lib.albums.iter().find(|a| a.key == "joni mitchell|blue").unwrap();
        let songs: Vec<_> = blue.track_ids.iter().map(|id| lib.tracks.iter().find(|t| &t.id == id).unwrap()).map(|t| (t.title.as_str(), t.number, t.disc)).collect();
        assert_eq!(songs, [("Song 1", Some(1), Some(1)), ("Song 2", Some(2), Some(1)), ("Song 3", Some(3), Some(2))]);
        // An album that was not matched is as its files say
        assert!(lib.tracks.iter().filter(|t| t.album == "Court and Spark").all(|t| t.disc.is_none()));
    }

    #[test]
    fn a_library_from_before_music_lookups_takes_the_new_columns_and_reads_as_before() {
        let dir = std::env::temp_dir().join(format!("pmp-db-music-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        {
            // As version 21 left it
            let mut conn = Connection::open(&path).unwrap();
            for (i, sql) in crate::db::MIGRATIONS.iter().enumerate().take(21) {
                let tx = conn.transaction().unwrap();
                tx.execute_batch(sql).unwrap();
                tx.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
                tx.commit().unwrap();
            }
            conn.execute_batch(
                "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\Music', 1);
                 INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 1, 'D:\\Music\\Blue\\01.flac', 1, 1, 'audio', 1, 1);
                 INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, year, duration_ms) VALUES (1, 'All I Want', 'Joni Mitchell', 'Joni Mitchell', 'Blue', 1, 1971, 214000);
                 INSERT INTO album_art(key, state, mbid, cover, year, tried_at) VALUES ('joni mitchell|blue', 'found', 'g', 'h', 1971, 1);",
            )
            .unwrap();
        }
        let conn = crate::db::open(&path).unwrap();
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap() as usize, crate::db::MIGRATIONS.len());
        // The song is there as it was, still to be read for its other tags; its folder is looked up once that is on
        let row: (String, Option<String>, i64, i64) = conn.query_row("SELECT t.title, t.genre, t.tags_read, p.music_enabled FROM tracks t JOIN files f ON f.id = t.file_id JOIN places p ON p.id = f.place_id", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(row, ("All I Want".into(), None, 0, 1));
        let (lib, _) = library::from_db(&conn).unwrap();
        assert_eq!((lib.albums.len(), lib.albums[0].title.as_str(), lib.albums[0].key.as_str(), lib.albums[0].year), (1, "Blue", "joni mitchell|blue", Some(1971)));
        // Nothing was asked, the cover found before is still its cover, and nothing is asked until it is switched on
        assert_eq!(conn.query_row("SELECT (SELECT count(*) FROM music_lookups) + (SELECT count(*) FROM music_docs)", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(conn.query_row("SELECT cover FROM album_art", [], |r| r.get::<_, String>(0)).unwrap(), "h");
        assert!(!switched_on(&conn));
        assert!(facts(&conn, &lib, None)[0].unread, "its ids are read before it is asked about");
        drop(conn);
        // The library as it was is kept beside it
        let copy = Connection::open(dir.join(format!("library-before-{:03}.db", crate::db::MIGRATIONS.len()))).unwrap();
        assert_eq!(copy.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 21);
        drop(copy);
        std::fs::remove_dir_all(&dir).ok();
    }
}
