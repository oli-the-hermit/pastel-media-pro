//! Pictures: how they are kept, how they reach the window, and those fetched only for what is opened (a title's logo
//! and large backdrop, the faces of its cast).
//!
//! The window asks for a picture by its hash at an address of the app's own (`pmp-art`): nothing but a hash is
//! accepted, so no path of the computer can be named. A hash is its content: the window may keep it for good. Large
//! pictures have a small copy beside them ("<hash>-s.jpg") for tiles, and a medium one ("<hash>-m.jpg"), made the
//! first time it is asked for, for tiles on a TV or a dense screen, where the small one would be drawn larger than it is.

use crate::db::{self, Db};
use crate::online::{self, Failure, Http};
use crate::tmdb::{Kind, Title, Tmdb};
use image::DynamicImage;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// The address pictures are asked for at: `http://pmp-art.localhost/<hash>` on Windows.
pub const SCHEME: &str = "pmp-art";

/// How wide a small copy is, by kind; nothing for kinds that have none.
fn small_width(kind: &str) -> Option<u32> {
    match kind {
        "poster" => Some(342),
        "backdrop" | "still" => Some(480),
        _ => None,
    }
}

pub fn jpeg(img: &DynamicImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = vec![];
    DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)).ok()?;
    Some(out)
}

/// The same picture, `width` wide at most.
pub fn at_most(img: DynamicImage, width: u32) -> DynamicImage {
    if img.width() > width {
        img.resize(width, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    }
}

/// Writes a picture and its small copy; how many bytes they are. `ext` is "jpg" or "png" (a logo's see-through one).
pub fn write(cache: &Path, hash: &str, kind: &str, bytes: &[u8], img: &DynamicImage, ext: &str) -> Option<u64> {
    std::fs::write(cache.join(format!("{hash}.{ext}")), bytes).ok()?;
    let mut total = bytes.len() as u64;
    // Not worth a copy when it is hardly larger.
    if let Some(width) = small_width(kind).filter(|w| img.width() > w + w / 3) {
        let small = jpeg(&img.resize(width, u32::MAX, image::imageops::FilterType::Triangle), 82)?;
        std::fs::write(cache.join(format!("{hash}-s.jpg")), &small).ok()?;
        total += small.len() as u64;
    }
    Some(total)
}

/// How wide a medium copy is, by the picture's shape: a poster, or a backdrop or an episode's picture. Twice the
/// small copy.
fn medium_width(width: u32, height: u32) -> u32 {
    if height > width {
        684
    } else {
        960
    }
}

/// A picture's medium copy, made the first time it is asked for and written beside the picture. Nothing when the
/// whole picture is the one to show: it is hardly larger than the copy would be, or it is not a JPEG.
fn medium(cache: &Path, hash: &str) -> Option<Vec<u8>> {
    static PARTS: AtomicU64 = AtomicU64::new(0);
    let file = cache.join(format!("{hash}-m.jpg"));
    if let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }
    let full = cache.join(format!("{hash}.jpg"));
    // Its size is read from its first bytes: most pictures are not large enough, and are not opened for that.
    let (w, h) = image::ImageReader::open(&full).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    let width = medium_width(w, h);
    if w <= width + width / 4 {
        return None;
    }
    let img = image::load_from_memory(&std::fs::read(&full).ok()?).ok()?;
    let copy = jpeg(&img.resize(width, u32::MAX, image::imageops::FilterType::Triangle), 82)?;
    // Whole or not at all (two tiles may ask at the same moment): written under another name, then given its own.
    let part = cache.join(format!("{hash}-m.{}.part", PARTS.fetch_add(1, Ordering::Relaxed)));
    if std::fs::write(&part, &copy).is_ok() && std::fs::rename(&part, &file).is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Some(copy)
}

/// Removes a picture's files.
pub fn remove(cache: &Path, hash: &str) {
    for name in [format!("{hash}.jpg"), format!("{hash}-s.jpg"), format!("{hash}-m.jpg"), format!("{hash}.png")] {
        let _ = std::fs::remove_file(cache.join(name));
    }
}

