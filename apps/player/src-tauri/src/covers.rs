//! Album covers, kept (Plan 8, Round O). An album's cover is its songs' own picture, or a cover image in their
//! folder. It is made once, written into the image cache under its hash, and reaches the window at the pictures'
//! address like every other picture (`art.rs`); before, it was made again in every session and sent as data.
//!
//! Which cover is which album's is kept beside the cache in `covers.json`, by the album's first file, with a mark of
//! what the cover was made from (its files' sizes and times): a cover is made again when one of them changes. The
//! file can be thrown away, everything in it is made again from the songs; it is not in the library's database.
//!
//! One place takes a cover's bytes and keeps them (`keep`). The covers found online go through it too
//! (`musicbrainz.rs`): where the bytes come from is all that differs.

use crate::db::{self, Db};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

/// How wide and how high a kept cover is at most.
pub const WIDTH: u32 = 500;
/// How the image cache marks a cover made from the person's own files. Clear cache leaves these, as it leaves the
/// art found beside a video; one goes when its album does (`prune`).
pub const ORIGIN: &str = "album";
const FILE: &str = "covers.json";
/// A change is written a moment later, so a page of covers made at once is one write.
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// What is kept of one album.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// What it was made from (`signature`).
    pub made_from: String,
    /// Nothing: the album has no cover of its own.
    pub hash: Option<String>,
}

/// Album (its first file) → its cover.
pub type Index = HashMap<String, Entry>;

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    albums: Index,
}

#[derive(Default)]
pub struct Kept {
    /// Read from `covers.json` on first use.
    index: Mutex<Option<Index>>,
    saving: AtomicBool,
    /// What is kept for albums that are gone was dropped in this session (`after_library`).
    pruned: AtomicBool,
}

/// A cover ready to be kept.
pub struct Made {
    pub hash: String,
    jpeg: Vec<u8>,
    size: (u32, u32),
}

/// A cover from a picture's bytes: `WIDTH` at most (a smaller one stays as it is), as a JPEG, named by its content.
pub fn made(bytes: &[u8]) -> Option<Made> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > WIDTH || img.height() > WIDTH { img.thumbnail(WIDTH, WIDTH) } else { img };
    let jpeg = crate::art::jpeg(&img, 86)?;
    let mut h = blake3::Hasher::new();
    h.update(b"cover");
    h.update(&jpeg);
    Some(Made { hash: h.finalize().to_hex()[..32].to_string(), jpeg, size: (img.width(), img.height()) })
}

/// Writes a cover into the image cache and notes it there; its hash.
pub fn store(conn: &Connection, cache: &Path, cover: &Made, origin: &str) -> Option<String> {
    let file = cache.join(format!("{}.jpg", cover.hash));
    std::fs::write(&file, &cover.jpeg).ok()?;
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin) VALUES (?1, 'cover', ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at",
        params![cover.hash, file.to_string_lossy(), cover.size.0, cover.size.1, cover.jpeg.len() as i64, db::now(), origin],
    )
    .ok()?;
    Some(cover.hash.clone())
}

/// A cover's bytes → its hash in the image cache. `origin`: `ORIGIN` for one of the person's own, `caa` for one
/// found online.
pub fn keep(conn: &Connection, cache: &Path, bytes: &[u8], origin: &str) -> Option<String> {
    store(conn, cache, &made(bytes)?, origin)
}

/// What an album is kept under: its first file.
fn key(files: &[PathBuf]) -> Option<String> {
    files.first().map(|f| f.to_string_lossy().into_owned())
}

