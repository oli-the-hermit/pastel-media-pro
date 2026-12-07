//! Album covers from MusicBrainz and the Cover Art Archive (their documentation as read on 2026-11-27), for
//! albums with no cover in their files or folder, and only when the person switched that on (Settings → Online;
//! off until then). No key is needed. What is sent: an album's artist and title.
//!
//! MusicBrainz asks for one call a second at most and a user agent that says who is asking (`online::Http`).
//! An album is looked up when a page first shows it without a cover, never the whole library at once.

use crate::db::{self, Db};
use crate::library;
use crate::online::{self, Failure, Http};
use crate::tmdb::same_name;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The release group that is this album, or nothing when MusicBrainz has no plain answer: its title must be the
/// album's and, for an album with an artist, one of its credited artists must be that artist.
pub fn search(http: &Http, artist: &str, title: &str) -> Result<Option<Group>, Failure> {
    let base = online::base("MUSICBRAINZ", "https://musicbrainz.org/ws/2");
    let query = if artist.is_empty() { format!("releasegroup:\"{}\"", phrase(title)) } else { format!("artist:\"{}\" AND releasegroup:\"{}\"", phrase(artist), phrase(title)) };
    let answer = http.json(&format!("{base}/release-group/"), &[("query", &query), ("fmt", "json"), ("limit", "8")], None)?;
    let groups = answer.get("release-groups").and_then(Value::as_array).cloned().unwrap_or_default();
    let credited = |g: &Value| {
        let credits = g.get("artist-credit").and_then(Value::as_array).cloned().unwrap_or_default();
        artist.is_empty() || credits.iter().any(|c| c.get("name").or_else(|| c.get("artist").and_then(|a| a.get("name"))).and_then(Value::as_str).is_some_and(|n| same_name(n, artist)))
    };
    Ok(groups.iter().find(|g| g.get("title").and_then(Value::as_str).is_some_and(|t| same_name(t, title)) && credited(g)).and_then(|g| {
        Some(Group { mbid: g.get("id")?.as_str()?.to_string(), year: g.get("first-release-date").and_then(Value::as_str).and_then(|d| d.get(..4)?.parse().ok()).filter(|y| *y > 1800) })
    }))
}

