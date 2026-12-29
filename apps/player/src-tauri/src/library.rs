//! The library (Phase 3): what `import.rs` put in `library.db`, shaped for the pages (albums; films and series). It
//! is opened when a media page first needs it, never at launch (D16), and kept in memory until an import, a rescan or
//! a removed place changes it. On that first use the places are checked for changes in the background. The folders
//! are the person's places; a build with the `test-media` feature also adds the repo's `media_to_test` folder (or
//! `PASTEL_TEST_MEDIA`). Read-only: nothing is ever written to the person's folders.
//!
//! The scan below (`scan`, `scan_all`) is the Phase 2 reader, kept for the web version's test library
//! (`bin/library-export.rs`); both share how songs become albums and episodes become series (`assemble`).

use crate::db::Db;
use crate::formats::{self, MediaKind};
use crate::parse::{self, Kind};
use base64::Engine as _;
use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use walkdir::WalkDir;

pub(crate) const FOLDER_COVERS: &[&str] = &["cover.jpg", "folder.jpg", "front.jpg", "album.jpg", "cover.png", "folder.png"];
/// How many of an album's songs are opened to look for its cover.
pub(crate) const COVER_FILES: usize = 3;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LibTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub number: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<u32>,
    /// Seconds.
    pub duration: f64,
    pub path: String,
    /// Set when the file has tags but no audio the engine can read.
    pub unplayable: bool,
    /// When it joined the library, in seconds since 1970; 0 for a file read without the database.
    pub added_at: i64,
    /// The file isn't where the library has it ("Can't find this file").
    pub missing: bool,
    /// Its audio's bitrate in kbit/s, as the file says, or worked out from its size while it was not read yet; 0
    /// when not known.
    #[serde(skip_serializing_if = "is_zero")]
    pub kbps: u32,
    /// It keeps every bit (FLAC, WAV, Apple Lossless…).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lossless: bool,
    /// A lossless file's bit depth and sample rate, to tell two of them apart; 0 when not known.
    #[serde(skip)]
    pub bit_depth: u8,
    #[serde(skip)]
    pub sample_rate: u32,
    /// The song is in the library more than once and this is not the copy that shows and plays (`albums.rs`): the
    /// id of the one that is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    /// How many other copies of it the library holds.
    #[serde(skip_serializing_if = "is_zero")]
    pub copies: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What an album is called by itself, when the person gave it another name.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AlbumSaid {
    pub title: String,
    pub artist: String,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct LibAlbum {
    pub id: String,
    /// What it is asked about by, and what is kept about it under (`music_lookup::key`): unlike `id`, the same at
    /// every start.
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    /// Its songs that show, in order: one of each (`albums::one_of_each`).
    pub track_ids: Vec<String>,
    /// How many songs the album has: those of the edition it was matched with, else the highest number its files
    /// name; nothing when that is not known.
    pub total: Option<u32>,
    /// Its discs that have a name of their own, by number ("Paris 1937"): `music_groups::disc_names`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub disc_names: BTreeMap<u32, String>,
    /// The keys of the albums that were made one with this one because they were matched with the same album
    /// (`merge_matched`): what is kept about them stays.
    #[serde(skip)]
    pub also: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<AlbumSaid>,
    /// What the person's edits of it are kept under (`album_edits`): one, or several for an album made of several;
    /// none for the songs without an album.
    #[serde(skip)]
    pub raw: Vec<String>,
    /// The person's own words about it, and what those fields were before.
    #[serde(skip)]
    pub own: crate::music_edits::Words,
    #[serde(skip)]
    pub was: crate::edits::Was,
    /// Names it was kept under before a set of discs was one album (artist, title): `music_lookup::follow`.
    #[serde(skip)]
    pub former: Vec<(String, String)>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LibVideo {
    pub id: String,
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// The last episode of a file that holds several.
    pub last_episode: Option<u32>,
    /// An episode's own title, when its file name (or its `.nfo`) gives one.
    pub episode_title: Option<String>,
    pub file_name: String,
    pub path: String,
    /// Seconds, from the quick probe.
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// From a `.nfo` or a sidecar.
    pub overview: Option<String>,
    pub genres: Vec<String>,
    /// What it is grouped by (`categories.rs`).
    pub categories: Vec<String>,
    /// Its age rating, as TMDB has it for the country of the app's language ("R", "12"), or the person's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certification: Option<String>,
    /// The saga a film is of (what TMDB calls its collection), when it is of one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saga: Option<LibSaga>,
    /// Its name where it was made, when that is another than its title: TMDB's, or the person's own. The search finds
    /// a title by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    /// Images (`library_image`): the art beside the file, or for a backdrop that has none, a frame of the video.
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    /// One frame of the video, small (`frames.rs`): an episode's picture.
    pub still: Option<String>,
    /// A frame was asked of this file already; not for the pages.
    #[serde(skip)]
    pub frames_tried: bool,
    /// Out of ten, and whose it is: "IMDb" (through OMDb), "TMDB", or nothing for one from a `.nfo`.
    pub rating: Option<f64>,
    pub rating_source: Option<String>,
    /// TMDB knows this title (found by itself, or picked by the person).
    pub matched: bool,
    /// When it joined the library, in seconds since 1970. For a file read without the database (the web version's
    /// test library): when it was last changed, which stands in for it.
    pub added_at: i64,
    /// When the file itself was last changed, in seconds since 1970; 0 when it is not known. A clip that was not
    /// downloaded with its day shows this one.
    pub modified: i64,
    /// The file isn't where the library has it ("Can't find this file").
    pub missing: bool,
    /// The file's size in bytes; 0 when it is not known.
    pub size: u64,
    /// "HDR10" or "HLG", and the most channels of its audio ("5.1"): read in the background (`tech.rs`).
    pub hdr: Option<String>,
    pub channels: Option<String>,
    /// The languages of its audio and of its subtitles, as the file says them: "eng,jpn".
    pub audio: Option<String>,
    pub subtitles: Option<String>,
    /// "film" or "clip": the shelf it is on (`clips.rs` has the one rule for it).
    pub shelf: Option<String>,
    /// What the person said it is, "film" or "clip" (`corrections.rs`), when they said; not for the pages.
    #[serde(skip)]
    pub said_shelf: Option<String>,
    /// A clip's kind, when the app is sure of it or the person said it: "music", "web", "home" or "short".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_kind: Option<String>,
    /// What yt-dlp wrote of a video it downloaded: who put it online, the day ("2024-03-09"), the page it is from,
    /// and a music video's artist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploaded: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// yt-dlp's file is beside it; not for the pages.
    #[serde(skip)]
    pub web: bool,
    /// A film's extras (its trailer, a making-of): files of the library that are shown with the film, not on a shelf.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<LibVideo>,
    /// What an extra is: "trailer", "featurette", "behind", "deleted", "interview", "sample" or "other".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_kind: Option<String>,
    /// Its path below its place, with `/`; not for the pages.
    #[serde(skip)]
    pub rel: String,
    /// The person said what this file is.
    pub marked: bool,
    /// What an episode's file name calls it, before anything was looked up; not for the pages.
    #[serde(skip)]
    pub file_title: Option<String>,
    /// The files of one film, the best first, when there are several (this one among them); empty for a single file.
    pub versions: Vec<LibVersion>,
    /// The files of a film that is in several (CD 1, CD 2), in the order they play; empty for a film in one file. This
    /// one is then the first of them, with the length and the size of them all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<LibPart>,
    /// Its name and year from before the person's own, when they gave it one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<Said>,
    /// TMDB's "adult" mark (a film's; an episode has none of its own).
    #[serde(skip)]
    pub adult: bool,
    /// Not for every eye: the person said so, or its "adult" mark or age rating does (`privacy`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nsfw: bool,
    /// Hidden right now: by one of its labels, or as NSFW while those are hidden. Never sent: a hidden title is
    /// taken out before the library leaves (`privacy::strip`).
    #[serde(skip)]
    pub private: bool,
}

/// One file of a film that has several.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibVersion {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub size: u64,
    pub hdr: Option<String>,
    pub channels: Option<String>,
    pub audio: Option<String>,
    pub subtitles: Option<String>,
    pub missing: bool,
    /// What the person calls it.
    pub label: Option<String>,
    /// What its name says it is ("Director's cut", "Extended"), when it does.
    pub edition: Option<String>,
    /// With the film by its name alone, and much shorter than it (`same_film`): likely something else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub doubt: bool,
    /// Its files, when this copy is in several: as `LibVideo::parts`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<LibPart>,
}

/// A saga: films that belong together, which TMDB calls a collection. Its number there and its name. "Collection"
/// is the person's own word in this app, so TMDB's is never shown under it.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct LibSaga {
    pub id: u64,
    pub name: String,
}

/// A saga's name as it is shown: TMDB's, without the " Collection" it ends in ("Alien Collection" is "Alien").
pub fn saga_name(name: &str) -> String {
    let name = name.trim();
    let cut = name.len().saturating_sub(" collection".len());
    match name.is_char_boundary(cut) && cut > 0 && name[cut..].eq_ignore_ascii_case(" collection") {
        true => name[..cut].trim_end().to_string(),
        false => name.to_string(),
    }
}

/// One file of a film that is in several.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibPart {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub duration: Option<f64>,
    pub size: u64,
    pub missing: bool,
}

/// A file of a title: its id ("v12"), its path, and whether it can't be found.
pub struct TitleFile<'a> {
    pub id: &'a str,
    pub path: &'a str,
    pub missing: bool,
}

impl LibVideo {
    /// Every file of the title: its versions, each with its parts; itself when it is one file.
    pub fn files(&self) -> Vec<TitleFile<'_>> {
        fn of<'a>(parts: &'a [LibPart], id: &'a str, path: &'a str, missing: bool) -> Vec<TitleFile<'a>> {
            if parts.is_empty() {
                vec![TitleFile { id, path, missing }]
            } else {
                parts.iter().map(|p| TitleFile { id: &p.id, path: &p.path, missing: p.missing }).collect()
            }
        }
        if self.versions.is_empty() {
            of(&self.parts, &self.id, &self.path, self.missing)
        } else {
            self.versions.iter().flat_map(|v| of(&v.parts, &v.id, &v.path, v.missing)).collect()
        }
    }
}

/// What a title was called before the person gave it a name or a year of their own in Edit details (`edits.rs`):
/// what it is still looked for by, in Find online and "What is this?".
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub title: String,
    pub year: Option<u16>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct LibSeries {
    pub id: String,
    /// What its episodes are grouped under (`parse::series_key`): the same from one reading to the next, unlike `id`.
    pub key: String,
    pub title: String,
    pub poster: Option<String>,
    /// The art in its folder, or else a frame of one of its episodes (`frames.rs`).
    pub backdrop: Option<String>,
    /// From `tvshow.nfo` in its folder.
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    /// What it is grouped by (`categories.rs`).
    pub categories: Vec<String>,
    /// Its age rating, as a film's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certification: Option<String>,
    /// Its name where it was made, as a film's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    pub rating: Option<f64>,
    /// "IMDb" (through OMDb), "TMDB", or nothing for a rating from `tvshow.nfo`.
    pub rating_source: Option<String>,
    /// TMDB knows this series.
    pub matched: bool,
    /// Its name and year from before the person's own, when they gave it one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<Said>,
    /// As a film's: TMDB's "adult" mark, not for every eye, hidden right now.
    #[serde(skip)]
    pub adult: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nsfw: bool,
    #[serde(skip)]
    pub private: bool,
    pub episodes: Vec<LibVideo>,
    /// The series' extras (a trailer, a making-of): files the person said are its, shown on its page (`clips.rs`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<LibVideo>,
    /// A frame was asked for its backdrop already and gave none; not for the pages.
    #[serde(skip)]
    pub frame_tried: bool,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    /// The folders it comes from, as shown to people; empty when there are none.
    pub roots: Vec<String>,
    pub tracks: Vec<LibTrack>,
    pub albums: Vec<LibAlbum>,
    pub movies: Vec<LibVideo>,
    pub series: Vec<LibSeries>,
    pub scan_ms: u64,
    /// What the fields a person edited were before (`edits.rs`), by title ("movie:v12", "show:dark", "episode:v5")
    /// and field: what "Use automatic" brings back, and the name TMDB is asked by. Not for the pages.
    #[serde(skip)]
    pub automatic: HashMap<String, crate::edits::Was>,
    /// The same for the songs, by their id (`music_groups.rs`); an album has its own (`LibAlbum::was`).
    #[serde(skip)]
    pub songs_were: HashMap<String, crate::edits::Was>,
}

#[derive(Default)]
pub struct LibraryState {
    /// The places' folders (canonical), and the test folder in a build that has one: the engine opens files in them.
    folders: Mutex<Vec<PathBuf>>,
    /// The database is open, `library-folders.json` moved into it, the places known.
    ready: AtomicBool,
    /// Grows at every change: a library built before a change is not kept.
    generation: AtomicU64,
    library: Mutex<Option<Library>>,
    /// Album id → the files to look in for its cover, and the cover's hash in the image cache once it is known.
    cover_sources: Mutex<HashMap<String, Vec<PathBuf>>>,
    covers: Mutex<HashMap<String, Option<String>>>,
    /// Album id → the cover the person chose for it (`album_covers.rs`).
    picked_covers: Mutex<HashMap<String, String>>,
}

/// The test folder, in a build that has one.
pub fn root() -> Option<PathBuf> {
    if !cfg!(feature = "test-media") {
        return None;
    }
    let p = std::env::var("PASTEL_TEST_MEDIA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../media_to_test")));
    p.canonicalize().ok().filter(|p| p.is_dir())
}

/// Whether the engine may open this path: a file in the library, or inside one of its places.
pub fn allowed(app: &AppHandle, path: &str) -> bool {
    let Ok(p) = Path::new(path).canonicalize() else { return false };
    if !p.is_file() {
        return false;
    }
    let state = app.state::<LibraryState>();
    if state.folders.lock().unwrap().iter().any(|r| p.starts_with(r)) {
        return true;
    }
    // A file added on its own: only once the library is open (a page showed it).
    state.ready.load(Ordering::SeqCst)
        && app.state::<Db>().conn().ok().is_some_and(|c| c.query_row("SELECT 1 FROM files WHERE path = ?1", [p.to_string_lossy()], |_| Ok(())).is_ok())
}

/// A folder as people see it: without Windows' `\\?\` long-path prefix.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

fn folders_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("library-folders.json"))
}