pub fn is_hash(text: &str) -> bool {
    text.len() == 32 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// A picture's bytes and type, by what the window asks ("<hash>", "<hash>-s" or "<hash>-m"); nothing for anything
/// else. A picture with no copy of the size asked is answered whole.
pub fn read(cache: &Path, asked: &str) -> Option<(Vec<u8>, &'static str)> {
    let (hash, step) = match (asked.strip_suffix("-s"), asked.strip_suffix("-m")) {
        (Some(hash), _) => (hash, 's'),
        (_, Some(hash)) => (hash, 'm'),
        _ => (asked, ' '),
    };
    if !is_hash(hash) {
        return None;
    }
    let file = |name: String| std::fs::read(cache.join(name)).ok();
    let copy = match step {
        's' => file(format!("{hash}-s.jpg")),
        'm' => medium(cache, hash),
        _ => None,
    };
    copy.or_else(|| file(format!("{hash}.jpg")))
        .map(|b| (b, "image/jpeg"))
        .or_else(|| file(format!("{hash}.png")).map(|b| (b, "image/png")))
}

/// A picture of one point: the window asks for it once, to know that pictures can reach it this way.
fn ping() -> Option<Vec<u8>> {
    jpeg(&DynamicImage::new_rgb8(1, 1), 80)
}

/// What the address answers.
pub fn answer(app: &AppHandle, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let asked = path.trim_start_matches('/');
    if asked == "ping" {
        return ping().map(|p| (p, "image/jpeg"));
    }
    // A sheet of a video's small frames: they are kept apart from the pictures (scrub.rs).
    if let Some(sheet) = asked.strip_prefix("scrub/") {
        return crate::scrub::read(app, sheet);
    }
    let cache = images_dir(app);
    let fresh = asked.strip_suffix("-m").filter(|hash| is_hash(hash)).map(|hash| (hash.to_string(), cache.join(format!("{hash}-m.jpg")))).filter(|(_, file)| !file.exists());
    let found = read(&cache, asked);
    // A medium copy made just now counts in what the cache holds. Noted behind the answer, which does not wait for it.
    if let Some((hash, size)) = fresh.and_then(|(hash, file)| Some((hash, std::fs::metadata(file).ok()?.len()))) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Ok(conn) = app.state::<Db>().conn() {
                let _ = conn.execute("UPDATE images SET bytes = bytes + ?1 WHERE hash = ?2", params![size as i64, hash]);
            }
        });
    }
    found
}

pub fn images_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("images");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

// ---------------------------------------------------------------------------------------------------------------
// Fetched for what is opened

/// One picture to fetch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Want {
    /// movie, tv or person.
    pub kind: &'static str,
    pub id: u64,
    /// logo, backdrop or face.
    pub role: &'static str,
    pub path: String,
}

/// How many of a title's cast have their faces fetched.
pub const FACES: usize = 12;

/// The logo in the language asked, in English, one with no words, or any; of several, the best liked.
pub fn logo_of(t: &Title, language: &str) -> Option<String> {
    let own = language.get(..2).unwrap_or("en");
    let rank = |lang: Option<&str>| match lang {
        Some(l) if l == own => 0,
        Some("en") => 1,
        None => 2,
        _ => 3,
    };
    t.logos.iter().min_by(|a, b| rank(a.lang.as_deref()).cmp(&rank(b.lang.as_deref())).then(b.votes.total_cmp(&a.votes))).map(|l| l.path.clone())
}

pub fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => "movie",
        Kind::Show => "tv",
    }
}

/// The picture that is kept for something, if its file is still here.
pub fn kept(conn: &Connection, kind: &str, id: u64, role: &str) -> Option<String> {
    conn.query_row("SELECT hash FROM art WHERE kind = ?1 AND id = ?2 AND role = ?3", params![kind, id as i64, role], |r| r.get(0)).optional().ok().flatten()
}

/// Whether a see-through picture is light or dark: a white logo can't be seen on a light page, nor a black one on a dark.
pub(crate) fn tone(img: &DynamicImage) -> &'static str {
    let (mut sum, mut count) = (0f64, 0f64);
    for p in img.to_rgba8().pixels().filter(|p| p[3] > 128) {
        sum += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
        count += 1.0;
    }
    match sum / count.max(1.0) {
        l if l >= 175.0 => "light",
        l if l <= 75.0 => "dark",
        _ => "mixed",
    }
}