/// A release group's front cover, 500 px, from the Cover Art Archive; nothing when it has none (404).
pub fn front_cover(http: &Http, mbid: &str) -> Result<Option<Vec<u8>>, Failure> {
    let base = online::base("COVERART", "https://coverartarchive.org");
    match http.bytes(&format!("{base}/release-group/{mbid}/front-500")) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(Failure::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Keeps a fetched cover in the image cache, marked `caa`; its hash. Kept as an album's own cover is (`covers.rs`).
fn keep_cover(conn: &Connection, cache: &Path, bytes: &[u8]) -> Option<String> {
    crate::covers::keep(conn, cache, bytes, "caa")
}

/// Looks one album up and keeps what was found; whether a cover was found. `pause` waits between the two calls.
pub fn look_up(conn: &Connection, cache: &Path, http: &Http, artist: &str, title: &str, pause: impl Fn()) -> Result<bool, Failure> {
    let key = album_key(artist, title);
    let note = |state: &str, group: Option<&Group>, cover: Option<&str>| {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO album_art(key, state, mbid, cover, year, tried_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![key, state, group.map(|g| g.mbid.as_str()), cover, group.and_then(|g| g.year), db::now()],
        );
    };
    let Some(group) = search(http, artist, title)? else {
        note("none", None, None);
        return Ok(false);
    };
    pause();
    let cover = front_cover(http, &group.mbid)?.and_then(|bytes| keep_cover(conn, cache, &bytes));
    note(if cover.is_some() { "found" } else { "none" }, Some(&group), cover.as_deref());
    Ok(cover.is_some())
}

// ---------------------------------------------------------------------------------------------------------------
// One clock for everything that asks MusicBrainz: covers and album details together stay under a call a second

static TURN: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits until MusicBrainz may be asked again, and takes the turn. Callers wait in line.
pub fn wait_turn() {
    let mut last = TURN.lock().unwrap();
    if let Some(since) = last.map(|at| at.elapsed()) {
        if since < BETWEEN_CALLS {
            std::thread::sleep(BETWEEN_CALLS - since);
        }
    }
    *last = Some(Instant::now());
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
}

/// An edition with its songs, and the album it is an edition of.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Release {
    pub edition: Edition,
    pub album: Album,
    pub songs: Vec<Song>,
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
pub struct Mb<'a> {
    pub http: &'a Http,
    pub base: String,
    pub pause: &'a (dyn Fn() + Sync),
}

impl<'a> Mb<'a> {
    pub fn new(http: &'a Http) -> Mb<'a> {
        Mb { http, base: online::base("MUSICBRAINZ", "https://musicbrainz.org/ws/2"), pause: &wait_turn }
    }

    fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Failure> {
        (self.pause)();
        let mut all = query.to_vec();
        all.push(("fmt", "json"));
        self.http.json(&format!("{}/{path}", self.base), &all, None)
    }

    /// Albums by their title and, when it is given, their artist; MusicBrainz's best answers first.
    pub fn search(&self, artist: &str, title: &str, limit: u32) -> Result<Vec<Album>, Failure> {
        let query = if artist.trim().is_empty() { format!("releasegroup:\"{}\"", phrase(title)) } else { format!("artist:\"{}\" AND releasegroup:\"{}\"", phrase(artist), phrase(title)) };
        let answer = self.ask("release-group/", &[("query", &query), ("limit", &limit.to_string())])?;
        Ok(list(&answer, "release-groups").iter().filter_map(album_of).collect())
    }

    /// An album's editions (the first hundred), without their songs.
    pub fn editions(&self, album: &str) -> Result<Vec<Edition>, Failure> {
        let answer = self.ask("release", &[("release-group", album), ("inc", "media+labels"), ("limit", "100")])?;
        Ok(list(&answer, "releases").iter().filter_map(edition_of).collect())
    }

    /// One edition with its songs, its label and the album it belongs to.
    pub fn release(&self, id: &str) -> Result<Release, Failure> {
        let v = self.ask(&format!("release/{id}"), &[("inc", "recordings+artist-credits+labels+release-groups")])?;
        let unreadable = || Failure::Other("the answer could not be read".into());
        let edition = edition_of(&v).ok_or_else(unreadable)?;
        let mut album = v.get("release-group").and_then(album_of).ok_or_else(unreadable)?;
        if album.artists.is_empty() {
            album.artists = credits(&v);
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
                });
            }
        }
        Ok(Release { edition, album, songs })
    }

    /// The genres people gave an album at MusicBrainz, the most voted first, five at most.
    pub fn genres(&self, album: &str) -> Result<Vec<String>, Failure> {
        let v = self.ask(&format!("release-group/{album}"), &[("inc", "genres")])?;
        let mut genres: Vec<(i64, String)> = list(&v, "genres").iter().filter_map(|g| Some((g.get("count").and_then(Value::as_i64).unwrap_or(0), word(g, "name")?))).collect();
        genres.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(genres.into_iter().take(5).map(|g| g.1).collect())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The queue: one album at a time, asked for by the pages that show them

#[derive(Default)]
pub struct Covers {
    /// (album id of this session, artist, title)
    queue: Mutex<VecDeque<(String, String, String)>>,
    known: Mutex<HashSet<String>>,
    wake: Condvar,
    started: AtomicBool,
}

fn images_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("images");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// An album with no cover of its own, as a page asks for it: the cover found online before, by its hash in the
/// image cache; or nothing, and when the person switched online covers on, the album is queued to be looked up.
pub fn cover_for(app: &AppHandle, album_id: &str) -> Option<String> {
    let (artist, title) = library::album_named(app, album_id)?;
    if title.trim().is_empty() {
        return None;
    }
    let key = album_key(&artist, &title);
    let (row, on): (Option<(String, Option<String>)>, bool) = {
        let db = app.state::<Db>();
        let conn = db.conn().ok()?;
        (
            conn.query_row("SELECT state, cover FROM album_art WHERE key = ?1", [&key], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten(),
            online::setting(&conn, SETTING).as_deref() == Some("1"),
        )
    };
    match row {
        Some((state, Some(hash))) if state == "found" => images_dir(app).join(format!("{hash}.jpg")).is_file().then_some(hash),
        // Asked before and nothing found: not asked again by itself.
        Some((state, _)) if state != "failed" => None,
        _ => {
            if on {
                let state = app.state::<Covers>();
                if state.known.lock().unwrap().insert(key) {
                    state.queue.lock().unwrap().push_back((album_id.to_string(), artist, title));
                    if !state.started.swap(true, Ordering::SeqCst) {
                        let app = app.clone();
                        std::thread::Builder::new().name("covers".into()).spawn(move || worker(app)).ok();
                    }
                    state.wake.notify_one();
                }
            }
            None
        }
    }
}

fn announce(app: &AppHandle) {
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

fn worker(app: AppHandle) {
    let state = app.state::<Covers>();
    let cache = images_dir(&app);
    let http = Http::new();
    let mut conn: Option<Connection> = None;
    let (mut found, mut failures, mut announced) = (0usize, 0usize, Instant::now());
    loop {
        let (album_id, artist, title) = {
            let mut queue = state.queue.lock().unwrap();
            loop {
                if let Some(next) = queue.pop_front() {
                    break next;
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
        match look_up(db, &cache, &http, &artist, &title, || std::thread::sleep(BETWEEN_CALLS)) {
            Ok(true) => {
                failures = 0;
                found += 1;
                // The page asks for this album's cover again and gets the one that was found.
                library::forget_cover(&app, &album_id);
            }
            Ok(false) => failures = 0,
            Err(_) => {
                let _ = db.execute("INSERT OR REPLACE INTO album_art(key, state, tried_at) VALUES (?1, 'failed', ?2)", params![album_key(&artist, &title), db::now()]);
                state.known.lock().unwrap().remove(&album_key(&artist, &title));
                failures += 1;
                if failures >= 3 {
                    // No connection: what waits is dropped and asked again when its page is next shown.
                    let mut queue = state.queue.lock().unwrap();
                    let mut known = state.known.lock().unwrap();
                    for (_, a, t) in queue.drain(..) {
                        known.remove(&album_key(&a, &t));
                    }
                    failures = 0;
                }
            }
        }
        if found > 0 && announced.elapsed() > ANNOUNCE_EVERY {
            announce(&app);
            (found, announced) = (0, Instant::now());
        }
        std::thread::sleep(BETWEEN_CALLS);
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
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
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
        let fake = Fake::start(vec![("/ws/release-group/", 200, GROUPS.as_bytes().to_vec()), ("/caa/release-group/bbb/front-500", 200, jpeg())]);
        std::env::set_var("PASTEL_MUSICBRAINZ_URL", format!("{}/ws", fake.url));
        std::env::set_var("PASTEL_COVERART_URL", format!("{}/caa", fake.url));
        let http = Http::new();
        // The title must be the album's and the artist one of the credited ones
        assert_eq!(search(&http, "Joni Mitchell", "Blue").unwrap(), Some(Group { mbid: "bbb".into(), year: Some(1971) }));
        assert_eq!(search(&http, "Nobody", "Blue").unwrap(), None);
        assert_eq!(search(&http, "Joni Mitchell", "Court and Spark").unwrap(), None);
        let asked = fake.asked().into_iter().find(|a| a.contains("release-group/?")).unwrap();
        assert!(asked.contains("fmt=json") && asked.contains("releasegroup"), "{asked}");

        let mut conn = Connection::open_in_memory().unwrap();
        db::migrate(&mut conn).unwrap();
        let cache = std::env::temp_dir().join(format!("pmp-covers-{}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        assert_eq!(look_up(&conn, &cache, &http, "Joni Mitchell", "Blue", || {}), Ok(true));
        let (state, cover, year): (String, String, u16) = conn.query_row("SELECT state, cover, year FROM album_art WHERE key = ?1", [album_key("joni mitchell", "BLUE")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((state.as_str(), year), ("found", 1971));
        let (w, origin): (u32, String) = conn.query_row("SELECT w, origin FROM images WHERE hash = ?1", [&cover], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((w, origin.as_str()), (500, "caa"));
        assert!(cache.join(format!("{cover}.jpg")).is_file());
        // An album MusicBrainz doesn't have is remembered as asked
        assert_eq!(look_up(&conn, &cache, &http, "Nobody", "Blue", || {}), Ok(false));
        let state: String = conn.query_row("SELECT state FROM album_art WHERE key = ?1", [album_key("Nobody", "Blue")], |r| r.get(0)).unwrap();
        assert_eq!(state, "none");

        std::env::remove_var("PASTEL_MUSICBRAINZ_URL");
        std::env::remove_var("PASTEL_COVERART_URL");
        std::fs::remove_dir_all(cache).ok();
    }
}