/// The folders of Phase 2's `library-folders.json` become places (filters "Everything", as they were read), once.
/// They are imported by the first check for changes. The file is renamed, not deleted.
fn move_folders_file(app: &AppHandle, conn: &Connection) {
    let Some(file) = folders_file(app).filter(|f| f.is_file()) else { return };
    let saved: Vec<String> = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    for folder in saved {
        let p = PathBuf::from(&folder);
        let p = p.canonicalize().unwrap_or(p);
        let _ = crate::import::adopt_folder(conn, &p, &crate::filters::Filters::everything());
    }
    let _ = std::fs::rename(&file, file.with_extension("moved-to-library-db.json"));
}

/// Opens the library database on its first use: moves the old folder list in, adds a test build's folder, and
/// learns the places. Cheap after the first call.
pub fn ensure_ready(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<LibraryState>();
    if state.ready.load(Ordering::SeqCst) {
        return Ok(());
    }
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        move_folders_file(app, &conn);
        if let Some(test) = root() {
            let _ = crate::import::adopt_folder(&conn, &test, &crate::filters::Filters::everything());
        }
    }
    state.ready.store(true, Ordering::SeqCst);
    refresh_places(app);
    crate::online_work::keep_terms(app);
    Ok(())
}

/// Reads the places' folders again (after one is added or removed).
pub fn refresh_places(app: &AppHandle) {
    let db = app.state::<Db>();
    let Ok(conn) = db.conn() else { return };
    let places: Vec<PathBuf> = crate::import::places(&conn).into_iter().map(|p| p.root).chain(root()).collect();
    drop(conn);
    *app.state::<LibraryState>().folders.lock().unwrap() = places;
}

/// An album of the library in memory: its artist ("" for a compilation) and title.
pub fn album_named(app: &AppHandle, album_id: &str) -> Option<(String, String, String)> {
    let state = app.state::<LibraryState>();
    let lib = state.library.lock().unwrap();
    lib.as_ref()?.albums.iter().find(|a| a.id == album_id).map(|a| (a.key.clone(), a.artist.clone(), a.title.clone()))
}

/// Grows every time the library in memory is forgotten.
pub fn changes(app: &AppHandle) -> u64 {
    app.state::<LibraryState>().generation.load(Ordering::SeqCst)
}

/// An album's cover is asked for again the next time a page wants it (one was found online).
pub fn forget_cover(app: &AppHandle, album_id: &str) {
    app.state::<LibraryState>().covers.lock().unwrap().remove(album_id);
}

/// The person chose an album's cover, or let go of it (nothing): shown from now on, before the library is read again.
pub fn cover_picked(app: &AppHandle, album_id: &str, hash: Option<&str>) {
    let state = app.state::<LibraryState>();
    let mut picked = state.picked_covers.lock().unwrap();
    match hash {
        Some(hash) => picked.insert(album_id.to_string(), hash.to_string()),
        None => picked.remove(album_id),
    };
    drop(picked);
    forget_cover(app, album_id);
}

/// The files an album's cover may come from.
pub fn cover_files(app: &AppHandle, album_id: &str) -> Vec<PathBuf> {
    app.state::<LibraryState>().cover_sources.lock().unwrap().get(album_id).cloned().unwrap_or_default()
}

/// Every album that had no cover is asked again the next time a page wants it.
pub fn forget_missing_covers(app: &AppHandle) {
    app.state::<LibraryState>().covers.lock().unwrap().retain(|_, cover| cover.is_some());
}

/// A series' episodes as the library in memory has them (file id, season, number), by the series' key.
pub fn episodes_of(app: &AppHandle, key: &str) -> Vec<crate::numbering::File> {
    let state = app.state::<LibraryState>();
    let lib = state.library.lock().unwrap();
    let Some(series) = lib.as_ref().and_then(|l| l.series.iter().find(|s| s.key == key)) else { return vec![] };
    series.episodes.iter().filter_map(episode_file).collect()
}

/// An episode as the lookups take it: its file, what it says of its place, and its own name.
pub fn episode_file(e: &LibVideo) -> Option<crate::numbering::File> {
    Some(crate::numbering::File { id: e.id.strip_prefix('v')?.parse().ok()?, season: e.season, number: e.episode?, last: e.last_episode, title: e.file_title.clone() })
}

/// Every album's cover is asked for again the next time a page wants it (the cache was cleared: their files are gone).
pub fn forget_covers(app: &AppHandle) {
    app.state::<LibraryState>().covers.lock().unwrap().clear();
}

/// Forgets the library built in memory but keeps the songs' covers: for a change that touches no file (a picture
/// was made, a title was matched).
pub fn forget_library(app: &AppHandle) {
    let state = app.state::<LibraryState>();
    state.generation.fetch_add(1, Ordering::SeqCst);
    *state.library.lock().unwrap() = None;
    crate::privacy::forget(app);
}

/// Forgets the library built in memory: the next `library_get` reads the database again.
pub fn invalidate(app: &AppHandle) {
    let state = app.state::<LibraryState>();
    state.generation.fetch_add(1, Ordering::SeqCst);
    *state.library.lock().unwrap() = None;
    crate::privacy::forget(app);
    state.cover_sources.lock().unwrap().clear();
    state.picked_covers.lock().unwrap().clear();
    state.covers.lock().unwrap().clear();
}

/// First non-empty value of a field over the file's tags, primary first: an MP3 with only ID3v1 has an empty
/// ID3v2 as its primary tag (S6).
fn text(tf: &TaggedFile, get: impl Fn(&Tag) -> Option<String>) -> String {
    let primary = tf.primary_tag();
    primary
        .into_iter()
        .chain(tf.tags().iter().filter(|t| Some(t.tag_type()) != primary.map(|p| p.tag_type())))
        .filter_map(|t| get(t).map(|s| s.trim().to_string()))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

fn number(tf: &TaggedFile, get: impl Fn(&Tag) -> Option<u32>) -> Option<u32> {
    tf.tags().iter().find_map(get)
}

/// An MP3's length in seconds without its tags: from the first frame's count of frames (a Xing or Info header)
/// or else from its bitrate and the file's size. A fair guess for a song whose tags can't be read.
fn mp3_seconds(path: &Path) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    if !path.extension()?.to_string_lossy().eq_ignore_ascii_case("mp3") {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut head = [0u8; 10];
    f.read_exact(&mut head).ok()?;
    // An ID3v2 tag says how long it is; one that lies (past the file's end) is not believed
    let mut start = 0u64;
    if &head[..3] == b"ID3" {
        start = 10 + (((head[6] & 0x7f) as u64) << 21 | ((head[7] & 0x7f) as u64) << 14 | ((head[8] & 0x7f) as u64) << 7 | (head[9] & 0x7f) as u64);
        if start >= len {
            start = 0;
        }
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = vec![];
    f.take(128 * 1024).read_to_end(&mut buf).ok()?;
    for i in 0..buf.len().saturating_sub(4) {
        if buf[i] != 0xFF || buf[i + 1] & 0xE0 != 0xE0 {
            continue;
        }
        let (version, layer) = ((buf[i + 1] >> 3) & 3, (buf[i + 1] >> 1) & 3);
        let (bitrate, rate) = ((buf[i + 2] >> 4) as usize, ((buf[i + 2] >> 2) & 3) as usize);
        if version == 1 || layer != 1 || bitrate == 0 || bitrate == 15 || rate == 3 {
            continue;
        }
        let v1 = version == 3;
        let kbps = if v1 { [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320][bitrate] } else { [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160][bitrate] };
        let hz = [44100u32, 48000, 32000][rate] >> if v1 { 0 } else if version == 2 { 1 } else { 2 };
        let samples = if v1 { 1152.0 } else { 576.0 };
        let frame = &buf[i..(i + 200).min(buf.len())];
        if let Some(x) = frame.windows(4).position(|w| w == b"Xing" || w == b"Info") {
            if frame.len() >= x + 12 && frame[x + 7] & 1 == 1 {
                let frames = u32::from_be_bytes([frame[x + 8], frame[x + 9], frame[x + 10], frame[x + 11]]) as f64;
                if frames > 0.0 {
                    return Some(frames * samples / hz as f64);
                }
            }
        }
        return Some((len - start - i as u64) as f64 * 8.0 / (kbps as f64 * 1000.0));
    }
    None
}

/// A song whose tags can't be read is still a song, and still in the library: named by its file ("07 - Title.mp3"
/// gives its number too), in an album named after its folder. Its length is worked out for an MP3; for the rest it
/// is filled in the first time the song plays.
fn track_from_name(path: &Path) -> Option<(LibTrack, String)> {
    if std::fs::metadata(path).ok()?.len() == 0 {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().to_string();
    // "07 - Title", "07. Title", "07 Title", "1-07 Title"; not "99 Luftballons"
    let (disc, number, title) = match crate::albums::number_in_name(&stem) {
        Some((disc, number, rest)) => (disc, Some(number), rest.to_string()),
        None => (None, None, stem.clone()),
    };
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let duration = mp3_seconds(path).unwrap_or(0.0);
    let kbps = crate::albums::estimated_kbps(size, duration);
    let album = path.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let track = LibTrack {
        id: String::new(),
        title,
        artist: String::new(),
        album,
        number,
        disc,
        year: None,
        duration,
        path: path.to_string_lossy().to_string(),
        unplayable: false,
        added_at: 0,
        missing: false,
        kbps,
        lossless: crate::albums::lossless(&path.to_string_lossy(), 0, kbps),
        ..Default::default()
    };
    Some((track, String::new()))
}

/// What a song's tags say beyond its names (migration 022): its genre, whether its album is marked a compilation,
/// its label, and the ids MusicBrainz Picard writes, by which an album is known without a search.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTags {
    pub genre: Option<String>,
    pub compilation: bool,
    pub label: Option<String>,
    /// One edition of the album ("MusicBrainz Album Id").
    pub mb_release: Option<String>,
    /// The album itself ("MusicBrainz Release Group Id").
    pub mb_group: Option<String>,
    /// The album artist's id, else the song's artist's.
    pub mb_artist: Option<String>,
    pub mb_recording: Option<String>,
    pub mb_track: Option<String>,
    /// How good a copy the file is (migration 024): its audio's bitrate in kbit/s, its sample rate in Hz, and a
    /// lossless file's bit depth.
    pub kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
}

/// Whether a text is one of MusicBrainz's ids: 36 characters, hex digits in five groups.
pub fn is_mbid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn tag_text(tf: &TaggedFile, get: impl Fn(&Tag) -> Option<&str>) -> Option<String> {
    Some(text(tf, |t| get(t).map(String::from))).filter(|s| !s.is_empty())
}

fn track_tags(tf: &TaggedFile) -> TrackTags {
    // A song by two artists carries two ids: the first is kept. Anything that is not an id is no id.
    let id = |s: Option<String>| s.and_then(|s| s.split(['/', ';', ',', ' ', '\0']).map(|p| p.trim().to_lowercase()).find(|p| is_mbid(p)));
    TrackTags {
        genre: tag_text(tf, |t| t.get_string(ItemKey::Genre)),
        compilation: tag_text(tf, |t| t.get_string(ItemKey::FlagCompilation)).is_some_and(|v| v != "0"),
        // An MP3's tag has the label as its publisher (TPUB); the others name it LABEL.
        label: tag_text(tf, |t| t.get_string(ItemKey::Label)).or_else(|| tag_text(tf, |t| t.get_string(ItemKey::Publisher))),
        mb_release: id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzReleaseId))),
        mb_group: id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzReleaseGroupId))),
        mb_artist: id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzReleaseArtistId))).or_else(|| id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzArtistId)))),
        mb_recording: id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzRecordingId))),
        mb_track: id(tag_text(tf, |t| t.get_string(ItemKey::MusicBrainzTrackId))),
        kbps: tf.properties().audio_bitrate().filter(|k| *k > 0),
        sample_rate: tf.properties().sample_rate().filter(|r| *r > 0),
        bit_depth: tf.properties().bit_depth().filter(|b| *b > 0),
    }
}

/// One song's tags and length (cover art skipped), and its album artist. A song whose tags can't be read is named by
/// its file (`track_from_name`); `None` only for a file that can't be opened or is empty.
pub(crate) fn read_track(path: &Path) -> Option<(LibTrack, String)> {
    read_track_full(path).map(|(track, album_artist, _)| (track, album_artist))
}

/// `read_track`, with what the tags say besides (`TrackTags`); nothing of that for a song named by its file.
pub(crate) fn read_track_full(path: &Path) -> Option<(LibTrack, String, TrackTags)> {
    let opts = ParseOptions::new().read_cover_art(false);
    let (tf, unplayable) = match Probe::open(path).ok()?.options(opts).read() {
        Ok(tf) => (tf, false),
        // Tags but no readable audio (a downloader left only the tag): keep it, flagged (S6).
        Err(_) => match Probe::open(path).ok()?.options(ParseOptions::new().read_cover_art(false).read_properties(false).parsing_mode(ParsingMode::Relaxed)).read() {
            Ok(tf) => (tf, true),
            Err(_) => return track_from_name(path).map(|(track, album_artist)| (track, album_artist, TrackTags::default())),
        },
    };
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let title = Some(text(&tf, |t| t.title().map(|s| s.to_string()))).filter(|s| !s.is_empty()).unwrap_or(stem);
    let album_artist = text(&tf, |t| t.get_string(ItemKey::AlbumArtist).map(String::from));
    let artist = text(&tf, |t| t.artist().map(|s| s.to_string()));
    let tags = track_tags(&tf);
    let (kbps, bit_depth) = (tags.kbps.unwrap_or(0), tags.bit_depth.unwrap_or(0));
    let track = LibTrack {
        id: String::new(),
        title,
        artist: artist.clone(),
        album: text(&tf, |t| t.album().map(|s| s.to_string())),
        number: number(&tf, |t| t.track()),
        disc: number(&tf, |t| t.disk()),
        year: number(&tf, |t| t.date().map(|d| d.year as u32)),
        duration: tf.properties().duration().as_secs_f64(),
        path: path.to_string_lossy().to_string(),
        unplayable,
        added_at: 0,
        missing: false,
        kbps,
        lossless: crate::albums::lossless(&path.to_string_lossy(), bit_depth, kbps),
        bit_depth,
        sample_rate: tags.sample_rate.unwrap_or(0),
        ..Default::default()
    };
    Some((track, if album_artist.is_empty() { artist } else { album_artist }, tags))
}

/// A video as the pages group it: movie or episode, and for an episode the show's folder (above a season folder)
/// or else its parsed title.
pub struct VideoEntry {
    pub video: LibVideo,
    pub kind: Kind,
    pub show_folder: Option<String>,
    pub show_title: String,
    /// The person said what this is: the files around it change nothing.
    pub fixed: bool,
    /// The series the person put it in (`parse::series_key`), over what its folder or name says.
    pub series_key: Option<String>,
}