/// A mark of what an album's cover is made from: the files a cover is looked for in and the cover images of their
/// folder, each with its size and time. Nothing when the first file can't be reached (a disk that is not plugged
/// in): what was kept before is then shown as it is.
pub fn signature(files: &[PathBuf]) -> Option<String> {
    let stamp = |p: &Path| {
        let meta = std::fs::metadata(p).ok()?;
        let at = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        Some(format!("{}|{}|{at}\n", p.to_string_lossy(), meta.len()))
    };
    let first = files.first()?;
    let mut h = blake3::Hasher::new();
    h.update(stamp(first)?.as_bytes());
    for f in files.iter().take(crate::library::COVER_FILES).skip(1) {
        h.update(stamp(f).unwrap_or_default().as_bytes());
    }
    if let Some(dir) = first.parent() {
        for name in crate::library::FOLDER_COVERS {
            h.update(stamp(&dir.join(name)).unwrap_or_default().as_bytes());
        }
    }
    Some(h.finalize().to_hex()[..16].to_string())
}

fn there(cache: &Path, hash: &str) -> bool {
    cache.join(format!("{hash}.jpg")).is_file()
}

/// What is known of an album without making anything: `Some(answer)` when the kept cover (or the kept "it has
/// none") still stands, nothing when the cover has to be made.
fn settled(known: Option<&Entry>, now: Option<&str>, cache: &Path) -> Option<Option<String>> {
    match (known, now) {
        // Its files can't be reached: the cover it had, if it is still here.
        (Some(e), None) => Some(e.hash.clone().filter(|h| there(cache, h))),
        (None, None) => Some(None),
        (Some(e), Some(now)) if e.made_from == now && e.hash.as_ref().is_none_or(|h| there(cache, h)) => Some(e.hash.clone()),
        _ => None,
    }
}

fn read(dir: &Path) -> Index {
    std::fs::read(dir.join(FILE)).ok().and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok()).map(|s| s.albums).unwrap_or_default()
}

fn write(dir: &Path, index: &Index) {
    // Whole or not at all: written beside it, then moved over it.
    let part = dir.join(format!("{FILE}.part"));
    if serde_json::to_vec(&Saved { albums: index.clone() }).ok().and_then(|json| std::fs::write(&part, json).ok()).is_some() {
        let _ = std::fs::rename(&part, dir.join(FILE));
    }
}

impl Kept {
    fn with<T>(&self, dir: &Path, f: impl FnOnce(&mut Index) -> T) -> T {
        let mut index = self.index.lock().unwrap();
        f(index.get_or_insert_with(|| read(dir)))
    }

    /// An album's own cover, by the files it may come from: the one kept, or made now and kept. `dir` holds
    /// `covers.json`, `cache` the pictures. `note` writes a made cover into the cache (`store`, with the library's
    /// connection, taken only for that moment). `(its hash, whether something was made or changed)`.
    pub fn own(&self, dir: &Path, cache: &Path, files: &[PathBuf], note: impl FnOnce(&Made) -> Option<String>) -> (Option<String>, bool) {
        let Some(key) = key(files) else { return (None, false) };
        let now = signature(files);
        if let Some(answer) = self.with(dir, |index| settled(index.get(&key), now.as_deref(), cache)) {
            return (answer, false);
        }
        let Some(made_from) = now else { return (None, false) };
        // Reading the songs and making the picture takes a while: nothing is held meanwhile, so covers are made side by side.
        let hash = crate::library::cover_bytes(files).and_then(|bytes| made(&bytes)).and_then(|cover| note(&cover));
        self.with(dir, |index| index.insert(key, Entry { made_from, hash: hash.clone() }));
        (hash, true)
    }

    /// The albums that are no longer in the library are forgotten, and the covers nothing is kept for any more are
    /// taken out of the cache. `albums`: every album's files. How many covers went.
    pub fn prune(&self, dir: &Path, cache: &Path, conn: &Connection, albums: &HashMap<String, Vec<PathBuf>>) -> usize {
        let here: HashSet<String> = albums.values().filter_map(|files| key(files)).collect();
        let (kept, changed): (HashSet<String>, bool) = self.with(dir, |index| {
            let before = index.len();
            index.retain(|album, _| here.contains(album));
            (index.values().filter_map(|e| e.hash.clone()).collect(), index.len() != before)
        });
        if changed {
            self.with(dir, |index| write(dir, index));
        }
        // One made a moment ago may not be in the index yet: it is left alone.
        let old = db::now() - 600;
        let rows: Vec<String> = conn
            .prepare("SELECT hash FROM images WHERE origin = ?1 AND last_used_at < ?2")
            .and_then(|mut st| st.query_map(params![ORIGIN, old], |r| r.get(0)).map(|m| m.flatten().collect()))
            .unwrap_or_default();
        let gone: Vec<String> = rows.into_iter().filter(|hash| !kept.contains(hash)).collect();
        for hash in &gone {
            let _ = conn.execute("DELETE FROM images WHERE hash = ?1 AND origin = ?2", params![hash, ORIGIN]);
            crate::art::remove(cache, hash);
        }
        gone.len()
    }
}

