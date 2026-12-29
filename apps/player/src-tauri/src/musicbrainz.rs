//! Album covers from MusicBrainz and the Cover Art Archive (their documentation as read on 2026-11-27), for
//! albums with no cover in their files or folder, and only when the person switched that on (Settings → Online;
//! off until then). No key is needed. What is sent: an album's artist and title.
//!
//! MusicBrainz asks for one call a second at most and a user agent that says who is asking (`online::Http`).
//! An album is looked up when a page first shows it without a cover, never the whole library at once.

use crate::db::{self, Db};
use crate::library;
use crate::names;
use crate::online::{self, Failure, Http};
use crate::tmdb::same_name;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use crate::online_work::Then;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The setting that switches this on.
pub const SETTING: &str = "album_covers_online";
/// MusicBrainz: "never more than one call per second".
const BETWEEN_CALLS: Duration = Duration::from_millis(1100);
const ANNOUNCE_EVERY: Duration = Duration::from_secs(10);

/// What an album is kept under: its artist and title, folded ("" for a compilation's artist).
pub fn album_key(artist: &str, title: &str) -> String {
    format!("{}|{}", crate::parse::series_key(artist), crate::parse::series_key(title))
}

/// A release group MusicBrainz found.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub mbid: String,
    pub year: Option<u16>,
}

/// A name inside a Lucene phrase.
fn phrase(s: &str) -> String {
    s.replace('\\', " ").replace('"', " ")
}

/// "artist:(joyeaux~1 OR princesse~1)": any of the words, a long one with a letter off too. The words are letters and
/// digits alone and in lower case (`names::asked`), so none of them is a word of the query's own.
fn any_of(field: &str, words: &[String]) -> String {
    let word = |w: &String| if w.chars().count() >= 5 && !w.chars().any(|c| c.is_ascii_digit()) { format!("{w}~1") } else { w.clone() };
    format!("{field}:({})", words.iter().map(word).collect::<Vec<_>>().join(" OR "))
}

/// What asks for covers: MusicBrainz for an album's id, the Cover Art Archive for its picture. `pause` runs before
/// every call: the real one waits its turn (`wait_turn`), so covers and album details together stay under a call a
/// second.
pub struct Art<'a> {
    pub http: &'a Http,
    pub mb: String,
    pub caa: String,
    pub pause: &'a (dyn Fn() + Sync),
}