/// Songs into albums, and of each album's files that are the same song one shows (`music_groups.rs`). Videos into
/// films and series (by the show's folder, or else by their title compared loosely, `parse::series_key`). Ids that
/// are already set are kept (the database's); the others are numbered.
pub fn assemble(roots: Vec<String>, audio: Vec<(LibTrack, String)>, videos: Vec<VideoEntry>) -> (Library, HashMap<String, Vec<PathBuf>>) {
    assemble_with(roots, audio, videos, &Default::default())
}

/// `assemble`, with what the person wrote about their music over it.
fn assemble_with(roots: Vec<String>, audio: Vec<(LibTrack, String)>, mut videos: Vec<VideoEntry>, music: &crate::music_edits::MusicEdits) -> (Library, HashMap<String, Vec<PathBuf>>) {
    settle_folders(&mut videos);
    let music = crate::music_groups::group(&roots, audio, music);
    let sources = music.sources;
    let mut lib = Library { roots, tracks: music.tracks, albums: music.albums, songs_were: music.was, ..Default::default() };

    #[derive(Default)]
    struct Show {
        folder: Option<String>,
        titles: Vec<String>,
        episodes: Vec<LibVideo>,
    }
    let mut series: BTreeMap<String, Show> = BTreeMap::new();
    for (i, mut e) in videos.into_iter().enumerate() {
        if e.video.id.is_empty() {
            e.video.id = format!("v{i}");
        }
        match e.kind {
            Kind::Movie => lib.movies.push(e.video),
            Kind::Episode => {
                let key = e.series_key.clone().unwrap_or_else(|| parse::series_key(e.show_folder.as_deref().unwrap_or(&e.show_title)));
                let show = series.entry(key).or_default();
                // A file the person put in a series says nothing about the folder the series is named after.
                if e.series_key.is_none() {
                    show.folder = show.folder.take().or(e.show_folder);
                }
                show.titles.push(e.show_title);
                show.episodes.push(e.video);
            }
        }
    }
    lib.movies.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.year.cmp(&b.year)));
    for (i, (key, mut show)) in series.into_iter().enumerate() {
        show.episodes.sort_by(|a, b| (a.season.unwrap_or(0), a.episode.unwrap_or(0), &a.file_name).cmp(&(b.season.unwrap_or(0), b.episode.unwrap_or(0), &b.file_name)));
        let title = show.folder.unwrap_or_else(|| most_common(&show.titles));
        for e in &mut show.episodes {
            e.title = title.clone();
        }
        let poster = show.episodes.iter().find_map(|e| e.poster.clone());
        // An episode's backdrop is the art of its show's folder.
        let backdrop = show.episodes.iter().find_map(|e| e.backdrop.clone());
        lib.series.push(LibSeries { id: format!("s{i}"), key, title, poster, backdrop, episodes: show.episodes, ..Default::default() });
    }
    (lib, sources)
}

/// Reads a folder: the songs grouped into albums, the videos into movies and series, and for each album the files its cover may come from.
pub fn scan(root: &Path) -> (Library, HashMap<String, Vec<PathBuf>>) {
    scan_all(&[root.to_path_buf()])
}

/// Reads several folders into one library, without the database (the web version's test library).
pub fn scan_all(roots: &[PathBuf]) -> (Library, HashMap<String, Vec<PathBuf>>) {
    let started = std::time::Instant::now();
    let (mut audio, mut video) = (vec![], vec![]);
    for root in roots {
        for e in WalkDir::new(root).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()) {
            match formats::kind_of(e.path()) {
                Some(MediaKind::Audio) => audio.push(e.path().to_path_buf()),
                Some(MediaKind::Video) => video.push((root.clone(), e.path().to_path_buf())),
                None => {}
            }
        }
    }
    // No database, so no day a file was added: when it was last changed stands in, and the pages that list
    // "recently added" have something to order by. Lengths come from the quick probe, as in an import.
    let changed = |p: &Path| {
        let at = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        at.map_or(0, |d| d.as_secs() as i64)
    };
    let tracks = audio
        .iter()
        .filter_map(|p| {
            read_track(p).map(|(mut t, artist)| {
                t.added_at = changed(p);
                (t, artist)
            })
        })
        .collect();
    let videos = video
        .iter()
        .map(|(root, p)| {
            let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
            let parsed = parse::parse(&rel);
            let root_name = root.file_name().map(|n| n.to_string_lossy().into_owned());
            let probed = crate::probe::probe(p).unwrap_or_default();
            VideoEntry {
                video: LibVideo {
                    title: parsed.title.clone(),
                    year: parsed.year,
                    season: parsed.season,
                    episode: parsed.episode,
                    episode_title: parsed.episode_title.clone(),
                    file_name: p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                    path: p.to_string_lossy().to_string(),
                    duration: probed.duration,
                    width: probed.width,
                    height: probed.height,
                    added_at: changed(p),
                    modified: changed(p),
                    ..Default::default()
                },
                kind: parsed.kind,
                show_folder: parse::show_folder_in(&rel, root_name.as_deref()),
                show_title: parsed.title,
                fixed: false,
                series_key: None,
            }
        })
        .collect();
    // Paths keep Windows' long-path prefix (long paths reach the engine intact, S4); the folders are shown without it.
    let (mut lib, sources) = assemble(roots.iter().map(|r| shown(r)).collect(), tracks, videos);
    lib.scan_ms = started.elapsed().as_millis() as u64;
    (lib, sources)
}

/// Reads the videos of each folder together, because a name alone can mislead:
/// - a folder where most episodes are one show's is that show's: its other episodes join it when the folder is named
///   after it or their name is close to it, and its "films" with the show's name or a running number are episodes;
/// - a folder with no episodes whose films differ only by a running number ("Show 01", "Show 02", "Show 03") holds
///   a show named without season marks.
/// Sequels stay films: they carry a year, or a one-digit number and a film's length.
fn settle_folders(videos: &mut [VideoEntry]) {
    let key_of = |e: &VideoEntry| e.series_key.clone().unwrap_or_else(|| parse::series_key(e.show_folder.as_deref().unwrap_or(&e.show_title)));
    let related = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a == b || a.starts_with(&format!("{b} ")) || b.starts_with(&format!("{a} ")));
    let mut by_dir: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, e) in videos.iter().enumerate() {
        let dir = Path::new(&e.video.path).parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
        by_dir.entry(dir).or_default().push(i);
    }
    for idx in by_dir.into_values() {
        if idx.len() < 2 {
            continue;
        }
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for &i in &idx {
            if videos[i].kind == Kind::Episode {
                *counts.entry(key_of(&videos[i])).or_default() += 1;
            }
        }
        let episodes: usize = counts.values().sum();
        let top = counts.iter().filter(|(k, n)| !k.is_empty() && **n >= 2).max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(k, n)| (k.clone(), *n));
        if let Some((top, n)) = top {
            let lead = idx.iter().map(|&i| &videos[i]).find(|e| e.kind == Kind::Episode && key_of(e) == top).map(|e| (e.show_folder.clone(), e.show_title.clone()));
            let Some((lead_folder, lead_title)) = lead else { continue };
            let mut seasons: BTreeMap<u32, usize> = BTreeMap::new();
            for &i in &idx {
                if let (Kind::Episode, Some(s)) = (&videos[i].kind, videos[i].video.season) {
                    *seasons.entry(s).or_default() += 1;
                }
            }
            let season = seasons.into_iter().max_by_key(|(_, c)| *c).map(|(s, _)| s);
            // The folder is the show's own, or one of its seasons', when its name says so
            let folder_key = Path::new(&videos[idx[0]].video.path)
                .ancestors()
                .skip(1)
                .filter_map(|a| a.file_name().map(|f| f.to_string_lossy().into_owned()))
                .find_map(|name| match parse::season_of(&name) {
                    Some((_, None)) => None,
                    Some((_, Some(show))) => Some(show),
                    None => Some(parse::folder_title(&name)),
                })
                .map(|t| parse::series_key(&t))
                .unwrap_or_default();
            let owns = related(&folder_key, &top) && n * 2 >= episodes;
            for &i in &idx {
                let key = key_of(&videos[i]);
                let e = &mut videos[i];
                if e.fixed {
                    continue;
                }
                match e.kind {
                    Kind::Episode => {
                        if key != top && (owns || related(&key, &top)) {
                            e.show_folder = lead_folder.clone();
                            e.show_title = lead_title.clone();
                        }
                    }
                    Kind::Movie => {
                        let number = parse::numbered(&e.video.title);
                        let named = related(&key, &top) || number.as_ref().is_some_and(|(base, ..)| related(&parse::series_key(base), &top));
                        // "Friends with Benefits (2011)" beside two episodes of Friends stays a film
                        let a_film = e.video.year.is_some() && number.is_none() && !owns;
                        if (named && !a_film) || (owns && number.is_some()) {
                            if key != top && number.is_none() && e.video.episode_title.is_none() {
                                e.video.episode_title = Some(e.video.title.clone());
                            }
                            e.kind = Kind::Episode;
                            e.video.episode = number.map(|(_, n, _)| n);
                            e.video.season = if parse::special_of(&e.video.title).is_some() { Some(0) } else { e.video.season.or(season) };
                            e.show_folder = lead_folder.clone();
                            e.show_title = lead_title.clone();
                        }
                    }
                }
            }
            continue;
        }
        let mut runs: BTreeMap<String, Vec<(usize, u32, bool)>> = BTreeMap::new();
        for &i in &idx {
            let e = &videos[i];
            if e.kind == Kind::Movie && e.video.year.is_none() && !e.fixed {
                if let Some((base, n, padded)) = parse::numbered(&e.video.title) {
                    runs.entry(parse::series_key(&base)).or_default().push((i, n, padded));
                }
            }
        }
        for (key, run) in runs {
            let mut numbers: Vec<u32> = run.iter().map(|r| r.1).collect();
            numbers.sort_unstable();
            numbers.dedup();
            let short = run.iter().all(|r| videos[r.0].video.duration.is_some_and(|d| d < 80.0 * 60.0));
            if key.is_empty() || run.len() < 3 || numbers.len() != run.len() || !(run.iter().all(|r| r.2) || short) {
                continue;
            }
            let Some((title, ..)) = parse::numbered(&videos[run[0].0].video.title) else { continue };
            for (i, n, _) in run {
                let e = &mut videos[i];
                e.kind = Kind::Episode;
                e.video.episode = Some(n);
                e.show_title = title.clone();
            }
        }
    }
}

/// The title most episodes use (the shortest of those that tie): "Mr. Robot" over a stray "Mr Robot Season 2".
fn most_common(titles: &[String]) -> String {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for t in titles.iter().filter(|t| !t.is_empty()) {
        *counts.entry(t.as_str()).or_default() += 1;
    }
    counts.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.len().cmp(&a.0.len())).then(b.0.cmp(a.0))).map(|(t, _)| t.to_string()).unwrap_or_default()
}

/// Whether a file of the library can't be found: a check for changes said so, or, for a file added on its own
/// (no library folder is checked for it), it isn't there now.
fn gone(flagged: bool, place: Option<i64>, path: &str) -> bool {
    flagged || (place.is_none() && !Path::new(path).is_file())
}