fn data_dir(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir())
}

/// Writes the index a moment after a change (once for the changes of that moment).
fn save_soon(app: &AppHandle) {
    let state = app.state::<Kept>();
    if state.saving.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("covers-index".into()).spawn(move || {
        std::thread::sleep(SAVE_AFTER);
        let state = app.state::<Kept>();
        state.saving.store(false, Ordering::SeqCst);
        let dir = data_dir(&app);
        state.with(&dir, |index| write(&dir, index));
    });
    if spawned.is_err() {
        state.saving.store(false, Ordering::SeqCst);
    }
}

/// An album's own cover as the pages ask for it: its hash in the image cache, or nothing.
pub fn own(app: &AppHandle, files: &[PathBuf]) -> Option<String> {
    let cache = crate::art::images_dir(app);
    let note = |cover: &Made| {
        let db = app.state::<Db>();
        let conn = db.conn().ok()?;
        store(&conn, &cache, cover, ORIGIN)
    };
    let (hash, changed) = app.state::<Kept>().own(&data_dir(app), &cache, files, note);
    if changed {
        save_soon(app);
    }
    hash
}

/// After the library was read: what is kept for albums that are gone is dropped. Once in a session, the first time:
/// later, a page may still show a cover whose album changed, and a picture never goes from under a tile.
pub fn after_library(app: &AppHandle, albums: &HashMap<String, Vec<PathBuf>>) {
    if app.state::<Kept>().pruned.swap(true, Ordering::SeqCst) {
        return;
    }
    let db = app.state::<Db>();
    let Ok(conn) = db.conn() else { return };
    app.state::<Kept>().prune(&data_dir(app), &crate::art::images_dir(app), &conn, albums);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pmp-kept-covers-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (cache, album) = (dir.join("images"), dir.join("music").join("Blue"));
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&album).unwrap();
        (dir, cache, album)
    }

    fn picture(side: u32, shade: u8) -> Vec<u8> {
        crate::art::jpeg(&image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(side, side, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, shade]))), 90).unwrap()
    }

    /// An album of one song (not a real one: its cover is the image in its folder).
    fn album(folder: &Path, cover: Option<&[u8]>) -> Vec<PathBuf> {
        let song = folder.join("01 All I Want.flac");
        std::fs::write(&song, b"not a song").unwrap();
        if let Some(bytes) = cover {
            std::fs::write(folder.join("cover.jpg"), bytes).unwrap();
        }
        vec![song]
    }

    fn width(cache: &Path, hash: &str) -> u32 {
        image::open(cache.join(format!("{hash}.jpg"))).unwrap().width()
    }

    #[test]
    fn a_cover_is_made_once_and_made_again_when_its_file_changes() {
        let (dir, cache, folder) = place("once");
        let conn = db::memory();
        let files = album(&folder, Some(&picture(900, 40)));
        let kept = Kept::default();
        let makes = std::cell::Cell::new(0);
        let note = |cover: &Made| {
            makes.set(makes.get() + 1);
            store(&conn, &cache, cover, ORIGIN)
        };
        let (first, changed) = kept.own(&dir, &cache, &files, note);
        let first = first.expect("the folder's cover");
        assert!(changed && crate::art::is_hash(&first));
        assert_eq!(width(&cache, &first), WIDTH, "a large cover is kept {WIDTH} wide");
        let (kind, origin): (String, String) = conn.query_row("SELECT kind, origin FROM images WHERE hash = ?1", [&first], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((kind.as_str(), origin.as_str()), ("cover", ORIGIN));
        assert_eq!(crate::art::read(&cache, &first).map(|(_, mime)| mime), Some("image/jpeg"), "the pictures' address answers it");

        // Asked again, in this session or the next (another `Kept` reads what was written): nothing is made
        assert_eq!(kept.own(&dir, &cache, &files, note), (Some(first.clone()), false));
        kept.with(&dir, |index| write(&dir, index));
        assert_eq!(Kept::default().own(&dir, &cache, &files, note), (Some(first.clone()), false));
        assert_eq!(makes.get(), 1);

        // Another picture in its folder: made again
        std::fs::write(folder.join("cover.jpg"), picture(300, 200)).unwrap();
        let (second, changed) = kept.own(&dir, &cache, &files, note);
        let second = second.unwrap();
        assert!(changed && second != first);
        assert_eq!(width(&cache, &second), 300, "a small cover is not made larger");
        assert_eq!(makes.get(), 2);

        // Its file gone from the cache: made again, the same picture under the same name
        crate::art::remove(&cache, &second);
        assert_eq!(kept.own(&dir, &cache, &files, note), (Some(second.clone()), true));
        assert_eq!(makes.get(), 3);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_index_is_made_again_when_it_is_gone_and_an_album_without_a_cover_is_not_read_twice() {
        let (dir, cache, folder) = place("index");
        let conn = db::memory();
        let files = album(&folder, Some(&picture(640, 90)));
        let bare = album(&dir.join("music"), None);
        let note = |cover: &Made| store(&conn, &cache, cover, ORIGIN);
        let kept = Kept::default();
        let first = kept.own(&dir, &cache, &files, note).0.unwrap();
        assert_eq!(kept.own(&dir, &cache, &bare, note), (None, true));
        assert_eq!(kept.own(&dir, &cache, &bare, note), (None, false), "that it has none is kept too");
        kept.with(&dir, |index| write(&dir, index));
        assert!(dir.join(FILE).is_file() && !dir.join(format!("{FILE}.part")).exists());

        // The file thrown away, or not one of ours: everything is made again, and is what it was
        for broken in [None, Some("{ not json")] {
            match broken {
                None => std::fs::remove_file(dir.join(FILE)).unwrap(),
                Some(text) => std::fs::write(dir.join(FILE), text).unwrap(),
            }
            let again = Kept::default();
            assert_eq!(again.own(&dir, &cache, &files, note), (Some(first.clone()), true));
            again.with(&dir, |index| write(&dir, index));
            assert_eq!(read(&dir).get(&key(&files).unwrap()).and_then(|e| e.hash.clone()), Some(first.clone()));
        }

        // A disk that is not plugged in: the cover it had is shown, and nothing is forgotten
        let away = vec![dir.join("gone").join("01.flac")];
        assert_eq!(kept.own(&dir, &cache, &away, note), (None, false));
        kept.with(&dir, |index| index.insert(key(&away).unwrap(), Entry { made_from: "before".into(), hash: Some(first.clone()) }));
        assert_eq!(kept.own(&dir, &cache, &away, note), (Some(first.clone()), false));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn covers_of_albums_that_are_gone_leave_the_cache_and_the_sweep_leaves_the_others() {
        let (dir, cache, folder) = place("prune");
        let conn = db::memory();
        let stays = album(&folder, Some(&picture(600, 10)));
        let other = dir.join("music").join("Hejira");
        std::fs::create_dir_all(&other).unwrap();
        let goes = album(&other, Some(&picture(600, 250)));
        let note = |cover: &Made| store(&conn, &cache, cover, ORIGIN);
        let kept = Kept::default();
        let (a, b) = (kept.own(&dir, &cache, &stays, note).0.unwrap(), kept.own(&dir, &cache, &goes, note).0.unwrap());
        assert_ne!(a, b);
        // Nothing in the database points at an album's own cover: the sweep must not take it for an orphan
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!(crate::cache::sweep(&conn, &cache), 0);
        assert!(there(&cache, &a) && there(&cache, &b));

        let library = HashMap::from([("a0".to_string(), stays.clone())]);
        assert_eq!(kept.prune(&dir, &cache, &conn, &library), 1);
        assert!(there(&cache, &a) && !there(&cache, &b));
        assert_eq!(conn.query_row("SELECT count(*) FROM images", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(read(&dir).len(), 1, "the index is written without the album that is gone");
        assert_eq!(kept.prune(&dir, &cache, &conn, &library), 0);

        // Clear cache leaves an album's own cover, as it leaves the art beside a video; one found online goes
        let online = keep(&conn, &cache, &picture(600, 128), "caa").unwrap();
        conn.execute("INSERT INTO album_art(key, state, cover, tried_at) VALUES ('joni mitchell|blue', 'found', ?1, 1)", [&online]).unwrap();
        assert_eq!(crate::cache::clear(&conn, &cache), 1);
        assert!(there(&cache, &a) && !there(&cache, &online));
        assert_eq!(kept.own(&dir, &cache, &stays, note), (Some(a.clone()), false));
        std::fs::remove_dir_all(dir).ok();
    }

    /// How long an album's cover takes, the old way (made again in every session and sent as data) and kept. Run by
    /// hand: `PASTEL_COVER_MUSIC=<a folder of music> cargo test --release covers::tests::measure -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure() {
        use base64::Engine;
        let Ok(music) = std::env::var("PASTEL_COVER_MUSIC") else { return };
        let (dir, cache, _) = place("measure");
        let conn = db::memory();
        let (_, albums) = crate::library::scan(Path::new(&music));
        let albums: Vec<Vec<PathBuf>> = albums.into_values().collect();
        let note = |cover: &Made| store(&conn, &cache, cover, ORIGIN);
        let ms = |began: std::time::Instant| began.elapsed().as_secs_f64() * 1000.0;

        let began = std::time::Instant::now();
        let sent: usize = albums.iter().filter_map(|files| crate::library::cover_thumbnail(files)).map(|jpg| base64::engine::general_purpose::STANDARD.encode(jpg).len()).sum();
        let old = ms(began);
        let kept = Kept::default();
        let began = std::time::Instant::now();
        let made = albums.iter().filter(|files| kept.own(&dir, &cache, files, note).0.is_some()).count();
        let first = ms(began);
        kept.with(&dir, |index| write(&dir, index));
        let next = Kept::default();
        let began = std::time::Instant::now();
        let again = albums.iter().filter(|files| next.own(&dir, &cache, files, note).0.is_some()).count();
        let later = ms(began);
        assert_eq!(made, again);
        let on_disk: u64 = std::fs::read_dir(&cache).unwrap().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
        println!("{} albums, {made} with a cover of their own, one after the other", albums.len());
        println!("before (made in every session, 256 px, sent as data): {old:.0} ms, {:.1} MB sent to the window", sent as f64 / 1_048_576.0);
        println!("now, the first time (made, {WIDTH} px, kept): {first:.0} ms, {:.1} MB on disk, {} bytes sent", on_disk as f64 / 1_048_576.0, made * 32);
        println!("now, in every later session (looked up): {later:.0} ms");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_cover_found_online_is_kept_the_same_way() {
        let (dir, cache, _) = place("online");
        let conn = db::memory();
        let hash = keep(&conn, &cache, &picture(1200, 77), "caa").unwrap();
        assert_eq!(width(&cache, &hash), WIDTH);
        let origin: String = conn.query_row("SELECT origin FROM images WHERE hash = ?1", [&hash], |r| r.get(0)).unwrap();
        assert_eq!(origin, "caa");
        assert_eq!(keep(&conn, &cache, b"not a picture", "caa"), None);
        std::fs::remove_dir_all(dir).ok();
    }
}