/// Fetches one picture and keeps it; whether there is one now.
pub fn fetch(conn: &Connection, cache: &Path, tmdb: &Tmdb, want: &Want) -> Result<bool, Failure> {
    // A logo drawn in SVG is there as PNG too, at any size; others only as they are.
    let (path, size) = match want.role {
        "logo" => (want.path.trim_end_matches(".svg").trim_end_matches(".png").to_string() + ".png", "w500"),
        "face" => (want.path.clone(), "w185"),
        _ => (want.path.clone(), "original"),
    };
    let bytes = match tmdb.picture(&path, size) {
        Ok(bytes) => bytes,
        Err(Failure::NotFound) => return Ok(false),
        Err(e) => return Err(e),
    };
    let unreadable = || Failure::Other("the picture could not be read".into());
    let img = image::load_from_memory(&bytes).map_err(|_| unreadable())?;
    let (bytes, img, ext) = match want.role {
        "logo" => (bytes, img, "png"),
        "backdrop" => {
            let img = at_most(img, 1920);
            (jpeg(&img, 86).ok_or_else(unreadable)?, img, "jpg")
        }
        _ => (jpeg(&img, 86).ok_or_else(unreadable)?, img, "jpg"),
    };
    let mut h = blake3::Hasher::new();
    h.update(want.role.as_bytes());
    h.update(&bytes);
    let hash = h.finalize().to_hex()[..32].to_string();
    // A large backdrop has no small copy of its own: tiles show the usual one.
    let kind = if want.role == "backdrop" { "full" } else { want.role };
    let size = write(cache, &hash, kind, &bytes, &img, ext).ok_or_else(unreadable)?;
    let stored = |e: rusqlite::Error| Failure::Other(e.to_string());
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin, remote, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'tmdb', ?8, ?7)
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at, fetched_at = excluded.fetched_at",
        params![hash, kind, cache.join(format!("{hash}.{ext}")).to_string_lossy(), img.width(), img.height(), size as i64, db::now(), format!("{}{}", want.role, want.path)],
    )
    .map_err(stored)?;
    let tone = (want.role == "logo").then(|| tone(&img));
    conn.execute("INSERT OR REPLACE INTO art(kind, id, role, hash, tone) VALUES (?1, ?2, ?3, ?4, ?5)", params![want.kind, want.id as i64, want.role, hash, tone]).map_err(stored)?;
    Ok(true)
}

#[derive(Default)]
pub struct Arts {
    queue: Mutex<VecDeque<Want>>,
    /// Asked for this session: a picture that can't be had is not asked for again and again.
    known: Mutex<HashSet<Want>>,
    wake: Condvar,
    started: AtomicBool,
}

/// A page shows these now: what is not here is fetched, the newest page first, and the pages hear of it (`library://art`).
pub fn want(app: &AppHandle, wants: Vec<Want>) {
    let state = app.state::<Arts>();
    {
        let mut known = state.known.lock().unwrap();
        let mut queue = state.queue.lock().unwrap();
        for w in wants.into_iter().rev() {
            if known.insert(w.clone()) {
                queue.push_front(w);
            }
        }
        if queue.is_empty() {
            return;
        }
    }
    if online::key("tmdb").is_none() {
        return;
    }
    if !state.started.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::Builder::new().name("art".into()).spawn(move || worker(app)).ok();
    }
    state.wake.notify_one();
}

/// Everything may be asked for again (the cache was cleared, a key was saved).
pub fn forget(app: &AppHandle) {
    let state = app.state::<Arts>();
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
}