impl<'a> Art<'a> {
    pub fn new(http: &'a Http) -> Art<'a> {
        Art { http, mb: online::base("MUSICBRAINZ", "https://musicbrainz.org/ws/2"), caa: online::base("COVERART", "https://coverartarchive.org"), pause: &wait_turn }
    }
}

/// What the cover of an album that was matched (`music_lookup.rs`) is kept under: MusicBrainz's id of the album.
pub fn group_key(id: &str) -> String {
    format!("g:{id}")
}

/// The release group that is this album, or nothing when MusicBrainz has no plain answer. Its title must be the album's
/// and, for an album with an artist, one of its credited artists must be that artist; without what was added to the
/// names, and a typo aside, when no answer has them as they are. Nobody is shown what a cover was taken from, so a
/// name that is only a part of the other is not enough here.
pub fn search(art: &Art, artist: &str, title: &str) -> Result<Option<Group>, Failure> {
    let mb = Mb { http: art.http, base: art.mb.clone(), pause: art.pause };
    let group = |a: &Album| Group { mbid: a.id.clone(), year: a.year().and_then(|y| u16::try_from(y).ok()).filter(|y| *y > 1800) };
    let fits = |found: &[Album], artist: &str, title: &str, same: &dyn Fn(&str, &str) -> bool| found.iter().find(|a| same(&a.title, title) && (artist.is_empty() || a.artists.iter().any(|c| same(&c.name, artist)))).map(group);
    let found = mb.search(artist, title, 8)?;
    if let Some(g) = fits(&found, artist, title, &same_name) {
        return Ok(Some(g));
    }
    let (by, called) = (names::clean(artist).name, names::clean(title).name);
    if by != artist || called != title {
        let found = mb.search(&by, &called, 8)?;
        if let Some(g) = fits(&found, &by, &called, &same_name) {
            return Ok(Some(g));
        }
    }
    let found = mb.search_words(&by, &called, 25)?;
    let nearly = |a: &str, b: &str| names::closeness(&names::clean(a).name, &names::clean(b).name) >= 0.9;
    // An album by many has no artist to check it by: only its own name will do.
    Ok(fits(&found, &by, &called, &same_name).or_else(|| if by.is_empty() { None } else { fits(&found, &by, &called, &nearly) }))
}

/// A release group's front cover, 500 px, from the Cover Art Archive; nothing when it has none (404).
pub fn front_cover(art: &Art, mbid: &str) -> Result<Option<Vec<u8>>, Failure> {
    (art.pause)();
    let picture = art.http.bytes(&format!("{}/release-group/{mbid}/front-500", art.caa));
    answered(None);
    match picture {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Failure::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Keeps a fetched cover in the image cache, marked `caa`; its hash. Kept as an album's own cover is (`covers.rs`).
fn keep_cover(conn: &Connection, cache: &Path, bytes: &[u8]) -> Option<String> {
    crate::covers::keep(conn, cache, bytes, "caa")
}

/// Looks one album's cover up and keeps what was found; whether a cover was found. An album that was matched is
/// asked for by MusicBrainz's id of it (`group`) and kept under that id; any other is searched by its names first.
pub fn look_up(conn: &Connection, cache: &Path, art: &Art, artist: &str, title: &str, group: Option<&str>) -> Result<bool, Failure> {
    let note = |key: &str, state: &str, mbid: Option<&str>, cover: Option<&str>, year: Option<u16>| {
        let _ = conn.execute("INSERT OR REPLACE INTO album_art(key, state, mbid, cover, year, tried_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![key, state, mbid, cover, year, db::now()]);
    };
    if let Some(id) = group {
        let cover = front_cover(art, id)?.and_then(|bytes| keep_cover(conn, cache, &bytes));
        note(&group_key(id), if cover.is_some() { "found" } else { "none" }, Some(id), cover.as_deref(), None);
        return Ok(cover.is_some());
    }
    let key = album_key(artist, title);
    let Some(group) = search(art, artist, title)? else {
        note(&key, "none", None, None, None);
        return Ok(false);
    };
    let cover = front_cover(art, &group.mbid)?.and_then(|bytes| keep_cover(conn, cache, &bytes));
    note(&key, if cover.is_some() { "found" } else { "none" }, Some(&group.mbid), cover.as_deref(), group.year);
    Ok(cover.is_some())
}

// ---------------------------------------------------------------------------------------------------------------
// One clock for everything that asks MusicBrainz: covers and album details together stay under a call a second

/// One request at a time, and the next one `BETWEEN_CALLS` after the last answer: counted from when a request was
/// sent, two could still reach MusicBrainz less than a second apart (one on a new connection, one on an open
/// one), and it refuses what comes too fast with a 503.
struct Clock {
    /// A request is on its way.
    busy: bool,
    /// When the next one may be sent.
    next: Option<Instant>,
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock { busy: false, next: None });
static FREE: Condvar = Condvar::new();
/// How many requests a person is waiting for (a dialog's): they go before the lookups in the background.
static PEOPLE: AtomicUsize = AtomicUsize::new(0);
/// A turn that was never given back (a request that ended without `answered`) is taken over after this long:
/// longer than any request can last (`online::Http`).
const TURN_LOST: Duration = Duration::from_secs(45);

fn take_turn(person: bool) {
    let began = Instant::now();
    let mut clock = CLOCK.lock().unwrap();
    loop {
        let lost = began.elapsed() >= TURN_LOST;
        let wait = match clock.next.and_then(|at| at.checked_duration_since(Instant::now())).filter(|d| !d.is_zero()) {
            Some(left) => Some(left),
            None if !lost && (clock.busy || (!person && PEOPLE.load(Ordering::SeqCst) > 0)) => Some(Duration::from_millis(200)),
            None => None,
        };
        match wait {
            Some(left) => clock = FREE.wait_timeout(clock, left).unwrap().0,
            None => break,
        }
    }
    clock.busy = true;
}

/// Waits until MusicBrainz may be asked again, and takes the turn. Callers wait in line, behind what a person is
/// waiting for. The turn is given back with `answered`.
pub fn wait_turn() {
    take_turn(false);
}

/// `wait_turn` for what a person is waiting for in a dialog: before the lookups in the background.
pub fn wait_turn_first() {
    PEOPLE.fetch_add(1, Ordering::SeqCst);
    take_turn(true);
    PEOPLE.fetch_sub(1, Ordering::SeqCst);
}

/// The request that took the turn has its answer: the next one may go a moment later, or after `hold` when the
/// service asked to be left alone that long.
pub fn answered(hold: Option<Duration>) {
    let mut clock = CLOCK.lock().unwrap();
    clock.busy = false;
    clock.next = Some(Instant::now() + hold.unwrap_or_default().max(BETWEEN_CALLS));
    FREE.notify_all();
}

/// How long to leave the service alone after an answer that is worth asking for again, and how many times it is
/// asked again: one that was refused for coming too fast (as long as it says, else a little longer each time) or
/// met a fault of the service's three times in all; one that timed out or could not be read, twice.
fn again(failure: &Failure, tried: u32) -> Option<Duration> {
    let grows = Duration::from_secs(2 * (tried as u64 + 1));
    match failure {
        Failure::Busy(said) if tried < 2 => Some(said.map_or(grows, |s| Duration::from_secs(s.clamp(1, 30)))),
        Failure::Server(_) if tried < 2 => Some(grows),
        Failure::Offline if tried < 1 => Some(grows),
        Failure::Other(_) if tried < 1 => Some(grows),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Albums, their editions and their songs (Plan 9, Round S; MusicBrainz's documentation as read on 2026-12-06).
// What is kept of an answer is these trimmed forms (`music_docs`), never the answer itself.

/// MusicBrainz's own artist for an album by many: "Various Artists".
pub const VARIOUS: &str = "89ad4ac3-39f7-470e-963a-56509c546377";

/// An artist as an album or a song names them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Credit {
    pub id: String,
    pub name: String,
}

/// An album as MusicBrainz knows it, whatever its editions (its "release group").
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artists: Vec<Credit>,
    /// "Album", "EP", "Single", "Broadcast" or "Other".
    pub primary: Option<String>,
    /// "Compilation", "Live", "Soundtrack", "Remix"…
    #[serde(default)]
    pub secondary: Vec<String>,
    /// When it first came out: "1971-06-22", "1971-06" or "1971".
    pub first: Option<String>,
    /// MusicBrainz's genres for it, the most voted first (CC BY-NC-SA 3.0; asked only for an album whose files
    /// name no genre).
    #[serde(default)]
    pub genres: Vec<String>,
    /// How well it answered the search, 0 to 100, as MusicBrainz counts; not kept.
    #[serde(skip)]
    pub rank: i32,
}

impl Album {
    pub fn year(&self) -> Option<u32> {
        self.first.as_deref().and_then(|d| d.get(..4)?.parse().ok()).filter(|y| *y > 1800)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Label {
    pub name: String,
    pub catalog: Option<String>,
}

/// One edition of an album (a "release"): where and when it came out, on which label, and how many songs each of
/// its discs holds.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Edition {
    pub id: String,
    pub title: String,
    pub date: Option<String>,
    pub country: Option<String>,
    /// "Official", "Promotion", "Bootleg"…
    pub status: Option<String>,
    #[serde(default)]
    pub labels: Vec<Label>,
    /// "CD", "Vinyl", "Digital Media"… of its first disc.
    pub format: Option<String>,
    /// How many songs each disc holds, in order.
    #[serde(default)]
    pub discs: Vec<u32>,
}

impl Edition {
    pub fn songs(&self) -> u32 {
        self.discs.iter().sum()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Song {
    pub disc: u32,
    /// Its place on its disc, counted from 1.
    pub position: u32,
    /// Its number as printed ("A1" on a record).
    pub number: String,
    pub title: String,
    /// Milliseconds.
    pub length: Option<u64>,
    pub recording: Option<String>,
    #[serde(default)]
    pub artists: Vec<Credit>,
    /// Who wrote it, produced it and played on it, where MusicBrainz knows (Round T).
    #[serde(default, skip_serializing_if = "Credits::is_empty")]
    pub credits: Credits,
}

/// Someone a song credits, and what they did: MusicBrainz's own words ("composer", "lyricist", "guitar",
/// "lead vocals"); none when it says only that they did it ("writer", "producer").
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Role {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<String>,
}

/// A song's credits.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Credits {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub written: Vec<Role>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub produced: Vec<Role>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub performers: Vec<Role>,
}

impl Credits {
    pub fn is_empty(&self) -> bool {
        self.written.is_empty() && self.produced.is_empty() && self.performers.is_empty()
    }
}

/// An edition with its songs, and the album it is an edition of.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Release {
    pub edition: Edition,
    pub album: Album,
    pub songs: Vec<Song>,
    /// It was asked for with its songs' credits. One kept before Round T was not, and is asked for once more.
    #[serde(default)]
    pub credits: bool,
}

/// An artist as MusicBrainz knows them (Round U).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    /// "Person", "Group", "Orchestra", "Choir", "Character" or "Other".
    pub kind: Option<String>,
    /// Two letters ("CA"); the place in words when it is no country ("Vienna").
    pub country: Option<String>,
    pub area: Option<String>,
    /// Born, or founded: "1943-11-07", "1943-11" or "1943".
    pub begin: Option<String>,
    pub end: Option<String>,
    #[serde(default)]
    pub ended: bool,
    #[serde(default)]
    pub genres: Vec<String>,
    /// Their other names and spellings, thirty at most.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// What tells them from others of that name: "Canadian singer-songwriter".
    pub about: Option<String>,
}

/// How many of an artist's other names are kept.
const NAMES: usize = 30;

fn artist_of(v: &Value) -> Option<Artist> {
    let name = word(v, "name")?;
    let mut aliases: Vec<String> = vec![];
    let sorted = word(v, "sort-name");
    for a in list(v, "aliases").iter().filter_map(|a| word(a, "name")).chain(sorted) {
        if aliases.len() < NAMES && a != name && !aliases.contains(&a) {
            aliases.push(a);
        }
    }
    let life = v.get("life-span");
    let when = |key: &str| life.and_then(|l| word(l, key));
    Some(Artist {
        id: word(v, "id")?,
        kind: word(v, "type"),
        country: word(v, "country"),
        area: v.get("area").and_then(|a| word(a, "name")),
        begin: when("begin"),
        end: when("end"),
        ended: life.and_then(|l| l.get("ended")).and_then(Value::as_bool).unwrap_or(false),
        genres: genres_of(v),
        aliases,
        about: word(v, "disambiguation"),
        name,
    })
}

/// The genres people gave an album or an artist, the most voted first, five at most.
fn genres_of(v: &Value) -> Vec<String> {
    let mut genres: Vec<(i64, String)> = list(v, "genres").iter().filter_map(|g| Some((g.get("count").and_then(Value::as_i64).unwrap_or(0), word(g, "name")?))).collect();
    genres.sort_by(|a, b| b.0.cmp(&a.0));
    genres.into_iter().take(5).map(|g| g.1).collect()
}

fn word(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn credits(v: &Value) -> Vec<Credit> {
    list(v, "artist-credit")
        .iter()
        .filter_map(|c| {
            let artist = c.get("artist");
            Some(Credit { id: artist.and_then(|a| word(a, "id")).unwrap_or_default(), name: word(c, "name").or_else(|| artist.and_then(|a| word(a, "name")))? })
        })
        .collect()
}

/// Words of a relation that say how someone did it, not what they did: an "additional guitar" is a guitar.
const HOW: &[&str] = &["additional", "guest", "solo", "co", "executive", "assistant", "associate", "minor", "translated"];

/// Adds someone to a list of credits once, with what they did this time.
fn credit(list: &mut Vec<Role>, artist: &Value, what: Option<&str>) {
    let (Some(id), Some(name)) = (word(artist, "id"), word(artist, "name")) else { return };
    let at = match list.iter().position(|r| r.id == id) {
        Some(at) => at,
        None => {
            list.push(Role { id, name, what: vec![] });
            list.len() - 1
        }
    };
    if let Some(w) = what.filter(|w| !list[at].what.iter().any(|x| x == w)) {
        list[at].what.push(w.to_string());
    }
}

/// A relation's own words for what was done ("lead vocals", "guitar"), without those that say how.
fn attributes(rel: &Value) -> Vec<&str> {
    list(rel, "attributes").iter().filter_map(Value::as_str).filter(|a| !HOW.contains(a)).collect()
}

/// A song's credits from its recording's relations: who played and sang on it and who produced it, and who wrote the
/// work it is a performance of. `album_producers`: the edition's own producers, for a song that names none.
fn credits_of(recording: Option<&Value>, album_producers: &[Role]) -> Credits {
    let mut c = Credits::default();
    for rel in recording.map(|r| list(r, "relations")).unwrap_or_default() {
        let kind = rel.get("type").and_then(Value::as_str).unwrap_or_default();
        match (rel.get("target-type").and_then(Value::as_str), rel.get("artist"), rel.get("work")) {
            (Some("artist"), Some(artist), _) => {
                let what = attributes(rel);
                match kind {
                    "producer" => credit(&mut c.produced, artist, None),
                    "instrument" | "vocal" if what.is_empty() => credit(&mut c.performers, artist, Some(if kind == "vocal" { "vocals" } else { "instruments" })),
                    "instrument" | "vocal" => what.iter().for_each(|w| credit(&mut c.performers, artist, Some(w))),
                    "performer" => credit(&mut c.performers, artist, None),
                    "conductor" | "performing orchestra" | "chorus master" => credit(&mut c.performers, artist, Some(kind)),
                    _ => {}
                }
            }
            (Some("work"), _, Some(work)) if kind == "performance" => {
                for w in list(work, "relations") {
                    let Some(artist) = w.get("artist").filter(|_| w.get("target-type").and_then(Value::as_str) == Some("artist")) else { continue };
                    match w.get("type").and_then(Value::as_str) {
                        Some("writer") => credit(&mut c.written, artist, None),
                        Some(role @ ("composer" | "lyricist" | "librettist")) => credit(&mut c.written, artist, Some(role)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if c.produced.is_empty() {
        c.produced = album_producers.to_vec();
    }
    c
}

fn album_of(v: &Value) -> Option<Album> {
    Some(Album {
        id: word(v, "id")?,
        title: word(v, "title")?,
        artists: credits(v),
        primary: word(v, "primary-type"),
        secondary: list(v, "secondary-types").iter().filter_map(|s| s.as_str().map(String::from)).collect(),
        first: word(v, "first-release-date"),
        genres: vec![],
        // A number in one place of their documentation and a text in another
        rank: v.get("score").and_then(|s| s.as_i64().or_else(|| s.as_str()?.parse().ok())).unwrap_or(0) as i32,
    })
}

fn edition_of(v: &Value) -> Option<Edition> {
    let media = list(v, "media");
    Some(Edition {
        id: word(v, "id")?,
        title: word(v, "title").unwrap_or_default(),
        date: word(v, "date"),
        country: word(v, "country"),
        status: word(v, "status"),
        labels: list(v, "label-info").iter().filter_map(|l| Some(Label { name: word(l.get("label")?, "name")?, catalog: word(l, "catalog-number") })).collect(),
        format: media.first().and_then(|m| word(m, "format")),
        discs: media.iter().map(|m| m.get("track-count").and_then(Value::as_u64).unwrap_or_else(|| list(m, "tracks").len() as u64) as u32).collect(),
    })
}

/// What asks MusicBrainz for albums. `pause` runs before every call: the real one waits its turn (`wait_turn`).
/// A call that is refused for coming too fast, times out or meets a fault is made again by itself (`again`).
pub struct Mb<'a> {
    pub http: &'a Http,
    pub base: String,
    pub pause: &'a (dyn Fn() + Sync),
}

impl<'a> Mb<'a> {
    pub fn new(http: &'a Http) -> Mb<'a> {
        Mb { http, base: online::base("MUSICBRAINZ", "https://musicbrainz.org/ws/2"), pause: &wait_turn }
    }

    /// For what a person is waiting for in a dialog: it goes before the lookups in the background.
    pub fn first(http: &'a Http) -> Mb<'a> {
        Mb { pause: &wait_turn_first, ..Mb::new(http) }
    }

    fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Failure> {
        let mut all = query.to_vec();
        all.push(("fmt", "json"));
        let mut tried = 0;
        loop {
            (self.pause)();
            let answer = self.http.json(&format!("{}/{path}", self.base), &all, None);
            let hold = answer.as_ref().err().and_then(|e| again(e, tried));
            answered(hold);
            if hold.is_none() {
                return answer;
            }
            tried += 1;
        }
    }

    /// Albums by their title and, when it is given, their artist; MusicBrainz's best answers first.
    pub fn search(&self, artist: &str, title: &str, limit: u32) -> Result<Vec<Album>, Failure> {
        let query = if artist.trim().is_empty() { format!("releasegroup:\"{}\"", phrase(title)) } else { format!("artist:\"{}\" AND releasegroup:\"{}\"", phrase(artist), phrase(title)) };
        let answer = self.ask("release-group/", &[("query", &query), ("limit", &limit.to_string())])?;
        Ok(list(&answer, "release-groups").iter().filter_map(album_of).collect())
    }

    /// Albums by the words of their names, in any order and with a letter off, for names that fit no album as they
    /// are. It finds much that is not meant: the caller ranks it (`music_score.rs`). An answer that can't be read, or a
    /// question the service does not take, is no answer.
    pub fn search_words(&self, artist: &str, title: &str, limit: u32) -> Result<Vec<Album>, Failure> {
        let titled = names::asked(title);
        if titled.is_empty() {
            return Ok(vec![]);
        }
        let by = names::asked(artist);
        let query = if by.is_empty() { any_of("releasegroup", &titled) } else { format!("{} AND {}", any_of("artist", &by), any_of("releasegroup", &titled)) };
        match self.ask("release-group/", &[("query", &query), ("limit", &limit.to_string())]) {
            Ok(answer) => Ok(list(&answer, "release-groups").iter().filter_map(album_of).collect()),
            Err(Failure::Other(_) | Failure::NotFound) => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    /// An album's editions (the first hundred), without their songs.
    pub fn editions(&self, album: &str) -> Result<Vec<Edition>, Failure> {
        let answer = self.ask("release", &[("release-group", album), ("inc", "media+labels"), ("limit", "100")])?;
        Ok(list(&answer, "releases").iter().filter_map(edition_of).collect())
    }

    /// One edition with its songs and their credits, its label and the album it belongs to.
    pub fn release(&self, id: &str) -> Result<Release, Failure> {
        let v = self.ask(&format!("release/{id}"), &[("inc", "recordings+artist-credits+labels+release-groups+artist-rels+work-rels+recording-level-rels+work-level-rels")])?;
        let unreadable = || Failure::Other("the answer could not be read".into());
        let edition = edition_of(&v).ok_or_else(unreadable)?;
        let mut album = v.get("release-group").and_then(album_of).ok_or_else(unreadable)?;
        if album.artists.is_empty() {
            album.artists = credits(&v);
        }
        let mut producers = vec![];
        for rel in list(&v, "relations").iter().filter(|r| r.get("type").and_then(Value::as_str) == Some("producer")) {
            if let Some(artist) = rel.get("artist") {
                credit(&mut producers, artist, None);
            }
        }
        let mut songs = vec![];
        for (i, m) in list(&v, "media").iter().enumerate() {
            let disc = m.get("position").and_then(Value::as_u64).unwrap_or(i as u64 + 1) as u32;
            for (j, t) in list(m, "tracks").iter().enumerate() {
                let recording = t.get("recording");
                songs.push(Song {
                    disc,
                    position: t.get("position").and_then(Value::as_u64).unwrap_or(j as u64 + 1) as u32,
                    number: word(t, "number").unwrap_or_default(),
                    title: word(t, "title").or_else(|| recording.and_then(|r| word(r, "title"))).unwrap_or_default(),
                    length: t.get("length").and_then(Value::as_u64).or_else(|| recording.and_then(|r| r.get("length")).and_then(Value::as_u64)),
                    recording: recording.and_then(|r| word(r, "id")),
                    artists: credits(t),
                    credits: credits_of(recording, &producers),
                });
            }
        }
        Ok(Release { edition, album, songs, credits: true })
    }

    /// The genres people gave an album at MusicBrainz, the most voted first, five at most.
    pub fn genres(&self, album: &str) -> Result<Vec<String>, Failure> {
        let v = self.ask(&format!("release-group/{album}"), &[("inc", "genres")])?;
        Ok(genres_of(&v))
    }

    /// Artists by their name or one of their other names; MusicBrainz's best answers first.
    pub fn search_artist(&self, name: &str, limit: u32) -> Result<Vec<Artist>, Failure> {
        let query = format!("artist:\"{0}\" OR alias:\"{0}\"", phrase(name));
        let answer = self.ask("artist/", &[("query", &query), ("limit", &limit.to_string())])?;
        Ok(list(&answer, "artists").iter().filter_map(artist_of).collect())
    }

    /// Artists by the words of their names, in any order and with a letter off (`search_words`).
    pub fn search_artist_words(&self, name: &str, limit: u32) -> Result<Vec<Artist>, Failure> {
        let words = names::asked(name);
        if words.is_empty() {
            return Ok(vec![]);
        }
        match self.ask("artist/", &[("query", &any_of("artist", &words)), ("limit", &limit.to_string())]) {
            Ok(answer) => Ok(list(&answer, "artists").iter().filter_map(artist_of).collect()),
            Err(Failure::Other(_) | Failure::NotFound) => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    /// One artist, with their other names and genres.
    pub fn artist(&self, id: &str) -> Result<Artist, Failure> {
        let v = self.ask(&format!("artist/{id}"), &[("inc", "aliases+genres")])?;
        artist_of(&v).ok_or_else(|| Failure::Other("the answer could not be read".into()))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The queue: one album at a time, asked for by the pages that show them

/// An album whose cover is asked for.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    /// Its id of this session.
    album_id: String,
    artist: String,
    title: String,
    /// MusicBrainz's id of the album it was matched with, when it was.
    group: Option<String>,
}

impl Wanted {
    /// What its cover is kept under.
    fn key(&self) -> String {
        self.group.as_deref().map(group_key).unwrap_or_else(|| album_key(&self.artist, &self.title))
    }
}

#[derive(Default)]
pub struct Covers {
    queue: Mutex<VecDeque<Wanted>>,
    known: Mutex<HashSet<String>>,
    wake: Condvar,
    started: AtomicBool,
    /// Counts the times everything was started over: a worker that rests wakes up, and lets go of what it held.
    round: AtomicU64,
}

fn images_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("images");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// What was kept of a cover that was looked for: how it went, and the picture.
type Row = Option<(String, Option<String>)>;

fn row_of(conn: &Connection, key: &str) -> Row {
    conn.query_row("SELECT state, cover FROM album_art WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()
}

/// The kept cover's hash, while its picture is here.
fn kept(app: &AppHandle, row: &Row) -> Option<String> {
    match row {
        Some((state, Some(hash))) if state == "found" => images_dir(app).join(format!("{hash}.jpg")).is_file().then(|| hash.clone()),
        _ => None,
    }
}

/// The cover of one of MusicBrainz's albums, by its id: the one that is here, else asked for now, for a person who is
/// waiting, while online covers are switched on. Nothing when it has none, or may not be asked for.
pub fn group_cover(app: &AppHandle, group: &str) -> Option<String> {
    let conn = app.state::<Db>().another().ok()?;
    let row = row_of(&conn, &group_key(group));
    if let Some(hash) = kept(app, &row) {
        return Some(hash);
    }
    if row.is_some_and(|(state, _)| state == "none") || online::setting(&conn, SETTING).as_deref() != Some("1") {
        return None;
    }
    let art = Art { pause: &wait_turn_first, ..Art::new(online::shared()) };
    look_up(&conn, &images_dir(app), &art, "", "", Some(group)).ok()?;
    kept(app, &row_of(&conn, &group_key(group)))
}

/// The cover found online for an album of the library that is here already; nothing is asked.
pub fn cover_here(app: &AppHandle, key: &str, artist: &str, title: &str) -> Option<String> {
    let conn = app.state::<Db>().another().ok()?;
    let group = crate::music_lookup::group_of(&conn, key);
    group.and_then(|g| kept(app, &row_of(&conn, &group_key(&g)))).or_else(|| kept(app, &row_of(&conn, &album_key(artist, title))))
}

/// The same, asked for when it is not here (`group_cover`): only for an album that was matched.
pub fn cover_asked(app: &AppHandle, key: &str, artist: &str, title: &str) -> Option<String> {
    let group = crate::music_lookup::group_of(&*app.state::<Db>().conn().ok()?, key);
    cover_here(app, key, artist, title).or_else(|| group_cover(app, &group?))
}

/// An album with no cover of its own, as a page asks for it: the cover found online before, by its hash in the
/// image cache; or nothing, and when the person switched online covers on, the album is queued to be looked up.
pub fn cover_for(app: &AppHandle, album_id: &str) -> Option<String> {
    let (album, artist, title) = library::album_named(app, album_id)?;
    if title.trim().is_empty() {
        return None;
    }
    let (group, by_group, by_name, on): (Option<String>, Row, Row, bool) = {
        let db = app.state::<Db>();
        let conn = db.conn().ok()?;
        let row = |key: &str| row_of(&conn, key);
        // An album that was matched has its cover under the id of what it was matched with.
        let group = crate::music_lookup::group_of(&conn, &album);
        (group.clone(), group.as_deref().and_then(|g| row(&group_key(g))), row(&album_key(&artist, &title)), online::setting(&conn, SETTING).as_deref() == Some("1"))
    };
    let kept = |row: &Row| kept(app, row);
    let wanted = Wanted { album_id: album_id.to_string(), artist, title, group };
    let row = if wanted.group.is_some() { &by_group } else { &by_name };
    if let Some(hash) = kept(row) {
        return Some(hash);
    }
    // Asked before and nothing found: not asked again by itself. Otherwise it is asked now.
    if on && row.as_ref().is_none_or(|(state, _)| state == "failed" || state == "found") {
        let state = app.state::<Covers>();
        if state.known.lock().unwrap().insert(wanted.key()) {
            state.queue.lock().unwrap().push_back(wanted);
            if !state.started.swap(true, Ordering::SeqCst) {
                let app = app.clone();
                std::thread::Builder::new().name("covers".into()).spawn(move || worker(app)).ok();
            }
            state.wake.notify_one();
        }
    }
    // Meanwhile, and when its matched album has no cover: the one found by its names before.
    kept(&by_name)
}

fn announce(app: &AppHandle) {
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

fn worker(app: AppHandle) {
    let state = app.state::<Covers>();
    let cache = images_dir(&app);
    let http = Http::new();
    let art = Art::new(&http);
    let mut conn: Option<Connection> = None;
    let (mut found, mut misses, mut announced) = (0usize, 0u32, Instant::now());
    loop {
        let (wanted, round) = {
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
        let Some(db) = conn.as_ref() else { continue };
        let outcome = look_up(db, &cache, &art, &wanted.artist, &wanted.title, wanted.group.as_deref());
        if outcome == Ok(true) {
            found += 1;
            // The page asks for this album's cover again and gets the one that was found.
            library::forget_cover(&app, &wanted.album_id);
        }
        // The films' waiting (`online_work::then`): no connection or a busy service is waited out and the same album
        // asked again; a fault leaves this one for another time.
        let wait = match crate::online_work::then(&outcome, &mut misses) {
            Then::Go => Duration::ZERO,
            Then::Stop => {
                state.queue.lock().unwrap().clear();
                state.known.lock().unwrap().clear();
                Duration::ZERO
            }
            Then::Leave(wait) => {
                let _ = db.execute("INSERT OR REPLACE INTO album_art(key, state, tried_at) VALUES (?1, 'failed', ?2)", params![wanted.key(), db::now()]);
                state.known.lock().unwrap().remove(&wanted.key());
                wait
            }
            Then::Again(wait) => {
                let mut queue = state.queue.lock().unwrap();
                if state.round.load(Ordering::SeqCst) == round {
                    queue.push_front(wanted);
                }
                wait
            }
        };
        if !wait.is_zero() {
            if found > 0 {
                announce(&app);
                (found, announced) = (0, Instant::now());
            }
            crate::online_work::rest(&state.queue, &state.wake, &state.round, round, wait);
        }
        if found > 0 && announced.elapsed() > ANNOUNCE_EVERY {
            announce(&app);
            (found, announced) = (0, Instant::now());
        }
    }
}

/// Settings → Online: look for the covers of albums that have none. Switching it on asks again for what got no
/// answer before.
#[tauri::command]
pub async fn online_set_album_covers(app: AppHandle, on: bool) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        online::set_setting(&conn, SETTING, if on { "1" } else { "0" }).map_err(|e| e.to_string())?;
    }
    let state = app.state::<Covers>();
    state.round.fetch_add(1, Ordering::SeqCst);
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
    state.wake.notify_all();
    // Albums that were asked for a cover and had none are asked again by the pages.
    library::forget_missing_covers(&app);
    announce(&app);
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;

    fn jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(600, 600, image::Rgb([90, 40, 160]));
        let mut out = vec![];
        image::DynamicImage::ImageRgb8(img).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)).unwrap();
        out
    }

    const GROUPS: &str = r#"{"release-groups":[
        {"id":"aaa","score":"100","title":"Blue (Live)","first-release-date":"1999","artist-credit":[{"name":"Joni Mitchell","artist":{"name":"Joni Mitchell"}}]},
        {"id":"bbb","score":"95","title":"Blue","first-release-date":"1971-06-22","artist-credit":[{"name":"Joni Mitchell","artist":{"name":"Joni Mitchell"}}]},
        {"id":"ccc","score":"90","title":"Blue","first-release-date":"2001","artist-credit":[{"name":"Somebody Else","artist":{"name":"Somebody Else"}}]}]}"#;

    #[test]
    fn an_album_is_found_by_its_artist_and_title_and_its_cover_kept() {
        let fake = Fake::start(vec![("/ws/release-group/", 200, GROUPS.as_bytes().to_vec()), ("/caa/release-group/bbb/front-500", 200, jpeg()), ("/caa/release-group/matched/front-500", 200, jpeg())]);
        let http = Http::new();
        let waits = std::sync::atomic::AtomicUsize::new(0);
        let pause = || {
            waits.fetch_add(1, Ordering::SeqCst);
        };
        // Where it asks is a value: no test can reach a real service, and none changes another's
        let art = Art { http: &http, mb: format!("{}/ws", fake.url), caa: format!("{}/caa", fake.url), pause: &pause };
        // The title must be the album's and the artist one of the credited ones
        assert_eq!(search(&art, "Joni Mitchell", "Blue").unwrap(), Some(Group { mbid: "bbb".into(), year: Some(1971) }));
        assert_eq!(search(&art, "Nobody", "Blue").unwrap(), None);
        assert_eq!(search(&art, "Joni Mitchell", "Court and Spark").unwrap(), None);
        let asked = fake.asked().into_iter().find(|a| a.contains("release-group/?")).unwrap();
        assert!(asked.contains("fmt=json") && asked.contains("releasegroup"), "{asked}");

        let mut conn = Connection::open_in_memory().unwrap();
        db::migrate(&mut conn).unwrap();
        let cache = std::env::temp_dir().join(format!("pmp-covers-{}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        assert_eq!(look_up(&conn, &cache, &art, "Joni Mitchell", "Blue", None), Ok(true));
        let (state, cover, year): (String, String, u16) = conn.query_row("SELECT state, cover, year FROM album_art WHERE key = ?1", [album_key("joni mitchell", "BLUE")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((state.as_str(), year), ("found", 1971));
        let (w, origin): (u32, String) = conn.query_row("SELECT w, origin FROM images WHERE hash = ?1", [&cover], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((w, origin.as_str()), (500, "caa"));
        assert!(cache.join(format!("{cover}.jpg")).is_file());
        // An album MusicBrainz doesn't have is remembered as asked
        assert_eq!(look_up(&conn, &cache, &art, "Nobody", "Blue", None), Ok(false));
        let state: String = conn.query_row("SELECT state FROM album_art WHERE key = ?1", [album_key("Nobody", "Blue")], |r| r.get(0)).unwrap();
        assert_eq!(state, "none");
        // An album that was matched: asked for by the id of what it was matched with, with no search, and kept under it
        let before = fake.asked().len();
        assert_eq!(look_up(&conn, &cache, &art, "Whatever the files say", "Blue", Some("matched")), Ok(true));
        assert_eq!(fake.asked()[before..], ["/caa/release-group/matched/front-500".to_string()]);
        let (state, mbid): (String, String) = conn.query_row("SELECT state, mbid FROM album_art WHERE key = 'g:matched'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((state.as_str(), mbid.as_str()), ("found", "matched"));
        assert_eq!(look_up(&conn, &cache, &art, "", "", Some("no-cover")), Ok(false));
        // The wait for a turn ran before every call, the picture's too
        assert_eq!(waits.load(Ordering::SeqCst), fake.asked().len());
        std::fs::remove_dir_all(cache).ok();
    }
}