fn stem_of(path: &str) -> String {
    Path::new(path).file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

fn file_name_of(path: &str) -> String {
    Path::new(path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The library as the pages show it, from the database: every file it holds, the ones that can't be found marked
/// `missing` ("Can't find this file"); the person's corrections over the `.nfo` over the file name.
pub fn from_db(conn: &Connection) -> rusqlite::Result<(Library, HashMap<String, Vec<PathBuf>>)> {
    let started = std::time::Instant::now();
    let roots: Vec<String> = crate::import::places(conn).iter().map(|p| shown(&p.root)).collect();
    let audio = conn
        .prepare(
            "SELECT f.id, f.path, t.title, t.artist, t.album_artist, t.album, t.track_no, t.disc_no, t.year, t.duration_ms, t.problem, f.added_at,
                    f.missing, f.place_id, t.bitrate, t.sample_rate, t.bit_depth, f.size
             FROM tracks t JOIN files f ON f.id = t.file_id WHERE f.removed_at IS NULL",
        )?
        .query_map([], |r| {
            let path: String = r.get(1)?;
            let duration = r.get::<_, i64>(9)? as f64 / 1000.0;
            let bit_depth = r.get::<_, Option<u8>>(16)?.unwrap_or(0);
            // The file's own bitrate; while it was not read yet, the one its size and length give.
            let kbps = r.get::<_, Option<u32>>(14)?.unwrap_or_else(|| crate::albums::estimated_kbps(r.get::<_, i64>(17).unwrap_or(0).max(0) as u64, duration));
            Ok((
                LibTrack {
                    kbps,
                    lossless: crate::albums::lossless(&path, bit_depth, kbps),
                    bit_depth,
                    sample_rate: r.get::<_, Option<u32>>(15)?.unwrap_or(0),
                    copy_of: None,
                    copies: 0,
                    id: format!("t{}", r.get::<_, i64>(0)?),
                    missing: gone(r.get(12)?, r.get(13)?, &path),
                    path,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    album: r.get(5)?,
                    number: r.get(6)?,
                    disc: r.get(7)?,
                    year: r.get(8)?,
                    duration,
                    unplayable: r.get::<_, Option<String>>(10)?.is_some(),
                    added_at: r.get(11)?,
                },
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let videos = conn
        .prepare(
            "SELECT f.id, f.path, o.kind, v.title, o.year, o.season,
                    o.episode, v.episode_title, v.show_folder, v.poster, v.backdrop, v.duration_ms, v.width, v.height,
                    -- Field by field: what stands beside the file, else TMDB's. An empty one never wins.
                    o.title, COALESCE(NULLIF(m.title, ''), NULLIF(t.title, '')), COALESCE(m.year, t.year), COALESCE(NULLIF(m.overview, ''), NULLIF(t.overview, '')),
                    COALESCE(NULLIF(m.genres, ''), NULLIF(t.genres, '')), p.path, f.added_at, f.missing, f.place_id, v.still, v.frames_tried,
                    m.rating,
                    (SELECT rating FROM metadata WHERE file_id = f.id AND source = 'omdb'),
                    (SELECT rating FROM metadata WHERE file_id = f.id AND source = 'tmdb'),
                    (SELECT external_id FROM metadata WHERE file_id = f.id AND source = 'tmdb'),
                    o.external_id, f.size, k.hdr, k.channels, k.audio, k.subtitles, f.mtime
             FROM videos v JOIN files f ON f.id = v.file_id
             LEFT JOIN places p ON p.id = f.place_id
             LEFT JOIN overrides o ON o.file_id = f.id
             LEFT JOIN metadata m ON m.id = (SELECT id FROM metadata WHERE file_id = f.id AND source IN ('nfo', 'sidecar', 'ytdlp')
                                             ORDER BY CASE source WHEN 'nfo' THEN 0 WHEN 'sidecar' THEN 1 ELSE 2 END LIMIT 1)
             LEFT JOIN metadata t ON t.file_id = f.id AND t.source = 'tmdb'
             LEFT JOIN file_tech k ON k.file_id = f.id
             WHERE f.removed_at IS NULL",
        )?
        .query_map([], |r| {
            let path: String = r.get(1)?;
            // The name is read again here, not taken from what the import wrote down: the parser's later fixes then
            // reach files that are already in the library, with no rescan. The person's corrections still come first.
            let place: Option<String> = r.get(19)?;
            let rel = crate::import::rel_of(place.as_deref().map(Path::new), Path::new(&path));
            let parsed = parse::parse(&rel);
            let place_name = place.as_deref().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().into_owned());
            let (over_kind, over_id): (Option<String>, Option<String>) = (r.get(2)?, r.get(29)?);
            let kind = match over_kind.as_deref() {
                Some("movie" | "clip") => Kind::Movie,
                Some(_) => Kind::Episode,
                None => parsed.kind.clone(),
            };
            let parsed_title = parsed.title.clone();
            let (over_title, meta_title): (Option<String>, Option<String>) = (r.get(14)?, r.get(15)?);
            // A film's `.nfo` names the film; an episode's names the episode (its show comes from the folder or name).
            let (title, episode_title) = match kind {
                Kind::Movie => (over_title.clone().or(meta_title).unwrap_or_else(|| parsed_title.clone()), parsed.episode_title.clone()),
                // A file whose name reads as a film's and that was put in a series: what it is named is the episode's name.
                Kind::Episode => (
                    over_title.clone().unwrap_or_else(|| parsed_title.clone()),
                    meta_title.or(parsed.episode_title.clone()).or_else(|| {
                        let own = over_title.as_deref().filter(|t| parsed.kind == Kind::Movie && parse::series_key(t) != parse::series_key(&parsed_title));
                        own.and_then(|_| parse::numbered(&parsed_title).is_none().then(|| parsed_title.clone()))
                    }),
                ),
            };
            let year = r.get::<_, Option<u16>>(4)?.or(parsed.year).or(if kind == Kind::Movie { r.get(16)? } else { None });
            // IMDb's rating when OMDb gave one, else TMDB's score, else what a `.nfo` says.
            let (own, imdb, tmdb): (Option<f64>, Option<f64>, Option<f64>) = (r.get(25)?, r.get(26)?, r.get(27)?);
            let (rating, rating_source) = match (imdb, tmdb) {
                (Some(r), _) => (Some(r), Some("IMDb".to_string())),
                (None, Some(r)) => (Some(r), Some("TMDB".to_string())),
                (None, None) => (own, None),
            };
            Ok(VideoEntry {
                video: LibVideo {
                    id: format!("v{}", r.get::<_, i64>(0)?),
                    title,
                    year,
                    season: r.get::<_, Option<u32>>(5)?.or(parsed.season),
                    episode: r.get::<_, Option<u32>>(6)?.or(parsed.episode),
                    last_episode: if kind == Kind::Episode && over_kind.is_none() { parse::last_episode(&stem_of(&path)) } else { None },
                    episode_title,
                    file_name: file_name_of(&path),
                    missing: gone(r.get(21)?, r.get(22)?, &path),
                    path,
                    poster: r.get(9)?,
                    backdrop: r.get(10)?,
                    still: r.get(23)?,
                    frames_tried: r.get(24)?,
                    rating,
                    rating_source,
                    matched: r.get::<_, Option<String>>(28)?.is_some(),
                    duration: r.get::<_, Option<i64>>(11)?.map(|d| d as f64 / 1000.0),
                    width: r.get(12)?,
                    height: r.get(13)?,
                    overview: r.get(17)?,
                    genres: r.get::<_, Option<String>>(18)?.map(|g| g.split(", ").map(String::from).collect()).unwrap_or_default(),
                    categories: vec![],
                    added_at: r.get(20)?,
                    modified: r.get::<_, Option<i64>>(35)?.unwrap_or(0),
                    size: r.get::<_, i64>(30)?.max(0) as u64,
                    hdr: r.get(31)?,
                    channels: r.get(32)?,
                    audio: r.get(33)?,
                    subtitles: r.get(34)?,
                    shelf: match over_kind.as_deref() {
                        Some("movie") => Some("film".into()),
                        Some("clip") => Some("clip".into()),
                        _ => None,
                    },
                    said_shelf: None,
                    clip_kind: None,
                    channel: None,
                    uploaded: None,
                    url: None,
                    artist: None,
                    web: false,
                    extras: vec![],
                    extra_kind: None,
                    rel: rel.clone(),
                    marked: over_kind.is_some() || over_title.is_some(),
                    file_title: parsed.episode_title.clone(),
                    versions: vec![],
                    parts: vec![],
                    certification: None,
                    saga: None,
                    original_title: None,
                    said: None,
                    adult: false,
                    nsfw: false,
                    private: false,
                },
                kind,
                // A person's own name for the show is over its folder's.
                show_folder: if over_title.is_some() { None } else { parse::show_folder_in(&rel, place_name.as_deref()) },
                show_title: over_title.unwrap_or(parsed_title),
                fixed: over_kind.is_some(),
                series_key: over_id.as_deref().and_then(|id| id.strip_prefix("series:")).map(String::from),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let (mut lib, mut sources) = assemble_with(roots, audio, videos, &crate::music_edits::load(conn)?);
    crate::music_lookup::follow(conn, &lib.albums)?;
    merge_matched(conn, &mut lib, &mut sources);
    describe_series(conn, &mut lib.series)?;
    let parts = part_sets(conn)?;
    let same = same_film(conn, &parts)?;
    let labels = version_labels(conn)?;
    lib.movies = group_versions(std::mem::take(&mut lib.movies), &same, &labels, &parts);
    group_episodes(&mut lib.series, &apart_files(conn)?, &labels, &parts);
    crate::categories::describe(conn, &mut lib)?;
    // What is a clip, of which kind, and which files are a film's extras.
    crate::clips::apply(conn, &mut lib)?;
    // What the person wrote or picked themselves is over all of it.
    crate::edits::apply(conn, &mut lib)?;
    // What is not for every eye, and what is hidden for now: after the edits, an age rating may be the person's own.
    crate::privacy::describe(conn, &mut lib)?;
    // An album with no year in its tags takes the year the album it was matched with first came out, else the one
    // found online with its cover. A year the files name is never replaced.
    if lib.albums.iter().any(|a| a.year.is_none()) {
        let first: HashMap<String, u32> = crate::music_lookup::first_years(conn)?.into_iter().collect();
        for a in lib.albums.iter_mut().filter(|a| a.year.is_none()) {
            a.year = first.get(&a.key).copied();
        }
    }
    if lib.albums.iter().any(|a| a.year.is_none()) {
        let years: HashMap<String, u32> = conn
            .prepare("SELECT key, year FROM album_art WHERE year IS NOT NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for a in lib.albums.iter_mut().filter(|a| a.year.is_none()) {
            a.year = years.get(&crate::musicbrainz::album_key(&a.artist, &a.title)).copied();
        }
    }
    fill_places(conn, &mut lib);
    fill_totals(conn, &mut lib);
    lib.scan_ms = started.elapsed().as_millis() as u64;
    Ok((lib, sources))
}

/// A song whose file names no number (or no disc, on an album of several) takes its place on the track list of
/// the edition its album was matched with (Round T), and the album's songs are put in order again. What a file
/// names is never replaced.
fn fill_places(conn: &Connection, lib: &mut Library) {
    let at: HashMap<&str, usize> = lib.tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
    let albums: Vec<(String, Vec<(String, crate::music_score::MySong)>)> = lib
        .albums
        .iter()
        .filter(|a| a.track_ids.iter().any(|id| at.get(id.as_str()).is_some_and(|i| lib.tracks[*i].number.is_none() || lib.tracks[*i].disc.is_none())))
        .map(|a| {
            let songs = a.track_ids.iter().filter_map(|id| at.get(id.as_str())).map(|i| &lib.tracks[*i]);
            (a.key.clone(), songs.map(|t| (t.id.clone(), crate::music_score::MySong { disc: t.disc, number: t.number, title: t.title.clone(), secs: t.duration })).collect())
        })
        .collect();
    if albums.is_empty() {
        return;
    }
    let places = crate::music_lookup::places(conn, &albums);
    if places.is_empty() {
        return;
    }
    let at: HashMap<String, usize> = at.into_iter().map(|(id, i)| (id.to_string(), i)).collect();
    for (id, place) in &places {
        let t = &mut lib.tracks[at[id]];
        t.number = t.number.or(place.number);
        t.disc = t.disc.or(place.disc);
    }
    for a in lib.albums.iter_mut().filter(|a| a.track_ids.iter().any(|id| places.contains_key(id))) {
        a.track_ids.sort_by_cached_key(|id| at.get(id).map(|i| crate::albums::place(&lib.tracks[*i])));
    }
}

/// Albums that were matched with the same album of MusicBrainz's are one album (ux.md §6, revision 2026-12-11):
/// the one with the most songs takes the others' songs, one of each. Only matches that are sure; the songs
/// without an album are never part of it.
fn merge_matched(conn: &Connection, lib: &mut Library, sources: &mut HashMap<String, Vec<PathBuf>>) {
    let groups = crate::music_lookup::sure_groups(conn);
    let mut same: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, a) in lib.albums.iter().enumerate().filter(|(_, a)| !a.title.trim().is_empty()) {
        if let Some(group) = groups.get(&a.key) {
            same.entry(group.as_str()).or_default().push(i);
        }
    }
    let mut gone: HashSet<usize> = HashSet::new();
    for mut list in same.into_values().filter(|l| l.len() > 1) {
        list.sort_by_key(|i| (std::cmp::Reverse(lib.albums[*i].track_ids.len()), *i));
        let (into, rest) = (list[0], &list[1..]);
        let shown: HashSet<String> = list.iter().flat_map(|i| lib.albums[*i].track_ids.iter().cloned()).collect();
        let mut songs: Vec<&mut LibTrack> = lib.tracks.iter_mut().filter(|t| shown.contains(&t.id) || t.copy_of.as_ref().is_some_and(|c| shown.contains(c))).collect();
        let track_ids = crate::albums::one_of_each(&mut songs, false);
        let (mut also, mut raw, mut files, mut year, mut cover, mut names) = (vec![], vec![], vec![], None, None, BTreeMap::new());
        for i in rest {
            let other = &lib.albums[*i];
            also.push(other.key.clone());
            also.extend(other.also.iter().cloned());
            raw.extend(other.raw.iter().cloned());
            files.extend(sources.remove(&other.id).unwrap_or_default());
            year = year.or(other.year);
            cover = cover.or_else(|| other.own.get(crate::music_edits::COVER).cloned());
            for (disc, name) in &other.disc_names {
                names.entry(*disc).or_insert_with(|| name.clone());
            }
        }
        let album = &mut lib.albums[into];
        album.track_ids = track_ids;
        album.also.extend(also);
        album.raw.extend(raw);
        album.year = album.year.or(year);
        if let Some(cover) = cover {
            album.own.entry(crate::music_edits::COVER.into()).or_insert(cover);
        }
        for (disc, name) in names {
            album.disc_names.entry(disc).or_insert(name);
        }
        sources.entry(album.id.clone()).or_default().extend(files);
        gone.extend(rest.iter().copied());
    }
    if !gone.is_empty() {
        let mut at = 0;
        lib.albums.retain(|_| {
            at += 1;
            !gone.contains(&(at - 1))
        });
    }
}

/// How many songs each album has (`LibAlbum::total`): those of the edition it was matched with, when that match
/// is sure; else the highest number its files name, on an album of one disc, when that is more than are here. A
/// number past what a disc holds (99) is not a place on it ("101" for disc 1, song 1): the size stays unknown.
fn fill_totals(conn: &Connection, lib: &mut Library) {
    let sizes = crate::music_lookup::edition_sizes(conn);
    let at: HashMap<&str, &LibTrack> = lib.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    for a in lib.albums.iter_mut().filter(|a| !a.title.trim().is_empty()) {
        let songs: Vec<&LibTrack> = a.track_ids.iter().filter_map(|id| at.get(id.as_str()).copied()).collect();
        let named = Some(songs.iter().filter_map(|t| t.number).max().unwrap_or(0)).filter(|n| *n <= 99 && *n as usize > songs.len() && songs.iter().all(|t| t.disc.unwrap_or(1) == 1));
        a.total = std::iter::once(&a.key).chain(&a.also).filter_map(|k| sizes.get(k).copied()).max().filter(|n| *n > 0).or(named);
    }
}

/// The film each file is a copy of, for the files that are sure to be: matched by the person, or by a file name that is
/// the title's own. Not those the person said stand alone (`overrides.external_id` = "alone").
fn same_film(conn: &Connection, parts: &Parts) -> rusqlite::Result<Same> {
    type Row = (i64, String, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<i64>, Option<i64>);
    let rows: Vec<Row> = conn
        .prepare(
            "SELECT m.file_id, m.external_id, f.path, p.path, m.title, m.original_title, l.state, o.external_id, m.runtime_min, v.duration_ms
             FROM metadata m JOIN files f ON f.id = m.file_id LEFT JOIN places p ON p.id = f.place_id
             LEFT JOIN videos v ON v.file_id = m.file_id
             LEFT JOIN lookups l ON l.kind = 'movie' AND l.key = CAST(m.file_id AS TEXT) LEFT JOIN overrides o ON o.file_id = m.file_id
             WHERE m.source = 'tmdb' AND m.external_id IS NOT NULL AND f.removed_at IS NULL
               AND m.external_id IN (SELECT external_id FROM metadata WHERE source = 'tmdb' GROUP BY external_id HAVING count(*) > 1)",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut out, mut doubt) = (HashMap::new(), HashSet::new());
    for (id, film, path, place, title, original, state, own, runtime, length) in rows {
        let name = parse::name_key(&parse::parse(&crate::import::rel_of(place.as_deref().map(Path::new), Path::new(&path))).title);
        let named = !name.is_empty() && [title, original].into_iter().flatten().any(|t| parse::name_key(&t) == name);
        let chosen = state.as_deref() == Some("chosen");
        if own.as_deref() != Some("alone") && (named || chosen) {
            let key = format!("v{id}");
            // With the film by its name alone, and far too short to be it: an episode of a series of that name, most
            // often. A part of a film in several files is short for another reason.
            let short = matches!((runtime, length), (Some(min), Some(ms)) if min > 0 && (ms as f64) < min as f64 * 60_000.0 * SHORT);
            if short && !chosen && !parts.contains_key(&key) {
                doubt.insert(key.clone());
            }
            out.insert(key, film);
        }
    }
    // Where the person put a file is where it is.
    let put: Vec<(i64, String)> = conn.prepare("SELECT file_id, title FROM file_titles WHERE title IS NOT NULL")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (id, title) in put {
        doubt.remove(&format!("v{id}"));
        out.insert(format!("v{id}"), title);
    }
    // The parts of one copy are one film, also where nothing was found for them, or only for some of them. Parts that
    // are of different films already (the person moved one away) stay where they are.
    let mut sets: std::collections::BTreeMap<&str, Vec<&String>> = Default::default();
    for (id, (set, _)) in parts {
        sets.entry(set.as_str()).or_default().push(id);
    }
    for (set, mut ids) in sets {
        ids.sort();
        let mut films: Vec<&String> = ids.iter().filter_map(|id| out.get(*id)).collect();
        films.sort();
        films.dedup();
        let film = match films[..] {
            [] => format!("parts:{set}"),
            [one] => one.clone(),
            _ => continue,
        };
        for id in ids {
            out.entry(id.clone()).or_insert_with(|| film.clone());
        }
    }
    Ok(Same { film: out, doubt })
}

/// Which files are one film (`same_film`), and which of them are only taken for it.
struct Same {
    /// The film each file is a copy of, by the file's id ("v12").
    film: HashMap<String, String>,
    /// Files that are with a film by their name alone and are much shorter than it: they stay with it, marked, until
    /// the person says what they are (episodes of a series of that name, most often).
    doubt: HashSet<String>,
}

/// A copy of a film runs about as long as the film: under this share of the length TMDB gives, a file that is with
/// it by its name alone is in doubt. Cuts differ by a quarter at most; an episode is rarely half a film.
const SHORT: f64 = 0.7;

/// The copy of a film each file is a part of, and its place in it, by the file's id ("v12").
pub type Parts = HashMap<String, (String, u32)>;

/// The films that are in several files: as the person said (`versions::parts`), or as the files' names say ("CD1",
/// "Disc 2": `parse::part_of`). A copy is two files or more, each with a number of its own: a file alone, or two that
/// say the same number, are not parts.
pub fn part_sets(conn: &Connection) -> rusqlite::Result<Parts> {
    let said: HashMap<i64, (u32, Option<String>)> = conn
        .prepare("SELECT file_id, part, part_set FROM file_titles WHERE part IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let files: Vec<(i64, String, Option<String>)> = conn
        .prepare("SELECT f.id, f.path, p.path FROM files f LEFT JOIN places p ON p.id = f.place_id WHERE f.kind = 'video' AND f.removed_at IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Parts::new();
    for (id, path, place) in files {
        let part = match said.get(&id) {
            // The person said it is not a part, whatever its name says.
            Some((0, _)) => None,
            Some((n, Some(set))) => Some((format!("said:{set}"), *n)),
            _ => parse::part_of(&crate::import::rel_of(place.as_deref().map(Path::new), Path::new(&path))).map(|(key, n)| (format!("name:{}|{key}", place.as_deref().unwrap_or("")), n)),
        };
        if let Some(part) = part {
            out.insert(format!("v{id}"), part);
        }
    }
    let mut numbers: HashMap<String, Vec<u32>> = HashMap::new();
    for (set, n) in out.values() {
        numbers.entry(set.clone()).or_default().push(*n);
    }
    out.retain(|_, (set, _)| {
        let of = &numbers[set.as_str()];
        of.len() > 1 && of.iter().all(|n| of.iter().filter(|m| *m == n).count() == 1)
    });
    Ok(out)
}

/// The files of the film a file is one of, itself among them: what the person wrote for it is on each (`edits.rs`).
pub fn files_of_film(conn: &Connection, id: i64) -> rusqlite::Result<Vec<i64>> {
    let same = same_film(conn, &part_sets(conn)?)?;
    let Some(film) = same.film.get(&format!("v{id}")) else { return Ok(vec![id]) };
    let mut ids: Vec<i64> = same.film.iter().filter(|(_, f)| *f == film).filter_map(|(v, _)| v.strip_prefix('v')?.parse().ok()).collect();
    ids.sort_unstable();
    Ok(ids)
}

/// What the person calls a title's versions (`versions.rs`).
fn version_labels(conn: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    conn.prepare("SELECT file_id, label FROM file_titles WHERE label IS NOT NULL")?.query_map([], |r| Ok((format!("v{}", r.get::<_, i64>(0)?), r.get(1)?)))?.collect()
}

/// What a file's name says its cut is.
fn edition_of(file_name: &str) -> Option<String> {
    let t = file_name.to_lowercase().replace(['.', '_', '-', '\'', '’'], " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    [
        ("director s cut", "Director's cut"),
        ("directors cut", "Director's cut"),
        ("final cut", "Final cut"),
        ("extended", "Extended"),
        ("unrated", "Unrated"),
        ("uncut", "Uncut"),
        ("theatrical", "Theatrical"),
        ("remastered", "Remastered"),
        ("imax", "IMAX"),
        ("35mm", "35 mm"),
        ("open matte", "Open matte"),
    ]
    .into_iter()
    .find(|(word, _)| format!(" {t} ").contains(&format!(" {word} ")))
    .map(|(_, name)| name.to_string())
}

/// What one file of a film lacks (a poster, words) comes from another of its files.
fn lend(main: &mut LibVideo, other: LibVideo) {
    main.poster = main.poster.take().or(other.poster);
    main.backdrop = main.backdrop.take().or(other.backdrop);
    main.overview = main.overview.take().or(other.overview);
    main.year = main.year.or(other.year);
    main.added_at = main.added_at.max(other.added_at);
}

/// A film's files as its copies: the parts of one copy become one, which is its first part with the length and the
/// size of them all. Parts whose others are not of this film stay files of their own.
fn copies(files: Vec<LibVideo>, parts: &Parts) -> Vec<LibVideo> {
    let mut sets: HashMap<&str, Vec<(u32, LibVideo)>> = HashMap::new();
    let mut out = vec![];
    for f in files {
        match parts.get(&f.id) {
            Some((set, n)) => sets.entry(set.as_str()).or_default().push((*n, f)),
            None => out.push(f),
        }
    }
    for (_, mut of) in sets {
        of.sort_by(|a, b| (a.0, &a.1.path).cmp(&(b.0, &b.1.path)));
        if of.len() < 2 {
            out.extend(of.into_iter().map(|(_, f)| f));
            continue;
        }
        let list: Vec<LibPart> =
            of.iter().map(|(_, f)| LibPart { id: f.id.clone(), path: f.path.clone(), file_name: f.file_name.clone(), duration: f.duration, size: f.size, missing: f.missing }).collect();
        let mut rest = of.into_iter().map(|(_, f)| f);
        let Some(mut main) = rest.next() else { continue };
        for other in rest {
            lend(&mut main, other);
        }
        // A length that is not known of one part is not known of the film.
        main.duration = list.iter().map(|p| p.duration).sum();
        main.size = list.iter().map(|p| p.size).sum();
        main.missing = list.iter().any(|p| p.missing);
        main.parts = list;
        out.push(main);
    }
    out
}

/// Several files of one film become one title: the parts of a copy together (`copies`), and several copies as its
/// versions, the best picture first (one that can't be found last).
fn group_versions(movies: Vec<LibVideo>, same: &Same, labels: &HashMap<String, String>, parts: &Parts) -> Vec<LibVideo> {
    let mut groups: HashMap<String, Vec<LibVideo>> = HashMap::new();
    let mut order: Vec<(Option<String>, Option<LibVideo>)> = vec![];
    for m in movies {
        match same.film.get(&m.id).filter(|_| m.shelf.as_deref() != Some("clip")) {
            Some(film) => {
                if !groups.contains_key(film) {
                    order.push((Some(film.clone()), None));
                }
                groups.entry(film.clone()).or_default().push(m);
            }
            None => order.push((None, Some(m))),
        }
    }
    order.into_iter().filter_map(|(film, alone)| alone.or_else(|| groups.remove(&film?).and_then(|files| one_title(files, &same.doubt, labels, parts, lend)))).collect()
}

/// The files of one title as that title: the parts of a copy together (`copies`), and several copies as its versions,
/// the best picture first (one that can't be found last, one in doubt after the sure ones). The first is the title
/// itself; what it lacks, the others lend it.
fn one_title(files: Vec<LibVideo>, doubt: &HashSet<String>, labels: &HashMap<String, String>, parts: &Parts, lend: fn(&mut LibVideo, LibVideo)) -> Option<LibVideo> {
    let mut files = copies(files, parts);
    // One that is only taken for the film is never the one it is shown by.
    let unsure = |f: &LibVideo| doubt.contains(&f.id);
    files.sort_by(|a, b| (unsure(a), a.missing, b.height.unwrap_or(0), b.width.unwrap_or(0), b.size, &a.path).cmp(&(unsure(b), b.missing, a.height.unwrap_or(0), a.width.unwrap_or(0), a.size, &b.path)));
    if files.len() < 2 {
        return files.into_iter().next();
    }
    let versions = files
        .iter()
        .map(|v| LibVersion {
            id: v.id.clone(),
            path: v.path.clone(),
            file_name: v.file_name.clone(),
            duration: v.duration,
            width: v.width,
            height: v.height,
            size: v.size,
            hdr: v.hdr.clone(),
            channels: v.channels.clone(),
            audio: v.audio.clone(),
            subtitles: v.subtitles.clone(),
            missing: v.missing,
            label: labels.get(&v.id).cloned(),
            edition: edition_of(&v.file_name),
            doubt: doubt.contains(&v.id),
            parts: v.parts.clone(),
        })
        .collect();
    let mut rest = files.into_iter();
    let mut main = rest.next()?;
    for other in rest {
        lend(&mut main, other);
    }
    main.versions = versions;
    Some(main)
}

/// What one file of an episode lacks (its name, its picture, its score) comes from another of its files.
fn lend_episode(main: &mut LibVideo, other: LibVideo) {
    main.episode_title = main.episode_title.take().or(other.episode_title.clone());
    main.still = main.still.take().or(other.still.clone());
    if main.rating.is_none() {
        (main.rating, main.rating_source) = (other.rating, other.rating_source.clone());
    }
    main.matched |= other.matched;
    lend(main, other);
}

/// The files the person keeps apart from the other copies of their episode (`versions::apart`), by the file's id.
fn apart_files(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT file_id FROM file_titles WHERE title LIKE 'apart:%'")?.query_map([], |r| Ok(format!("v{}", r.get::<_, i64>(0)?)))?.collect()
}

/// Several files of one episode become one episode: the files of a series that say the same season and number are
/// its copies, the best picture first, as a film's are (`one_title`). A file that holds two episodes ("E01E02") is
/// only a copy of one that says the same two; a file with no number is never a copy of anything; one the person
/// keeps apart (`apart`) stays an episode of its own.
fn group_episodes(series: &mut [LibSeries], apart: &HashSet<String>, labels: &HashMap<String, String>, parts: &Parts) {
    let none = HashSet::new();
    for s in series {
        let mut at: HashMap<(Option<u32>, u32, Option<u32>), usize> = HashMap::new();
        let mut groups: Vec<Vec<LibVideo>> = vec![];
        for e in std::mem::take(&mut s.episodes) {
            let place = e.episode.filter(|_| !apart.contains(&e.id)).map(|n| *at.entry((e.season, n, e.last_episode)).or_insert(groups.len()));
            match place {
                Some(i) if i < groups.len() => groups[i].push(e),
                _ => groups.push(vec![e]),
            }
        }
        s.episodes = groups.into_iter().filter_map(|files| one_title(files, &none, labels, parts, lend_episode)).collect();
    }
}

/// What is known of each series as a whole (`shows`): its facts from `tvshow.nfo`, and a backdrop when its folder
/// has no art for one (a frame of an episode, `frames.rs`).
fn describe_series(conn: &Connection, series: &mut [LibSeries]) -> rusqlite::Result<()> {
    type Row = (String, String, Option<u16>, Option<String>, Option<String>, Option<f64>, Option<String>, Option<String>, Option<String>);
    let rows: Vec<Row> = conn
        .prepare("SELECT key, source, year, overview, genres, rating, poster, backdrop, title FROM shows")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // The folder's own words and art first, then what was looked up, then a frame. OMDb's row only holds a rating.
    let rank = |source: &str| match source {
        "nfo" => 0,
        "frame" => 2,
        _ => 1,
    };
    for s in series.iter_mut() {
        let mut mine: Vec<&Row> = rows.iter().filter(|r| r.0 == s.key).collect();
        mine.sort_by_key(|r| rank(&r.1));
        let rated = |source: &str| mine.iter().find(|r| r.1 == source).and_then(|r| r.5);
        (s.rating, s.rating_source) = match (rated("omdb"), rated("tmdb")) {
            (Some(r), _) => (Some(r), Some("IMDb".to_string())),
            (None, Some(r)) => (Some(r), Some("TMDB".to_string())),
            (None, None) => (rated("nfo"), None),
        };
        s.matched = mine.iter().any(|r| r.1 == "tmdb");
        let mut named = false;
        for (_, source, year, overview, genres, _, poster, backdrop, title) in mine.into_iter().filter(|r| r.1 != "omdb") {
            // Its name as `tvshow.nfo` or TMDB writes it, over the folder's
            if let Some(t) = title.as_ref().filter(|t| !named && !t.is_empty()) {
                s.title = t.clone();
                named = true;
            }
            s.year = s.year.or(*year);
            s.overview = s.overview.take().or_else(|| overview.clone());
            if s.genres.is_empty() {
                s.genres = genres.as_deref().map(|g| g.split(", ").map(String::from).collect()).unwrap_or_default();
            }
            s.poster = s.poster.take().or_else(|| poster.clone());
            s.backdrop = s.backdrop.take().or_else(|| backdrop.clone());
            s.frame_tried |= source == "frame";
        }
        if named {
            for e in &mut s.episodes {
                e.title = s.title.clone();
            }
        }
    }
    Ok(())
}

/// The library, read from the database on the first call after a start or a change (a few milliseconds for a
/// test folder). The first call of a session also checks the places for changes, in the background: quietly,
/// unless a place has never been read (then its row shows in the queue).
#[tauri::command]
pub async fn library_get(app: AppHandle) -> Result<Library, String> {
    ensure_ready(&app)?;
    let state = app.state::<LibraryState>();
    let imports = app.state::<crate::import::ImportState>();
    if !imports.rescanned.swap(true, Ordering::SeqCst) {
        let never_read = app.state::<Db>().conn()?.query_row("SELECT count(*) FROM places WHERE last_scan_at IS NULL", [], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
        let _ = crate::import::rescan(&app, None, !never_read);
    }
    if let Some(l) = state.library.lock().unwrap().clone() {
        crate::perf::library_asked(&app, true);
        return Ok(crate::privacy::strip(&app, l));
    }
    crate::perf::library_asked(&app, false);
    let began = std::time::Instant::now();
    let generation = state.generation.load(Ordering::SeqCst);
    let app2 = app.clone();
    let (lib, sources) = tauri::async_runtime::spawn_blocking(move || {
        let db = app2.state::<Db>();
        let conn = db.conn()?;
        from_db(&conn).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    // The library changed while this was read: the page asks again for the new one, so this one is not kept.
    if state.generation.load(Ordering::SeqCst) == generation {
        // Covers kept for albums that are gone leave the cache, behind everything else.
        let (app3, albums) = (app.clone(), sources.clone());
        tauri::async_runtime::spawn_blocking(move || crate::covers::after_library(&app3, &albums));
        *state.picked_covers.lock().unwrap() = lib.albums.iter().filter_map(|a| Some((a.id.clone(), a.own.get(crate::music_edits::COVER)?.clone()))).collect();
        *state.cover_sources.lock().unwrap() = sources;
        *state.library.lock().unwrap() = Some(lib.clone());
        crate::privacy::keep(&app, &lib);
        // What it still lacks a picture for is made behind everything else, from the videos themselves; titles not
        // asked about yet are looked up, when the person switched that on.
        crate::frames::after_library(&app, &lib);
        crate::online_work::after_library(&app, &lib);
        crate::music_work::after_library(&app, &lib);
        crate::tech::after_library(&app);
        crate::music_tags::after_library(&app);
    }
    // The page gets it without what is hidden; the work above was given all of it. The speed report counts what
    // the page was given, so its numbers tell nothing either.
    let lib = crate::privacy::strip(&app, lib);
    crate::perf::library_read(&app, began, lib.tracks.len(), lib.movies.len(), lib.series.len());
    Ok(lib)
}

/// A library video's file, by its path.
pub fn video_id(conn: &Connection, path: &str) -> Result<i64, String> {
    conn.query_row("SELECT f.id FROM files f JOIN videos v ON v.file_id = f.id WHERE f.path = ?1", [path], |r| r.get(0)).map_err(|_| "this file is not in the library".to_string())
}

/// An album's cover as it is in its files: the first embedded picture of its first songs, or a cover image in their folder.
pub(crate) fn cover_bytes(files: &[PathBuf]) -> Option<Vec<u8>> {
    cover_from(files).map(|c| c.1)
}

/// The pictures inside a song, its front cover first.
pub(crate) fn pictures_inside(file: &Path) -> Vec<Vec<u8>> {
    let Some(tf) = Probe::open(file).ok().and_then(|p| p.options(ParseOptions::new().read_properties(false)).read().ok()) else { return vec![] };
    let mut pics: Vec<_> = tf.tags().iter().flat_map(|t| t.pictures()).collect();
    pics.sort_by_key(|p| p.pic_type() != PictureType::CoverFront);
    pics.into_iter().map(|p| p.data().to_vec()).collect()
}

/// The same, with the image file it is from; none for a picture inside a song.
pub(crate) fn cover_from(files: &[PathBuf]) -> Option<(Option<PathBuf>, Vec<u8>)> {
    if let Some(inside) = files.iter().take(COVER_FILES).find_map(|f| pictures_inside(f).into_iter().next()) {
        return Some((None, inside));
    }
    let dir = files.first()?.parent()?;
    let names: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    let found = names.iter().find(|e| FOLDER_COVERS.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()))?;
    std::fs::read(found.path()).ok().map(|bytes| (Some(found.path()), bytes))
}

/// An album's cover as a 256 px JPEG: its first embedded picture, or a cover image in its folder. For what is not
/// in the library (a song opened from Windows, the web version's test library); the library's covers are kept
/// (`covers.rs`).
pub fn cover_thumbnail(files: &[PathBuf]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(&cover_bytes(files)?).ok()?;
    let thumb = image::DynamicImage::ImageRgb8(img.thumbnail(256, 256).to_rgb8());
    let mut out = vec![];
    thumb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)).ok()?;
    Some(out)
}

/// An album's cover, or nothing: the hash of a picture in the image cache, which the window asks for at the
/// pictures' address like a poster (`art.rs`). It is the one the person chose (`album_covers.rs`), else the album's own (from its files or folder; made once and
/// kept, `covers.rs`), or else the one found online before (`musicbrainz.rs`; an album with neither may be looked up
/// there, when the person switched that on). Asked once per album and session.
#[tauri::command]
pub async fn library_cover(app: AppHandle, state: tauri::State<'_, LibraryState>, album_id: String) -> Result<Option<String>, String> {
    if let Some(c) = state.covers.lock().unwrap().get(&album_id) {
        return Ok(c.clone());
    }
    let files = cover_files(&app, &album_id);
    let picked = state.picked_covers.lock().unwrap().get(&album_id).cloned();
    let (app2, id) = (app.clone(), album_id.clone());
    let hash = tauri::async_runtime::spawn_blocking(move || picked.filter(|hash| crate::art::images_dir(&app2).join(format!("{hash}.jpg")).is_file()).or_else(|| crate::covers::own(&app2, &files)).or_else(|| crate::musicbrainz::cover_for(&app2, &id))).await.map_err(|e| e.to_string())?;
    // "None" is kept only while the library is in memory: an album asked about in the moment between a change and
    // the next reading of the library is not known by its names yet, and must be asked again, not left without a cover.
    if hash.is_some() || state.library.lock().unwrap().is_some() {
        state.covers.lock().unwrap().insert(album_id, hash.clone());
    }
    Ok(hash)
}

/// A cover as a small JPEG data URL, made off the window's thread: for a song that is not in the library.
pub async fn cover_url(files: Vec<PathBuf>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        cover_thumbnail(&files).map(|jpg| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpg)))
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_of_one_show_make_one_series_whatever_their_names() {
        let root = std::env::temp_dir().join(format!("pmp-series-{}", std::process::id()));
        let files = [
            "Mr.Robot.S01E02.720p.mkv",
            "Mr. Robot - S01E01 - Pilot.mkv",
            "Mr Robot (2015) S02E01.mkv",
            "Shows/Dark/Season 1/01 - Secrets.mkv",
            "Shows/Dark/Season 1/Dark.S01E02.GERMAN.1080p.mkv",
            "Shows/Dark/Temporada 2/Capitulo 1.mkv",
            "Films/Heat (1995).mkv",
        ];
        for f in files {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        let (lib, _) = scan(&root);
        std::fs::remove_dir_all(&root).ok();

        let shows: Vec<_> = lib.series.iter().map(|s| (s.title.as_str(), s.episodes.len())).collect();
        assert_eq!(shows, vec![("Dark", 3), ("Mr Robot", 3)]);
        let robot = &lib.series[1];
        let order: Vec<_> = robot.episodes.iter().map(|e| (e.season, e.episode, e.episode_title.as_deref())).collect();
        assert_eq!(order, vec![(Some(1), Some(1), Some("Pilot")), (Some(1), Some(2), None), (Some(2), Some(1), None)]);
        assert!(robot.episodes.iter().all(|e| e.title == "Mr Robot"));
        assert_eq!(lib.series[0].episodes[0].episode_title.as_deref(), Some("Secrets"));
        assert_eq!(lib.movies.len(), 1);
    }

    #[test]
    fn the_database_gives_the_pages_the_same_shapes_with_the_nfo_over_the_name() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\Media', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\Media\\Films\\heat.1995.mkv', 1, 1, 'video', 1, 1),
               (2, 1, 'D:\\Media\\Dark\\Season 1\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\Media\\Album\\01.mp3', 1, 1, 'audio', 1, 1),
               (4, 1, 'D:\\Media\\Gone.mkv', 1, 1, 'video', 1, 1);
             UPDATE files SET missing = 1 WHERE id = 4;
             INSERT INTO videos(file_id, kind, title, year, season, episode, show_folder, duration_ms, height, poster) VALUES
               (1, 'movie', 'heat', 1995, NULL, NULL, NULL, 6000000, 1080, 'aa'),
               (2, 'episode', 'Dark', NULL, 1, 1, 'Dark', 3000000, 1080, NULL),
               (4, 'movie', 'Gone', NULL, NULL, NULL, NULL, NULL, NULL, NULL);
             INSERT INTO metadata(file_id, source, title, overview, genres, fetched_at) VALUES
               (1, 'nfo', 'Heat', 'A thief.', 'Crime, Drama', 1),
               (2, 'nfo', 'Secrets', NULL, NULL, 1);
             INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms) VALUES (3, 'Song', 'A', 'A', 'Album', 1, 200000);",
        )
        .unwrap();
        let (lib, sources) = from_db(&conn).unwrap();
        assert_eq!(lib.roots, vec![r"D:\Media"]);
        assert_eq!(lib.movies.len(), 2, "a missing file is kept, and says so");
        let gone = lib.movies.iter().find(|m| m.id == "v4").unwrap();
        assert!(gone.missing);
        let heat = lib.movies.iter().find(|m| m.id == "v1").unwrap();
        assert!(!heat.missing && !lib.tracks[0].missing);
        assert_eq!((heat.title.as_str(), heat.overview.as_deref(), heat.genres.len(), heat.duration), ("Heat", Some("A thief."), 2, Some(6000.0)));
        assert_eq!(heat.id, "v1");
        assert_eq!(lib.series[0].title, "Dark");
        assert_eq!(lib.series[0].episodes[0].episode_title.as_deref(), Some("Secrets"));
        assert_eq!((lib.albums.len(), lib.tracks[0].id.as_str(), lib.tracks[0].duration), (1, "t3", 200.0));
        assert_eq!(sources[&lib.albums[0].id].len(), 1);
    }

    #[test]
    fn shows_folders_without_the_long_path_prefix() {
        assert_eq!(shown(Path::new(r"\\?\D:\Media\Films")), r"D:\Media\Films");
    }

    /// A library folder with these files, read without the database.
    fn scanned(name: &str, files: &[&str]) -> Library {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pmp-{}-{n}", std::process::id())).join(name);
        for f in files {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
        }
        let (lib, _) = scan(&root);
        std::fs::remove_dir_all(root.parent().unwrap()).ok();
        lib
    }
    fn shows(lib: &Library) -> Vec<(String, usize)> {
        lib.series.iter().map(|s| (s.title.clone(), s.episodes.len())).collect()
    }

    #[test]
    fn a_show_s_folder_holds_one_series_however_its_files_are_named() {
        let lib = scanned(
            "Series",
            &[
                "The Big Bang Theory/The.Big.Bang.Theory.S01E01.720p.mkv",
                "The Big Bang Theory/The Big Bang Theory - S01E02 - The Big Bran Hypothesis.mkv",
                "The Big Bang Theory/TBBT.S01E03.mkv",
                "The Big Bang Theory/Big Bang Theory 1x04.avi",
            ],
        );
        assert_eq!(shows(&lib), vec![("The Big Bang Theory".to_string(), 4)]);
        assert!(lib.movies.is_empty());
    }

    #[test]
    fn seasons_in_folders_of_their_own_make_one_series() {
        let lib = scanned(
            "Series",
            &[
                "Dark S01/Dark.S01E01.mkv",
                "Dark S01/Dark.S01E02.mkv",
                "Dark.S02.1080p.BluRay.x264/Dark.S02E01.GERMAN.mkv",
                "Dark Season 3/01 - Deja-vu.mkv",
                "Mr. Robot/Temporada 1/Capitulo 1.mkv",
                "Mr. Robot/T2/Mr.Robot.S02E01.mkv",
            ],
        );
        assert_eq!(shows(&lib), vec![("Dark".to_string(), 4), ("Mr. Robot".to_string(), 2)]);
        assert_eq!(lib.series[0].episodes.iter().map(|e| e.season).collect::<Vec<_>>(), vec![Some(1), Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn a_show_added_as_a_library_folder_is_one_series_named_after_it() {
        let lib = scanned("Dark (2017)", &["Season 1/01.mkv", "Season 1/02.mkv", "Season 2/01.mkv", "Specials/Making of.mkv"]);
        assert_eq!(shows(&lib), vec![("Dark".to_string(), 4)]);
        assert!(lib.movies.is_empty());
    }

    #[test]
    fn episodes_without_season_marks_join_their_show_and_leave_the_films() {
        let lib = scanned(
            "Video",
            &[
                // beside marked episodes: the unmarked one is theirs
                "Anime/Frieren/[Group] Frieren - 01 [1080p].mkv",
                "Anime/Frieren/[Group] Frieren - 02 [1080p].mkv",
                "Anime/Frieren/Frieren 03.mkv",
                "Anime/Frieren/Frieren - Creditless Opening.mkv",
                // a folder of numbered files only
                "Anime/Cowboy Bebop/Cowboy Bebop 01.mkv",
                "Anime/Cowboy Bebop/Cowboy Bebop 02.mkv",
                "Anime/Cowboy Bebop/Cowboy Bebop 03.mkv",
                // films stay films: sequels, and a film that only shares a word with a show beside it
                "Films/Rocky 2.mkv",
                "Films/Rocky 3.mkv",
                "Films/Rocky 4.mkv",
                "Mixed/Friends.S01E01.mkv",
                "Mixed/Friends.S01E02.mkv",
                "Mixed/Friends with Benefits (2011).mkv",
            ],
        );
        assert_eq!(shows(&lib), vec![("Cowboy Bebop".to_string(), 3), ("Friends".to_string(), 2), ("Frieren".to_string(), 4)]);
        let frieren = &lib.series[2];
        assert_eq!(frieren.episodes.iter().filter_map(|e| e.episode).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(frieren.episodes.iter().any(|e| e.episode_title.as_deref() == Some("Frieren - Creditless Opening")));
        let films: Vec<_> = lib.movies.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(films, vec!["Friends with Benefits", "Rocky 2", "Rocky 3", "Rocky 4"]);
    }

    #[test]
    fn what_is_already_imported_is_read_again_with_the_person_s_corrections_first() {
        let conn = crate::db::memory();
        // As an earlier version imported them: the unmarked episode as a film, the seasons as two shows
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\Media', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\Media\\Frieren\\Frieren - 01.mkv', 1, 1, 'video', 1, 1),
               (2, 1, 'D:\\Media\\Frieren\\Frieren - 02.mkv', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\Media\\Frieren\\Frieren 03.mkv', 1, 1, 'video', 1, 1),
               (4, 1, 'D:\\Media\\Dark S01\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1),
               (5, 1, 'D:\\Media\\Dark Season 2\\01.mkv', 1, 1, 'video', 1, 1),
               (6, 1, 'D:\\Media\\Shorts\\Pilot.S01E01.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, year, season, episode, show_folder) VALUES
               (1, 'episode', 'Frieren', NULL, NULL, 1, NULL),
               (2, 'episode', 'Frieren', NULL, NULL, 2, NULL),
               (3, 'movie', 'Frieren 03', NULL, NULL, NULL, NULL),
               (4, 'episode', 'Dark', NULL, 1, 1, NULL),
               (5, 'movie', '01', NULL, NULL, NULL, NULL),
               (6, 'episode', 'Pilot', NULL, 1, 1, NULL);
             INSERT INTO overrides(file_id, kind, title) VALUES (6, 'movie', 'Pilot, the short film');",
        )
        .unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        assert_eq!(shows(&lib), vec![("Dark".to_string(), 2), ("Frieren".to_string(), 3)]);
        assert_eq!(lib.movies.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), vec!["Pilot, the short film"]);
    }

    #[test]
    fn specials_are_a_season_of_their_show() {
        let lib = scanned(
            "Anime",
            &[
                "DNA2/[motto] DNA2 - 01 (R2DVD 768x576 x264 Hi10p FLAC Chap).mkv",
                "DNA2/[motto] DNA2 - 02 (R2DVD 768x576 x264 Hi10p FLAC Chap).mkv",
                "DNA2/[motto] DNA2 OVA - 01 (R2DVD 768x576 x264 Hi10p FLAC Chap).mkv",
                "DNA2/[motto] DNA2 OVA - 02 (R2DVD 768x576 x264 Hi10p FLAC Chap).mkv",
                "DNA2/DNA2 OVA.mkv",
            ],
        );
        assert_eq!(shows(&lib), vec![("DNA2".to_string(), 5)]);
        let mut by_season: Vec<(Option<u32>, Option<u32>)> = lib.series[0].episodes.iter().map(|e| (e.season, e.episode)).collect();
        by_season.sort();
        assert_eq!(by_season, vec![(None, Some(1)), (None, Some(2)), (Some(0), None), (Some(0), Some(1)), (Some(0), Some(2))]);
    }

    #[test]
    fn a_song_whose_tags_cant_be_read_is_added_by_its_file_name() {
        let dir = std::env::temp_dir().join(format!("pmp-songs-{}", std::process::id())).join("Chants de guerre");
        std::fs::create_dir_all(&dir).unwrap();
        // A tag header of a version no reader knows, then one MPEG-1 Layer III frame header (128 kbps, 44.1 kHz) and silence
        let mut bytes = b"ID3\x09\x00\x00\x00\x00\x00\x0A".to_vec();
        bytes.extend_from_slice(&[0u8; 10]);
        bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        bytes.resize(16_000 * 10 + 24, 0);
        let named = |name: &str| {
            let p = dir.join(name);
            std::fs::write(&p, &bytes).unwrap();
            read_track(&p).map(|(t, _)| (t.title, t.number, t.album, t.unplayable, t.duration.round() as u32))
        };
        let album = "Chants de guerre".to_string();
        assert_eq!(named("06 - Marche Funebre.mp3"), Some(("Marche Funebre".to_string(), Some(6), album.clone(), false, 10)));
        assert_eq!(named("07 Untitled.mp3"), Some(("Untitled".to_string(), Some(7), album.clone(), false, 10)));
        assert_eq!(named("99 Luftballons.mp3").map(|t| (t.0, t.1)), Some(("99 Luftballons".to_string(), None)));
        // An empty file is no song
        let empty = dir.join("00 - nothing.mp3");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(read_track(&empty).map(|(t, _)| t.title), None);
        std::fs::remove_dir_all(dir.parent().unwrap()).ok();
    }

    #[test]
    fn the_same_album_twice_is_one_album_and_each_song_shows_once_in_its_best_copy() {
        let track = |title: &str, album: &str, number: Option<u32>, secs: f64, path: &str, kbps: u32| {
            let song = LibTrack { title: title.into(), artist: "Joni Mitchell".into(), album: album.into(), number, duration: secs, path: path.into(), kbps, lossless: crate::albums::lossless(path, 0, kbps), ..Default::default() };
            (song, "Joni Mitchell".to_string())
        };
        let (lib, sources) = assemble(
            vec![],
            vec![
                track("All I Want", "Blue", Some(1), 214.0, r"D:\Music\Blue\01 All I Want.mp3", 192),
                track("Carey", "Blue", Some(4), 182.0, r"D:\Music\Blue\04 Carey.mp3", 192),
                track("All I Want", "Blue (Deluxe Edition)", Some(1), 215.0, r"D:\Flac\Blue Deluxe\01 All I Want.flac", 900),
                track("Carey (Demo)", "BLUE (Deluxe Edition)", Some(11), 170.0, r"D:\Flac\Blue Deluxe\11 Carey (Demo).flac", 900),
                // No number in their tags: the one the file's name starts with, else after the others, by name
                track("My Old Man", "Blue", None, 213.0, r"D:\Music\Blue\02 - My Old Man.mp3", 192),
                track("River", "Blue", None, 244.0, r"D:\Music\Blue\river.mp3", 192),
                track("A Case of You", "Blue", None, 262.0, r"D:\Music\Blue\a case of you.mp3", 192),
            ],
            vec![],
        );
        assert_eq!(lib.albums.len(), 1);
        let album = &lib.albums[0];
        assert_eq!((album.title.as_str(), album.key.as_str()), ("Blue", "joni mitchell|blue"));
        let shown: Vec<(&str, Option<u32>, bool, u32)> = album.track_ids.iter().map(|id| lib.tracks.iter().find(|t| &t.id == id).unwrap()).map(|t| (t.title.as_str(), t.number, t.lossless, t.copies)).collect();
        let expected = vec![("All I Want", Some(1), true, 1), ("My Old Man", Some(2), false, 0), ("Carey", Some(4), false, 0), ("Carey (Demo)", Some(11), true, 0), ("A Case of You", None, false, 0), ("River", None, false, 0)];
        assert_eq!(shown, expected);
        // The other copy stays in the library, marked, and the cover is looked for in every file
        let hidden: Vec<&str> = lib.tracks.iter().filter(|t| t.copy_of.is_some()).map(|t| t.path.as_str()).collect();
        assert_eq!(hidden, [r"D:\Music\Blue\01 All I Want.mp3"]);
        assert_eq!(sources[&album.id].len(), 7);
        // An edition that is here alone keeps its name
        let (lib, _) = assemble(vec![], vec![track("All I Want", "Blue (Deluxe Edition)", Some(1), 215.0, r"D:\Flac\Blue Deluxe\01 All I Want.flac", 900)], vec![]);
        assert_eq!(lib.albums[0].title, "Blue (Deluxe Edition)");
    }

    #[test]
    fn albums_matched_with_the_same_album_are_one_and_an_album_knows_how_many_songs_it_has() {
        let conn = crate::db::memory();
        conn.execute_batch(
            r#"INSERT INTO places(id, path, created_at) VALUES (1, 'D:\M', 1);
               INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
                 (1, 1, 'D:\M\Blue\01 All I Want.mp3', 5000000, 1, 'audio', 1, 1), (2, 1, 'D:\M\Bleu\01 All I Want.flac', 30000000, 1, 'audio', 2, 1),
                 (3, 1, 'D:\M\Bleu\04 Carey.flac', 30000000, 1, 'audio', 2, 1), (4, 1, 'D:\M\Court\03 Help Me.mp3', 5000000, 1, 'audio', 1, 1),
                 (5, 1, 'D:\M\Court\09 Twisted.mp3', 5000000, 1, 'audio', 1, 1);
               INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms, bitrate) VALUES
                 (1, 'All I Want', 'Joni Mitchell', 'Joni Mitchell', 'Blue', 1, 214000, 192), (2, 'All I Want', 'Joni Mitchell', 'Joni Mitchell', 'Bleu', 1, 214000, NULL),
                 (3, 'Carey', 'Joni Mitchell', 'Joni Mitchell', 'Bleu', 4, 182000, NULL), (4, 'Help Me', 'Joni Mitchell', 'Joni Mitchell', 'Court and Spark', 3, 200000, 192),
                 (5, 'Twisted', 'Joni Mitchell', 'Joni Mitchell', 'Court and Spark', 9, 140000, 192);
               INSERT INTO music_lookups(kind, key, state, external_id, edition, tried_at, look) VALUES
                 ('album', 'joni mitchell|blue', 'matched', 'g1', 'e1', 1, 0), ('album', 'joni mitchell|bleu', 'matched', 'g1', 'e1', 1, 0);
               INSERT INTO music_docs(kind, id, json, fetched_at) VALUES
                 ('release', 'e1', '{"edition":{"id":"e1","title":"Blue","discs":[10]},"album":{"id":"g1","title":"Blue","artists":[]},"songs":[]}', 1);"#,
        )
        .unwrap();
        let (lib, sources) = from_db(&conn).unwrap();
        let albums: Vec<(&str, Vec<&str>, Option<u32>, Vec<&str>)> =
            lib.albums.iter().map(|a| (a.title.as_str(), a.track_ids.iter().map(String::as_str).collect(), a.total, a.also.iter().map(String::as_str).collect())).collect();
        // The one with the most songs takes the other's; its size is the edition's. An album with no match takes
        // the highest number its files name
        assert_eq!(albums, vec![("Bleu", vec!["t2", "t3"], Some(10), vec!["joni mitchell|blue"]), ("Court and Spark", vec!["t4", "t5"], Some(9), vec![])]);
        let copy = lib.tracks.iter().find(|t| t.id == "t1").unwrap();
        let best = lib.tracks.iter().find(|t| t.id == "t2").unwrap();
        assert_eq!((copy.copy_of.as_deref(), copy.kbps, best.copies, best.lossless, best.kbps), (Some("t2"), 192, 1, true, 1121));
        assert_eq!(sources[&lib.albums[0].id].len(), 3);
        // A match that still wants a look joins nothing
        conn.execute("UPDATE music_lookups SET look = 1 WHERE key = 'joni mitchell|blue'", []).unwrap();
        assert_eq!(from_db(&conn).unwrap().0.albums.len(), 3);
    }

    #[test]
    fn a_compilation_in_one_folder_is_one_album_with_no_artist_of_its_own() {
        let track = |title: &str, artist: &str, album: &str, path: &str| {
            (LibTrack { id: String::new(), title: title.into(), artist: artist.into(), album: album.into(), number: None, disc: None, year: None, duration: 1.0, path: path.into(), unplayable: false, added_at: 0, missing: false, ..Default::default() }, artist.to_string())
        };
        let (lib, _) = assemble(
            vec![],
            vec![
                track("One", "Cecil Sharp Project", "English Folk", r"D:\Music\English Folk\01.mp3"),
                track("Two", "Bella Hardy", "English Folk", r"D:\Music\English Folk\02.mp3"),
                track("Three", "Bella Hardy", "English Folk", r"D:\Music\English Folk\03.mp3"),
                // The same title elsewhere is another album; an album on two discs stays one, by its artist
                track("Other", "Someone", "English Folk", r"D:\Music\Someone\English Folk\01.mp3"),
                track("A", "Pentangle", "Basket of Light", r"D:\Music\Pentangle\Basket of Light\CD1\01.mp3"),
                track("B", "Pentangle", "Basket of Light", r"D:\Music\Pentangle\Basket of Light\CD2\01.mp3"),
            ],
            vec![],
        );
        let albums: Vec<_> = lib.albums.iter().map(|a| (a.title.as_str(), a.artist.as_str(), a.track_ids.len())).collect();
        assert_eq!(albums, vec![("English Folk", "", 3), ("Basket of Light", "Pentangle", 2), ("English Folk", "Someone", 1)]);
    }

    #[test]
    fn what_stands_beside_a_file_comes_first_and_tmdb_fills_what_it_lacks() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'D:\\F\\a.mkv', 1, 1, 'video', 1, 1), (2, 'D:\\F\\b.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title) VALUES (1, 'movie', 'a'), (2, 'movie', 'b');
             INSERT INTO metadata(file_id, source, external_id, title, year, overview, genres, fetched_at) VALUES
               (1, 'nfo', 'imdb:tt1', NULL, NULL, NULL, NULL, 1), (1, 'tmdb', 'tmdb:1', 'Heat', 1995, 'A thief.', 'Crime', 1),
               (2, 'nfo', NULL, 'My Ronin', NULL, '', NULL, 1), (2, 'tmdb', 'tmdb:2', 'Ronin', 1998, 'A case.', 'Action, Crime', 1);",
        )
        .unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        let of = |id: &str| lib.movies.iter().find(|m| m.id == id).map(|m| (m.title.as_str(), m.year, m.overview.as_deref(), m.genres.len())).unwrap();
        assert_eq!(of("v1"), ("Heat", Some(1995), Some("A thief."), 1), "a .nfo with only an id hides nothing");
        assert_eq!(of("v2"), ("My Ronin", Some(1998), Some("A case."), 2));
    }

    #[test]
    fn copies_of_one_film_are_one_title_with_its_versions() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\Heat.1995.720p.mkv', 10, 1, 'video', 5, 1),
               (2, 1, 'D:\\F\\Heat (1995) Directors Cut 2160p.mkv', 40, 1, 'video', 9, 1),
               (3, 1, 'D:\\F\\some rip.mkv', 20, 1, 'video', 1, 1),
               (4, 1, 'D:\\F\\Not Heat at all.mkv', 20, 1, 'video', 1, 1),
               (5, 1, 'D:\\F\\Heat.1995.1080p.mkv', 30, 1, 'video', 1, 1),
               (6, 1, 'D:\\F\\Ronin.mkv', 30, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, width, height, poster) VALUES (1, 'movie', 'Heat', 1280, 720, 'p'), (2, 'movie', 'Heat', 3840, 2160, NULL),
               (3, 'movie', 'some rip', 1920, 1080, NULL), (4, 'movie', 'x', 1, 1, NULL), (5, 'movie', 'Heat', 1920, 1080, NULL), (6, 'movie', 'Ronin', 1, 1, NULL);
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) SELECT id, 'tmdb', 'tmdb:949', 'Heat', 1 FROM files WHERE id < 6;
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '3', 'chosen', 'tmdb:949', 1), ('movie', '4', 'matched', 'tmdb:949', 1);
             INSERT INTO overrides(file_id, external_id) VALUES (5, 'alone');",
        )
        .unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        let shown: Vec<(&str, usize)> = lib.movies.iter().map(|m| (m.id.as_str(), m.versions.len())).collect();
        // 1 and 2 by their names, 3 because the person picked it; 4 was matched by itself and its name says otherwise,
        // 5 stands alone because the person said so
        assert!(shown.contains(&("v2", 3)) && shown.contains(&("v4", 0)) && shown.contains(&("v5", 0)) && shown.contains(&("v6", 0)), "{shown:?}");
        assert_eq!(shown.len(), 4);
        let heat = lib.movies.iter().find(|m| m.id == "v2").unwrap();
        assert_eq!(heat.versions.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["v2", "v3", "v1"], "the best picture first");
        assert_eq!((heat.poster.as_deref(), heat.added_at, heat.versions[0].edition.as_deref()), (Some("p"), 9, Some("Director's cut")));
        // The day its file was last changed comes with it: a clip with no day of its own shows it
        assert_eq!(heat.modified, 1);
        // The best one can't be found: the next one is the film's file
        conn.execute("UPDATE files SET missing = 1 WHERE id = 2", []).unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        assert!(lib.movies.iter().any(|m| m.id == "v3" && m.versions.len() == 3 && m.versions[2].missing));
    }

    /// The same episode in two files (a small copy and a large one) is one row of its series, not two.
    #[test]
    fn copies_of_one_episode_are_one_episode_with_its_versions() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\TV', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\TV\\Dark\\Dark.S01E01.720p.mkv', 10, 1, 'video', 5, 1),
               (2, 1, 'D:\\TV\\Dark\\Dark.S01E01.2160p.mkv', 40, 1, 'video', 9, 1),
               (3, 1, 'D:\\TV\\Dark\\Dark.S01E02.mkv', 10, 1, 'video', 1, 1),
               (4, 1, 'D:\\TV\\Dark\\Dark.S01E02E03.mkv', 20, 1, 'video', 1, 1),
               (5, 1, 'D:\\TV\\Dark\\Dark.S02E01.mkv', 10, 1, 'video', 1, 1),
               (6, 1, 'D:\\TV\\Dark\\Dark.S01E01.Extended.1080p.mkv', 30, 1, 'video', 1, 1),
               (7, 1, 'D:\\TV\\Dark\\Dark.S01E04.CD1.avi', 10, 1, 'video', 1, 1),
               (8, 1, 'D:\\TV\\Dark\\Dark.S01E04.CD2.avi', 10, 1, 'video', 1, 1),
               (9, 1, 'D:\\TV\\Dark\\Dark.S01E04.mkv', 5, 1, 'video', 1, 1),
               (10, 1, 'D:\\TV\\Dark\\Making of.mkv', 5, 1, 'video', 1, 1),
               (11, 1, 'D:\\TV\\Dark\\Interview.mkv', 5, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, season, episode, episode_title, width, height, duration_ms) VALUES
               (1, 'episode', 'Dark', 1, 1, 'Secrets', 1280, 720, 3000000), (2, 'episode', 'Dark', 1, 1, NULL, 3840, 2160, 3000000),
               (3, 'episode', 'Dark', 1, 2, NULL, 1920, 1080, 3000000), (4, 'episode', 'Dark', 1, 2, NULL, 1920, 1080, 6000000),
               (5, 'episode', 'Dark', 2, 1, NULL, 1920, 1080, 3000000), (6, 'episode', 'Dark', 1, 1, NULL, 1920, 1080, 3300000),
               (7, 'episode', 'Dark', 1, 4, NULL, 640, 480, 1500000), (8, 'episode', 'Dark', 1, 4, NULL, 640, 480, 1600000),
               (9, 'episode', 'Dark', 1, 4, NULL, 320, 240, 3000000),
               (10, 'episode', 'Dark', NULL, NULL, NULL, 320, 240, 600000), (11, 'episode', 'Dark', NULL, NULL, NULL, 320, 240, 600000);
             INSERT INTO overrides(file_id, kind, title) VALUES (10, 'episode', 'Dark'), (11, 'episode', 'Dark');
             INSERT INTO metadata(file_id, source, title, fetched_at) VALUES (1, 'nfo', 'Secrets', 1);
             INSERT INTO file_titles(file_id, label) VALUES (1, 'For the phone');",
        )
        .unwrap();
        let rows = |conn: &Connection| -> Vec<(String, Vec<String>)> {
            let (lib, _) = from_db(conn).unwrap();
            assert_eq!(lib.series.len(), 1);
            lib.series[0].episodes.iter().map(|e| (e.id.clone(), e.versions.iter().map(|v| v.id.clone()).collect())).collect()
        };
        let s = |ids: &[&str]| ids.iter().map(|i| i.to_string()).collect::<Vec<_>>();
        // Season 1's first episode in three copies, the best picture first; the file with episodes 2 and 3 is not a
        // copy of episode 2; season 2's first episode is another episode; the two files with no number stay two
        assert_eq!(
            rows(&conn),
            [("v11".into(), s(&[])), ("v10".into(), s(&[])), ("v2".into(), s(&["v2", "v6", "v1"])), ("v3".into(), s(&[])), ("v4".into(), s(&[])), ("v7".into(), s(&["v7", "v9"])), ("v5".into(), s(&[]))]
        );
        let (lib, _) = from_db(&conn).unwrap();
        let first = lib.series[0].episodes.iter().find(|e| e.id == "v2").unwrap();
        // What the best file lacks comes from another; each copy with its name and its cut
        assert_eq!((first.episode_title.as_deref(), first.added_at, first.height), (Some("Secrets"), 9, Some(2160)));
        assert_eq!((first.versions[2].label.as_deref(), first.versions[1].edition.as_deref()), (Some("For the phone"), Some("Extended")));
        // A copy on two discs is one copy, with the length of both
        let fourth = lib.series[0].episodes.iter().find(|e| e.id == "v7").unwrap();
        assert_eq!((fourth.parts.len(), fourth.duration, fourth.versions[0].parts.len(), fourth.versions[1].parts.len()), (2, Some(3100.0), 2, 0));
        assert_eq!(fourth.files().iter().map(|f| f.id).collect::<Vec<_>>(), ["v7", "v8", "v9"]);

        // Kept apart by the person: an episode of its own again, with the same number; and back
        crate::versions::apart(&conn, &[6], true).unwrap();
        let apart = rows(&conn);
        assert!(apart.contains(&("v2".into(), s(&["v2", "v1"]))) && apart.contains(&("v6".into(), s(&[]))), "{apart:?}");
        crate::versions::apart(&conn, &[6], false).unwrap();
        assert!(rows(&conn).contains(&("v2".into(), s(&["v2", "v6", "v1"]))));

        // The best one can't be found: the next one is the episode's file
        conn.execute("UPDATE files SET missing = 1 WHERE id = 2", []).unwrap();
        assert!(rows(&conn).contains(&("v6".into(), s(&["v6", "v1", "v2"]))));
    }

    /// What the person wrote for an episode is on each of its files: whichever of them the episode is shown by.
    #[test]
    fn an_episode_s_edits_are_on_each_of_its_copies() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\TV', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\TV\\Dark\\Dark.S01E01.720p.mkv', 10, 1, 'video', 1, 1), (2, 1, 'D:\\TV\\Dark\\Dark.S01E01.2160p.mkv', 40, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, season, episode, width, height) VALUES (1, 'episode', 'Dark', 1, 1, 1280, 720), (2, 'episode', 'Dark', 1, 1, 3840, 2160);",
        )
        .unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        // Asked by the path of the copy that is not the one shown
        let what = crate::edits::What { kind: "episode".into(), key: "D:\\TV\\Dark\\Dark.S01E01.720p.mkv".into() };
        crate::edits::save(&conn, &lib, &what, &[crate::edits::Change { field: "episode_name".into(), value: Some("Geheimnisse".into()) }]).unwrap();
        let on: Vec<i64> = conn.prepare("SELECT file_id FROM file_edits WHERE field = 'episode_name' ORDER BY file_id").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
        assert_eq!(on, [1, 2]);
        let name = |conn: &Connection| from_db(conn).unwrap().0.series[0].episodes[0].episode_title.clone();
        assert_eq!(name(&conn).as_deref(), Some("Geheimnisse"));
        // The large copy leaves the library: the episode is the small one, and keeps its name
        conn.execute("UPDATE files SET removed_at = 5 WHERE id = 2", []).unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        assert_eq!((lib.series[0].episodes[0].id.as_str(), lib.series[0].episodes[0].versions.len(), name(&conn).as_deref()), ("v1", 0, Some("Geheimnisse")));
    }

    /// A series named like a film, its files with no season mark: each was matched as the film, by its name.
    #[test]
    fn files_much_shorter_than_the_film_they_are_named_like_are_in_doubt() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\Akira (1988).mkv', 40, 1, 'video', 1, 1),
               (2, 1, 'D:\\F\\tv\\Akira (1988) 01.mkv', 90, 1, 'video', 1, 1),
               (3, 1, 'D:\\F\\tv\\Akira (1988) 02.mkv', 90, 1, 'video', 1, 1),
               (4, 1, 'D:\\F\\Akira.1988.TV.cut.mkv', 30, 1, 'video', 1, 1),
               (5, 1, 'D:\\F\\picked\\Akira (1988).mkv', 10, 1, 'video', 1, 1),
               (6, 1, 'D:\\F\\kept\\Akira (1988).mkv', 10, 1, 'video', 1, 1),
               (7, 1, 'D:\\F\\Akira (1988) CD1.avi', 10, 1, 'video', 1, 1),
               (8, 1, 'D:\\F\\Akira (1988) CD2.avi', 10, 1, 'video', 1, 1),
               (9, 1, 'D:\\F\\unknown\\Akira (1988).mkv', 10, 1, 'video', 1, 1);
             -- The film runs 124 minutes; the two episodes 24, in a larger picture than the film's own file
             INSERT INTO videos(file_id, kind, title, width, height, duration_ms) VALUES (1, 'movie', 'Akira', 1920, 1080, 7440000),
               (2, 'movie', 'Akira', 3840, 2160, 1440000), (3, 'movie', 'Akira', 3840, 2160, 1450000), (4, 'movie', 'Akira', 1280, 720, 6000000),
               (5, 'movie', 'Akira', 640, 480, 1440000), (6, 'movie', 'Akira', 640, 480, 1440000),
               (7, 'movie', 'Akira', 640, 480, 3700000), (8, 'movie', 'Akira', 640, 480, 3740000), (9, 'movie', 'Akira', 640, 480, NULL);
             INSERT INTO metadata(file_id, source, external_id, title, runtime_min, fetched_at) SELECT id, 'tmdb', 'tmdb:149', 'Akira', 124, 1 FROM files;
             -- One short file the person matched themselves, one they put with the film
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '5', 'chosen', 'tmdb:149', 1);
             INSERT INTO file_titles(file_id, title) VALUES (6, 'tmdb:149');",
        )
        .unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        assert_eq!(lib.movies.len(), 1, "they stay with the film until the person says what they are");
        let akira = &lib.movies[0];
        let doubt: Vec<&str> = akira.versions.iter().filter(|v| v.doubt).map(|v| v.id.as_str()).collect();
        // Not the shorter cut (four fifths of the film), not what the person chose or put there, not the parts of a
        // copy on two discs, not a file whose length is not known
        assert_eq!(doubt, ["v2", "v3"]);
        assert_eq!(akira.id, "v1", "the film is shown by a file that is surely it, whatever the picture of the others");
        assert_eq!(akira.versions.iter().rev().take(2).map(|v| v.id.as_str()).collect::<Vec<_>>(), ["v3", "v2"], "those in doubt last");
        // With no length known for the film, nothing is in doubt
        conn.execute("UPDATE metadata SET runtime_min = NULL", []).unwrap();
        assert!(from_db(&conn).unwrap().0.movies[0].versions.iter().all(|v| !v.doubt));
    }

    /// A large library, read whole (run by hand: cargo test --release large -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn a_large_library_is_read_in_time() {
        let conn = crate::db::memory();
        conn.execute("INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\V', 1)", []).unwrap();
        let words = "A long enough description, as TMDB writes them, to count for something when it is sent to the window. ".repeat(3);
        let tx = conn.unchecked_transaction().unwrap();
        for id in 1..=10_000i64 {
            let path = if id <= 1500 { format!("D:\\V\\Films\\Some.Film.{id}.1999.1080p.BluRay.x264.mkv") } else { format!("D:\\V\\Shows\\Show {}\\Season {}\\Show.S{:02}E{:02}.720p.mkv", id % 200, id % 5 + 1, id % 5 + 1, id / 1000 % 25 + 1) };
            tx.execute("INSERT OR IGNORE INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (?1, 1, ?2, 1, 1, 'video', 1, 1)", rusqlite::params![id, format!("{path}.{id}.mkv")]).unwrap();
            tx.execute("INSERT INTO videos(file_id, kind, title, duration_ms) VALUES (?1, 'movie', 'x', 5000000)", [id]).unwrap();
            tx.execute("INSERT INTO metadata(file_id, source, external_id, title, year, overview, genres, rating, fetched_at) VALUES (?1, 'tmdb', ?2, 'T', 1999, ?3, 'Drama, Crime', 7.1, 1)", rusqlite::params![id, format!("tmdb:{id}"), words]).unwrap();
            tx.execute("INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', ?1, 'matched', ?2, 1)", rusqlite::params![id.to_string(), format!("tmdb:{id}")]).unwrap();
        }
        tx.commit().unwrap();
        for round in ["first", "again"] {
            let at = std::time::Instant::now();
            let (lib, _) = from_db(&conn).unwrap();
            let read = at.elapsed();
            let at = std::time::Instant::now();
            let json = serde_json::to_string(&lib).unwrap();
            println!("{round}: {} films, {} series, read {read:?}, written {:?}, {} KB", lib.movies.len(), lib.series.len(), at.elapsed(), json.len() / 1024);
        }
    }
}