fn worker(app: AppHandle) {
    let state = app.state::<Arts>();
    let cache = images_dir(&app);
    let http = Http::new();
    let mut conn: Option<Connection> = None;
    let mut made = 0usize;
    loop {
        let next = {
            let mut queue = state.queue.lock().unwrap();
            loop {
                if let Some(next) = queue.pop_front() {
                    break next;
                }
                if made > 0 {
                    drop(queue);
                    let _ = app.emit("library://art", ());
                    made = 0;
                    queue = state.queue.lock().unwrap();
                    continue;
                }
                queue = state.wake.wait(queue).unwrap();
            }
        };
        if conn.is_none() {
            conn = app.state::<Db>().another().ok();
        }
        let (Some(db), Some(key)) = (conn.as_ref(), online::key("tmdb")) else {
            state.queue.lock().unwrap().clear();
            continue;
        };
        let tmdb = Tmdb::new(&http, key, online::language(db));
        match fetch(db, &cache, &tmdb, &next) {
            Ok(true) => made += 1,
            Ok(false) => {}
            // No connection: what waits is asked for when its page is opened again.
            Err(Failure::Offline) => forget(&app),
            Err(_) => {
                state.known.lock().unwrap().remove(&next);
            }
        }
        // Faces come a few at a time, so a page fills as they do.
        if made >= 4 {
            let _ = app.emit("library://art", ());
            made = 0;
        }
    }
}

/// A picture of the cache as a data URL, for a window its address does not reach.
#[tauri::command]
pub async fn library_image(app: AppHandle, hash: String) -> Result<Option<String>, String> {
    use base64::Engine;
    let cache = images_dir(&app);
    tauri::async_runtime::spawn_blocking(move || read(&cache, &hash).map(|(bytes, mime)| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;
    use crate::tmdb::Art;

    fn cache(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pmp-art-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn picture(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 80])))
    }

    #[test]
    fn only_a_hash_is_answered_and_a_tile_gets_the_small_copy() {
        let dir = cache("read");
        let hash = "0123456789abcdef0123456789abcdef";
        let img = picture(780, 1170);
        let bytes = jpeg(&img, 86).unwrap();
        let total = write(&dir, hash, "poster", &bytes, &img, "jpg").unwrap();
        let (full, mime) = read(&dir, hash).unwrap();
        let (small, _) = read(&dir, &format!("{hash}-s")).unwrap();
        assert_eq!((full.len(), mime), (bytes.len(), "image/jpeg"));
        assert_eq!(image::load_from_memory(&small).unwrap().width(), 342);
        assert_eq!(total, (full.len() + small.len()) as u64);
        // One with no small copy is shown whole
        let little = "ffffffffffffffffffffffffffffffff";
        write(&dir, little, "poster", b"x", &picture(342, 513), "jpg").unwrap();
        assert_eq!(read(&dir, &format!("{little}-s")).unwrap().0, b"x");
        std::fs::write(dir.join("secret.txt"), b"no").unwrap();
        for bad in ["", "ping", "secret.txt", "../library.db", "0123456789abcdef0123456789abcde", "0123456789abcdef0123456789abcdef/..", "0123456789abcdef0123456789abcdef.jpg", "%2e%2e", "-s"] {
            assert!(read(&dir, bad).is_none(), "{bad}");
        }
        remove(&dir, hash);
        assert!(read(&dir, hash).is_none() && !dir.join(format!("{hash}-s.jpg")).exists());
        assert!(image::load_from_memory(&ping().unwrap()).is_ok_and(|p| (p.width(), p.height()) == (1, 1)), "the ping is a picture");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_tile_on_a_tv_gets_a_medium_copy_made_when_it_is_first_asked_for() {
        let dir = cache("medium");
        let wide_of = |hash: &str, step: &str| image::load_from_memory(&read(&dir, &format!("{hash}{step}")).unwrap().0).unwrap().width();
        let keep = |hash: &str, kind: &str, img: &DynamicImage| write(&dir, hash, kind, &jpeg(img, 86).unwrap(), img, "jpg").unwrap();
        // A person's own large poster, and a backdrop as TMDB gives it
        let (poster, backdrop) = ("11111111111111111111111111111111", "22222222222222222222222222222222");
        keep(poster, "poster", &picture(1400, 2100));
        keep(backdrop, "backdrop", &picture(1280, 720));
        assert!(!dir.join(format!("{poster}-m.jpg")).exists(), "not made before it is asked for");
        assert_eq!([wide_of(poster, "-s"), wide_of(poster, "-m"), wide_of(poster, "")], [342, 684, 1400]);
        assert_eq!([wide_of(backdrop, "-s"), wide_of(backdrop, "-m"), wide_of(backdrop, "")], [480, 960, 1280]);
        // Made once: the second time it is the file that was written
        let made = std::fs::read(dir.join(format!("{poster}-m.jpg"))).unwrap();
        assert_eq!(read(&dir, &format!("{poster}-m")).unwrap().0, made);
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        // One that is hardly larger is shown whole (TMDB's poster, 780 wide), and so is a see-through logo
        let (usual, logo) = ("33333333333333333333333333333333", "44444444444444444444444444444444");
        keep(usual, "poster", &picture(780, 1170));
        assert_eq!(wide_of(usual, "-m"), 780);
        assert!(!dir.join(format!("{usual}-m.jpg")).exists());
        write(&dir, logo, "logo", b"png", &picture(2000, 500), "png").unwrap();
        assert_eq!(read(&dir, &format!("{logo}-m")), Some((b"png".to_vec(), "image/png")));
        assert!(read(&dir, "-m").is_none() && read(&dir, "../secret-m").is_none());
        // Its copies go with it
        remove(&dir, poster);
        assert!(!dir.join(format!("{poster}-m.jpg")).exists() && read(&dir, &format!("{poster}-m")).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_logo_keeps_its_transparency_and_a_backdrop_is_made_1920_wide() {
        let dir = cache("fetch");
        let png = {
            let mut out = std::io::Cursor::new(vec![]);
            DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(40, 10, image::Rgba([255, 0, 0, 0]))).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let fake = Fake::start(vec![("/img/w500/l.png", 200, png.clone()), ("/img/original/b.jpg", 200, jpeg(&picture(3840, 2160), 60).unwrap()), ("/img/w185/f.jpg", 200, jpeg(&picture(185, 278), 60).unwrap())]);
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: String::new(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let conn = db::memory();
        let of = |kind: &'static str, role: &'static str, path: &str| fetch(&conn, &dir, &tmdb, &Want { kind, id: 7, role, path: path.into() });
        assert_eq!(of("movie", "logo", "/l.svg"), Ok(true), "an SVG is asked for as PNG");
        assert_eq!(of("movie", "backdrop", "/b.jpg"), Ok(true));
        assert_eq!(of("person", "face", "/f.jpg"), Ok(true));
        assert_eq!(of("person", "face", "/gone.jpg"), Ok(false));
        let (logo, mime) = read(&dir, &kept(&conn, "movie", 7, "logo").unwrap()).unwrap();
        assert_eq!((logo, mime), (png, "image/png"));
        let backdrop = kept(&conn, "movie", 7, "backdrop").unwrap();
        assert_eq!(image::load_from_memory(&read(&dir, &backdrop).unwrap().0).unwrap().width(), 1920);
        // They are in use, so the sweep leaves them
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!(crate::cache::sweep(&conn, &dir), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_logos_tone_is_that_of_what_is_drawn() {
        let logo = |r: u8, g: u8, b: u8| DynamicImage::ImageRgba8(image::RgbaImage::from_fn(10, 10, |x, _| if x < 5 { image::Rgba([r, g, b, 255]) } else { image::Rgba([0, 0, 0, 0]) }));
        assert_eq!([tone(&logo(255, 255, 255)), tone(&logo(10, 10, 20)), tone(&logo(220, 40, 30))], ["light", "dark", "mixed"]);
    }

    #[test]
    fn the_logo_is_in_the_language_asked_or_in_english() {
        let logo = |path: &str, lang: Option<&str>, votes: f64| Art { path: path.into(), lang: lang.map(Into::into), votes, ..Default::default() };
        let t = Title { logos: vec![logo("/de", Some("de"), 9.0), logo("/en1", Some("en"), 4.0), logo("/en2", Some("en"), 6.0), logo("/none", None, 9.0)], ..Default::default() };
        assert_eq!(logo_of(&t, "de-DE").as_deref(), Some("/de"));
        assert_eq!(logo_of(&t, "es-ES").as_deref(), Some("/en2"));
        assert_eq!(logo_of(&Title::default(), "en-US"), None);
    }
}
