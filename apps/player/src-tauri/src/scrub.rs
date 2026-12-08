//! Small frames along a video's length, shown over the timeline while the person looks for a moment. A second,
//! windowless engine (`engine::mpv`, `Output::Strip`) opens the file once and seeks from frame to frame; this module
//! packs what it writes into sheets of tiles and keeps them in a folder of its own, `<app data>/scrub/<key>/`
//! (`0.jpg`, `1.jpg`…, `index.json`), under its own limit: not in the picture cache, whose sweep would take them.
//!
//! They are made for the video that plays, when it starts, behind everything else; the window is told when they
//! are there (`scrub://ready`) and shows only the time until then. A video's key is made of its path, size and
//! date, so a file that was replaced gets new frames.

use image::{DynamicImage, RgbImage};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// One frame for this many seconds of a video.
pub const EVERY: f64 = 10.0;
/// A frame's longer side; the other follows the video's shape.
pub const WIDTH: u32 = 240;
/// A sheet holds this many frames across and down.
pub const COLUMNS: u32 = 10;
pub const ROWS: u32 = 10;
const QUALITY: u8 = 70;
/// What the folder may hold, in megabytes: some hundred films. The videos played longest ago go first.
const CAP_MB: u64 = 512;
/// A video with fewer frames than this (under a minute) shows only the time.
const FEWEST: usize = 6;
/// A frame is the key frame at or before its moment. One this many seconds before it shows another moment of the
/// video: that moment shows only the time (`Index::far`), and so does the whole video when most of its frames are
/// that far off (it has few key frames).
const FAR: f64 = 20.0;

/// What a video's sheets hold, written beside them as `index.json`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Index {
    /// Seconds from one frame to the next.
    pub every: f64,
    /// A frame's size on a sheet.
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    /// How many frames there are; the last sheet may not be full.
    pub count: usize,
    pub sheets: usize,
    /// The moments whose frame is of another moment of the video (far before them): only the time shows there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub far: Vec<usize>,
}

/// Packs frames into sheets as they come, in order, and writes each sheet when it is full.
pub struct Packer {
    dir: PathBuf,
    every: f64,
    tile: Option<(u32, u32)>,
    sheet: RgbImage,
    /// The frame a moment that gave none borrows: the one before it.
    last: Option<RgbImage>,
    /// How many frames are placed, counting the borrowed ones.
    placed: usize,
    sheets: usize,
    far: Vec<usize>,
    pub bytes: u64,
}

impl Packer {
    /// `every`: the seconds from one frame to the next.
    pub fn new(dir: &Path, every: f64) -> Packer {
        Packer { dir: dir.to_path_buf(), every, tile: None, sheet: RgbImage::new(1, 1), last: None, placed: 0, sheets: 0, far: Vec::new(), bytes: 0 }
    }

    /// Moment `index` got a frame that is far before it: it is kept out of what the window shows.
    pub fn far(&mut self, index: usize) {
        self.far.push(index);
    }

    fn place(&mut self, frame: &RgbImage) -> Result<(), String> {
        let (w, h) = self.tile.ok_or("no frame yet")?;
        let per = (COLUMNS * ROWS) as usize;
        let at = (self.placed % per) as u32;
        image::imageops::replace(&mut self.sheet, frame, ((at % COLUMNS) * w) as i64, ((at / COLUMNS) * h) as i64);
        self.placed += 1;
        if self.placed % per == 0 {
            self.flush()?;
        }
        Ok(())
    }

    /// Writes the sheet being filled, cut to the rows it uses.
    fn flush(&mut self) -> Result<(), String> {
        let (w, h) = self.tile.ok_or("no frame yet")?;
        let per = (COLUMNS * ROWS) as usize;
        let held = self.placed - self.sheets * per;
        if held == 0 {
            return Ok(());
        }
        let rows = (held as u32).div_ceil(COLUMNS);
        let used = image::imageops::crop_imm(&self.sheet, 0, 0, COLUMNS * w, rows * h).to_image();
        let jpeg = crate::art::jpeg(&DynamicImage::ImageRgb8(used), QUALITY).ok_or("the sheet could not be written")?;
        std::fs::write(self.dir.join(format!("{}.jpg", self.sheets)), &jpeg).map_err(|e| e.to_string())?;
        self.bytes += jpeg.len() as u64;
        self.sheets += 1;
        self.sheet = RgbImage::new(COLUMNS * w, ROWS * h);
        Ok(())
    }

    /// The frame of moment `index`, read from the picture the engine wrote. Moments passed over since the last one
    /// show the frame before them.
    pub fn add(&mut self, index: usize, file: &Path) -> Result<(), String> {
        let mut frame = image::open(file).map_err(|e| e.to_string())?.to_rgb8();
        match self.tile {
            None => {
                self.tile = Some(frame.dimensions());
                self.sheet = RgbImage::new(COLUMNS * frame.width(), ROWS * frame.height());
            }
            Some((w, h)) if frame.dimensions() != (w, h) => frame = image::imageops::resize(&frame, w, h, image::imageops::FilterType::Triangle),
            _ => {}
        }
        while self.placed < index {
            let filler = self.last.clone().unwrap_or_else(|| frame.clone());
            self.place(&filler)?;
        }
        self.place(&frame)?;
        self.last = Some(frame);
        Ok(())
    }

    /// Writes the last sheet and the index; `count` is how many frames the video has (the end is filled like any
    /// other moment that gave none).
    pub fn finish(mut self, count: usize) -> Result<Index, String> {
        let Some(last) = self.last.clone() else { return Err("no frame was made".into()) };
        while self.placed < count {
            self.place(&last)?;
        }
        self.flush()?;
        let (width, height) = self.tile.ok_or("no frame was made")?;
        let index = Index { every: self.every, width, height, columns: COLUMNS, rows: ROWS, count: self.placed, sheets: self.sheets, far: self.far.clone() };
        let json = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("index.json"), &json).map_err(|e| e.to_string())?;
        self.bytes += json.len() as u64;
        Ok(index)
    }
}

/// What the window is told about a video's frames: where they are (`scrub/<key>/<sheet>` at the pictures' address)
/// and how they are laid out.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Ready {
    pub key: String,
    #[serde(flatten)]
    pub index: Index,
}

#[derive(Default)]
pub struct Scrub {
    /// The video whose frames are wanted now, and its key: the one that plays. A later one takes its place.
    wanted: Mutex<Option<(String, String)>>,
    /// The key of the video whose frames are being made now.
    making: Mutex<Option<String>>,
    wake: Condvar,
    started: AtomicBool,
}

impl Scrub {
    /// Asks for a video's frames. Asking again for the one being made changes nothing (it would start it over);
    /// any other takes the place of the one that waited, and stops the run in hand.
    fn ask(&self, path: String, key: String) {
        let mut wanted = self.wanted.lock().unwrap();
        if self.making.lock().unwrap().as_deref() != Some(key.as_str()) {
            *wanted = Some((path, key));
        }
    }

    /// The next video to make, if one is asked for: it is the one being made from now on.
    fn take(&self, wanted: &mut Option<(String, String)>) -> Option<(String, String)> {
        let next = wanted.take()?;
        *self.making.lock().unwrap() = Some(next.1.clone());
        Some(next)
    }
}

fn root(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("scrub")
}

fn is_key(text: &str) -> bool {
    text.len() == 32 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// A video's key: its path, size and date. Nothing for what is not a file that can be read.
pub fn key_of(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut h = blake3::Hasher::new();
    h.update(path.as_bytes());
    h.update(&meta.len().to_le_bytes());
    h.update(&modified.to_le_bytes());
    Some(h.finalize().to_hex()[..32].to_string())
}

/// What is kept for a key: its frames, the note that it gave none (`Some(None)`), or nothing yet.
fn kept(root: &Path, key: &str) -> Option<Option<Index>> {
    let index: Index = serde_json::from_slice(&std::fs::read(root.join(key).join("index.json")).ok()?).ok()?;
    Some((index.count > 0).then_some(index))
}

/// Notes that a key's frames were just used: they are the last to go.
fn touch(root: &Path, key: &str) {
    let _ = std::fs::write(root.join(key).join("used"), b"");
}

/// A sheet's bytes, by what the window asks at the pictures' address after `scrub/`: "<key>/<sheet>".
pub fn read(app: &AppHandle, asked: &str) -> Option<(Vec<u8>, &'static str)> {
    sheet(&root(app), asked)
}

fn sheet(root: &Path, asked: &str) -> Option<(Vec<u8>, &'static str)> {
    let (key, sheet) = asked.split_once('/')?;
    let sheet: usize = sheet.parse().ok()?;
    if !is_key(key) {
        return None;
    }
    std::fs::read(root.join(key).join(format!("{sheet}.jpg"))).ok().map(|b| (b, "image/jpeg"))
}

/// Keeps the folder under `cap` bytes: the keys used longest ago go, never `keep`. Half-made ones go too. How many went.
fn trim(root: &Path, cap: u64, keep: &str) -> usize {
    let mut held = vec![];
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().to_string());
        if !path.is_dir() {
            continue;
        }
        if !is_key(&name) {
            let _ = std::fs::remove_dir_all(&path);
            continue;
        }
        let bytes: u64 = std::fs::read_dir(&path).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum();
        let used = ["used", "index.json"].iter().find_map(|f| std::fs::metadata(path.join(f)).and_then(|m| m.modified()).ok());
        held.push((used, bytes, name, path));
    }
    let mut total: u64 = held.iter().map(|h| h.1).sum();
    held.sort_by_key(|h| h.0);
    let mut gone = 0;
    for (_, bytes, name, path) in held {
        if total <= cap {
            break;
        }
        if name != keep && std::fs::remove_dir_all(&path).is_ok() {
            total -= bytes;
            gone += 1;
        }
    }
    gone
}

/// Drops every video's frames (Settings → Clear cache): they are made again for what is played.
pub fn clear(app: &AppHandle) {
    *app.state::<Scrub>().wanted.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(root(app));
}

/// The frames of the video that plays, when they are there. When they are not, they are made behind everything else
/// and `scrub://ready` says so with the video's path; a video that has none to give (too short, no picture, a
/// stream that can't be sought) is asked once.
#[tauri::command]
pub fn scrub_want(app: AppHandle, path: String) -> Result<Option<Ready>, String> {
    if !cfg!(windows) {
        return Ok(None);
    }
    let Some(key) = key_of(&path) else { return Ok(None) };
    let root = root(&app);
    match kept(&root, &key) {
        Some(Some(index)) => {
            touch(&root, &key);
            return Ok(Some(Ready { key, index }));
        }
        Some(None) => return Ok(None),
        None => {}
    }
    let state = app.state::<Scrub>();
    state.ask(path, key);
    if !state.started.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::Builder::new().name("scrub".into()).spawn(move || worker(app)).ok();
    }
    state.wake.notify_one();
    Ok(None)
}

#[cfg(not(windows))]
fn worker(_app: AppHandle) {}

#[cfg(windows)]
fn worker(app: AppHandle) {
    use crate::engine::mpv::Mpv;
    let root = root(&app);
    let tmp = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("scrub-tmp");
    let state = app.state::<Scrub>();
    let mut engine: Option<Mpv> = None;
    loop {
        let (path, key) = {
            let mut wanted = state.wanted.lock().unwrap();
            loop {
                if let Some(next) = state.take(&mut wanted) {
                    break next;
                }
                let (w, timeout) = state.wake.wait_timeout(wanted, Duration::from_secs(20)).unwrap();
                wanted = w;
                // Nothing asked for a while: the engine is let go.
                if timeout.timed_out() && wanted.is_none() {
                    if let Some(e) = engine.take() {
                        e.close();
                    }
                }
            }
        };
        let _ = std::fs::create_dir_all(&tmp);
        let _ = std::fs::create_dir_all(&root);
        if engine.is_none() {
            engine = crate::engine::strip_engine(&app, &tmp).ok();
        }
        // No engine (the DLL isn't there): nothing can be made this session.
        let Some(mpv) = engine.as_ref() else {
            *state.making.lock().unwrap() = None;
            continue;
        };
        // Another video started: this one's frames wait for the next time it plays.
        let go_on = || state.wanted.lock().unwrap().is_none();
        // The playing video's frames are wanted now: what can wait (other videos' pictures) lets them pass.
        let lanes = app.state::<crate::work::Scheduler>();
        let lane = lanes.take("scrub", crate::work::Urgency::Now, crate::work::disk::place_of(&path).as_ref());
        let made = make(mpv, &tmp, &root, &path, &key, EVERY, go_on);
        drop(lane);
        *state.making.lock().unwrap() = None;
        if made == Made::Frames {
            trim(&root, CAP_MB * 1024 * 1024, &key);
            let _ = app.emit("scrub://ready", &path);
        }
    }
}

#[derive(Debug, PartialEq)]
enum Made {
    Frames,
    /// The video has none to give; a note says so, and it is not asked again.
    Nothing,
    /// Stopped for another video, or the file could not be opened: it may be asked again.
    Stopped,
}

/// Whether a video's frames are worth showing: not when it is too short (`count` moments), when under half of its
/// moments gave a frame (`made`), or when most of the frames are far before their moment (`far`: few key frames).
fn of_use(count: usize, made: usize, far: usize) -> bool {
    count >= FEWEST && made * 2 >= count && far * 2 <= made
}

/// One run of the engine over a video, a frame every `every` seconds: packed in `<root>/<key>/`, written beside it
/// first and moved there whole, so the window never meets half a set.
#[cfg(windows)]
fn make(mpv: &crate::engine::mpv::Mpv, tmp: &Path, root: &Path, path: &str, key: &str, every: f64, go_on: impl Fn() -> bool) -> Made {
    let part = root.join(format!("{key}.part"));
    let _ = std::fs::remove_dir_all(&part);
    if std::fs::create_dir_all(&part).is_err() {
        return Made::Stopped;
    }
    let mut packer = Packer::new(&part, every);
    let (mut made, mut far, mut stopped) = (0usize, 0usize, false);
    let run = mpv.strip(path, every, tmp, |index, count, picture, late| {
        if count < FEWEST {
            return false;
        }
        if !go_on() {
            stopped = true;
            return false;
        }
        if packer.add(index, picture).is_ok() {
            made += 1;
            if late > FAR {
                far += 1;
                packer.far(index);
            }
        }
        true
    });
    let outcome = match run {
        Err(_) => Made::Stopped,
        Ok(_) if stopped => Made::Stopped,
        Ok(count) if !of_use(count, made, far) => Made::Nothing,
        Ok(count) => match packer.finish(count) {
            Ok(_) => Made::Frames,
            Err(_) => Made::Stopped,
        },
    };
    let place = root.join(key);
    let _ = std::fs::remove_dir_all(&place);
    match outcome {
        Made::Frames => {
            if std::fs::rename(&part, &place).is_err() {
                let _ = std::fs::remove_dir_all(&part);
                return Made::Stopped;
            }
            touch(root, key);
        }
        Made::Nothing => {
            let _ = std::fs::remove_dir_all(&part);
            let none = Index { every, width: 0, height: 0, columns: COLUMNS, rows: ROWS, count: 0, sheets: 0, far: Vec::new() };
            if std::fs::create_dir_all(&place).is_ok() {
                let _ = std::fs::write(place.join("index.json"), serde_json::to_vec(&none).unwrap_or_default());
            }
        }
        Made::Stopped => {
            let _ = std::fs::remove_dir_all(&part);
        }
    }
    outcome
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::engine::mpv::{Mpv, Output};
    use std::time::Instant;

    fn dll() -> Option<PathBuf> {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        dll.is_file().then_some(dll)
    }

    fn corpus() -> Option<PathBuf> {
        let dir = std::env::var("PASTEL_CORPUS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../corpus")));
        dir.is_dir().then_some(dir)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pmp-scrub-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One run of the engine over a file: its frames packed into `out`. The index, how many frames the engine wrote,
    /// what the sheets weigh, and how many seconds before its moment each frame is.
    fn pack(m: &Mpv, tmp: &Path, file: &Path, every: f64, out: &Path) -> Result<(Index, usize, u64, Vec<f64>), String> {
        let mut packer = Packer::new(out, every);
        let (mut made, mut failure, mut lates) = (0usize, None, Vec::new());
        let count = m.strip(&file.to_string_lossy(), every, tmp, |index, _, picture, late| match packer.add(index, picture) {
            Ok(()) => {
                made += 1;
                lates.push(late);
                true
            }
            Err(e) => {
                failure = Some(e);
                false
            }
        })?;
        if let Some(e) = failure {
            return Err(e);
        }
        let index = packer.finish(count)?;
        let bytes = std::fs::read_dir(out).unwrap().flatten().map(|e| e.metadata().map(|m| m.len()).unwrap_or(0)).sum();
        Ok((index, made, bytes, lates))
    }

    /// Every kind of video in the corpus gives its frames in one run: one per second here (they are ten seconds
    /// long), packed in one sheet that says what it holds.
    #[test]
    fn a_videos_small_frames_are_made_in_one_run_and_packed_in_sheets() {
        let (Some(dll), Some(corpus)) = (dll(), corpus()) else {
            eprintln!("skipped: no libmpv-2.dll in lib/, or no corpus");
            return;
        };
        let tmp = scratch("tmp");
        let m = Mpv::new(&dll, Output::Strip(&tmp, WIDTH)).expect("the engine starts with small pictures as its output");
        let mut report = vec![];
        for name in ["h264.mp4", "hevc.mp4", "h264-10bit.mkv", "hevc-10bit.mkv", "av1.mkv", "vp9.webm", "mpeg4.avi", "h264.ts", "portrait.mp4"] {
            let file = corpus.join("video").join(name);
            if !file.is_file() {
                continue;
            }
            let out = scratch("out");
            let began = Instant::now();
            let (index, made, bytes, lates) = pack(&m, &tmp, &file, 1.0, &out).unwrap_or_else(|e| panic!("{name}: {e}"));
            // Each frame is the key frame at or before its moment: never after it, and the first is the start.
            assert!(lates.first() == Some(&0.0) && lates.iter().all(|l| (0.0..=10.0).contains(l)), "{name}: {lates:?}");
            report.push(format!("{name}: {} frames ({made} made), {}x{}, {bytes} bytes, {} ms", index.count, index.width, index.height, began.elapsed().as_millis()));
            assert!((10..=11).contains(&index.count), "{name}: a frame for each second: {index:?}");
            assert!(made >= 1, "{name}: the engine wrote frames");
            assert_eq!(index.sheets, 1, "{name}");
            // The longer side is the size asked for, whichever it is (a pixel more or less, for the video's shape).
            let (long, short) = if name == "portrait.mp4" { (index.height, index.width) } else { (index.width, index.height) };
            assert!(long.abs_diff(WIDTH) <= 2 && short < WIDTH && short > WIDTH / 3, "{name}: {index:?}");
            assert_eq!(index.every, 1.0);
            // The sheet is as wide as its columns and as tall as the rows it uses.
            let (w, h) = image::image_dimensions(out.join("0.jpg")).expect("the sheet can be read");
            assert_eq!((w, h), (COLUMNS * index.width, (index.count as u32).div_ceil(COLUMNS) * index.height), "{name}");
            let read: Index = serde_json::from_slice(&std::fs::read(out.join("index.json")).unwrap()).unwrap();
            assert_eq!(read, index);
            std::fs::remove_dir_all(out).ok();
        }
        eprintln!("{}", report.join("\n"));
        assert!(!report.is_empty(), "the corpus has videos");
        m.close();
        std::fs::remove_dir_all(tmp).ok();
    }

    /// Moments that gave no frame show the one before, the end included, and a second sheet starts after a hundred.
    #[test]
    fn moments_without_a_frame_borrow_the_one_before() {
        let dir = scratch("gaps");
        let picture = |shade: u8| {
            let file = dir.join(format!("in-{shade}.jpg"));
            let img = RgbImage::from_pixel(24, 14, image::Rgb([shade, shade, shade]));
            std::fs::write(&file, crate::art::jpeg(&DynamicImage::ImageRgb8(img), 95).unwrap()).unwrap();
            file
        };
        let mut packer = Packer::new(&dir, EVERY);
        packer.add(0, &picture(20)).unwrap();
        packer.add(3, &picture(200)).unwrap();
        let index = packer.finish(104).unwrap();
        assert_eq!((index.count, index.sheets, index.width, index.height), (104, 2, 24, 14));
        let first = image::open(dir.join("0.jpg")).unwrap().to_rgb8();
        assert_eq!(first.dimensions(), (240, 140));
        let shade = |img: &RgbImage, tile: u32| img.get_pixel((tile % 10) * 24 + 12, (tile / 10) * 14 + 7)[0];
        assert!(shade(&first, 0) < 40 && shade(&first, 1) < 40 && shade(&first, 2) < 40, "the gap shows the frame before it");
        assert!(shade(&first, 3) > 180 && shade(&first, 99) > 180);
        let second = image::open(dir.join("1.jpg")).unwrap().to_rgb8();
        assert_eq!(second.dimensions(), (240, 14), "the last sheet is cut to its rows");
        assert!(shade(&second, 3) > 180);
        std::fs::remove_dir_all(dir).ok();
    }

    /// A video's frames are kept under its key, whole, and found again; one that is too short for any, one whose
    /// moments can't be sought and one that was stopped for another keep none, and only the first two say so.
    #[test]
    fn frames_are_kept_under_the_videos_key_or_a_note_that_it_has_none() {
        let (Some(dll), Some(corpus)) = (dll(), corpus()) else {
            eprintln!("skipped: no libmpv-2.dll in lib/, or no corpus");
            return;
        };
        let (tmp, root) = (scratch("keep-tmp"), scratch("keep"));
        let m = Mpv::new(&dll, Output::Strip(&tmp, WIDTH)).unwrap();
        let film = corpus.join("video").join("h264.mp4");
        let path = film.to_string_lossy().to_string();
        let key = key_of(&path).expect("a file has a key");
        assert!(is_key(&key) && key_of(&path).as_deref() == Some(&key), "the same file, the same key");
        assert_eq!(key_of(&corpus.join("video").join("not-there.mp4").to_string_lossy()), None);
        assert_eq!(kept(&root, &key), None);

        // Stopped for another video: nothing is kept, and it may be asked again.
        assert_eq!(make(&m, &tmp, &root, &path, &key, 1.0, || false), Made::Stopped);
        assert_eq!(kept(&root, &key), None);

        // A frame a second, as a long film has one every ten.
        assert_eq!(make(&m, &tmp, &root, &path, &key, 1.0, || true), Made::Frames);
        let index = kept(&root, &key).flatten().expect("the frames are kept");
        assert_eq!((index.count, index.sheets, index.every), (10, 1, 1.0));
        assert!(root.join(&key).join("used").is_file() && !root.join(format!("{key}.part")).exists());
        let (bytes, mime) = sheet(&root, &format!("{key}/0")).expect("the sheet is read by its key and number");
        assert_eq!(mime, "image/jpeg");
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), COLUMNS * index.width);
        for asked in [format!("{key}/1"), format!("{key}/../{key}/0"), format!("../{key}/0"), "nokey/0".to_string(), format!("{key}/index.json"), key.clone()] {
            assert!(sheet(&root, &asked).is_none(), "{asked}");
        }

        // At the real pace this video is ten seconds long: one frame, too few. The note takes the frames' place.
        assert_eq!(make(&m, &tmp, &root, &path, &key, EVERY, || true), Made::Nothing);
        assert_eq!(kept(&root, &key), Some(None));
        assert!(!root.join(&key).join("0.jpg").exists());

        // A stream with one key frame gives its first frame and no other: of no use.
        let stream = corpus.join("video").join("h264.ts");
        if stream.is_file() {
            let (path, key) = (stream.to_string_lossy().to_string(), key_of(&stream.to_string_lossy()).unwrap());
            assert_eq!(make(&m, &tmp, &root, &path, &key, 1.0, || true), Made::Nothing);
            assert_eq!(kept(&root, &key), Some(None));
        }
        m.close();
        std::fs::remove_dir_all(tmp).ok();
        std::fs::remove_dir_all(root).ok();
    }

    /// Asking again for the video whose frames are being made leaves the run alone; another video stops it.
    #[test]
    fn asking_again_for_the_video_being_made_does_not_start_it_over() {
        let state = Scrub::default();
        state.ask("a.mkv".into(), "ka".into());
        let taken = { let mut wanted = state.wanted.lock().unwrap(); state.take(&mut wanted) };
        assert_eq!(taken, Some(("a.mkv".to_string(), "ka".to_string())));
        // The run goes on while nothing else is wanted.
        state.ask("a.mkv".into(), "ka".into());
        assert!(state.wanted.lock().unwrap().is_none());
        state.ask("b.mkv".into(), "kb".into());
        assert_eq!(state.wanted.lock().unwrap().as_ref().map(|w| w.1.as_str()), Some("kb"));
        // Once it is made (or stopped), it can be asked for like any other.
        *state.making.lock().unwrap() = None;
        state.ask("a.mkv".into(), "ka".into());
        assert_eq!(state.wanted.lock().unwrap().as_ref().map(|w| w.1.as_str()), Some("ka"));
    }

    /// A video is given frames only when they would say the right thing, and the index names the moments whose
    /// frame does not.
    #[test]
    fn frames_are_shown_only_when_most_are_of_their_moment() {
        let dir = scratch("far");
        let picture = dir.join("f.jpg");
        image::RgbImage::from_pixel(24, 14, image::Rgb([9, 9, 9])).save(&picture).unwrap();
        let mut packer = Packer::new(&dir, EVERY);
        for i in 0..8 {
            packer.add(i, &picture).unwrap();
            if i == 3 || i == 4 {
                packer.far(i);
            }
        }
        let index = packer.finish(8).unwrap();
        assert_eq!(index.far, vec![3, 4]);
        let written: Index = serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(written, index);
        // An index written without the list (every frame of its moment) reads as an empty one.
        let plain: Index = serde_json::from_str(r#"{"every":10.0,"width":24,"height":14,"columns":10,"rows":10,"count":8,"sheets":1}"#).unwrap();
        assert!(plain.far.is_empty());
        std::fs::remove_dir_all(dir).ok();

        // (moments, frames made, frames far before their moment)
        assert!(of_use(720, 720, 0));
        assert!(of_use(720, 700, 350), "half of them far off is the limit");
        assert!(!of_use(720, 700, 351), "few key frames: most frames are of another moment");
        assert!(!of_use(720, 359, 0), "under half the moments gave a frame");
        assert!(!of_use(5, 5, 0), "under a minute");
        assert!(of_use(6, 6, 0));
    }

    /// Over its limit the folder loses the videos played longest ago, never the one just made; what was left half
    /// made goes at once.
    #[test]
    fn over_the_limit_the_frames_used_longest_ago_go() {
        let root = scratch("trim");
        let key = |c: char| c.to_string().repeat(32);
        for (c, at) in [('a', 300u64), ('b', 100), ('c', 200), ('d', 50)] {
            let dir = root.join(key(c));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("0.jpg"), vec![0u8; 1000]).unwrap();
            std::fs::write(dir.join("index.json"), b"{}").unwrap();
            let used = std::fs::File::create(dir.join("used")).unwrap();
            used.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + at)).unwrap();
        }
        std::fs::create_dir_all(root.join(format!("{}.part", key('e')))).unwrap();
        let there = |c: char| root.join(key(c)).is_dir();
        // Room for all four: only the half-made one goes.
        assert_eq!(trim(&root, 10_000, &key('d')), 0);
        assert!(!root.join(format!("{}.part", key('e'))).exists() && ['a', 'b', 'c', 'd'].into_iter().all(there));
        // Room for two: the oldest would be d, which is the one just made, so b and c go.
        assert_eq!(trim(&root, 2_100, &key('d')), 2);
        assert!(there('a') && there('d') && !there('b') && !there('c'));
        std::fs::remove_dir_all(root).ok();
    }

    /// The measurement that decides whether timeline thumbnails are built (Plan 6, Round E): long films, named in
    /// `PASTEL_SCRUB_FILMS` (paths, one per line or separated by `|`). For each: one run of the engine against a
    /// run per frame as `Mpv::frame` does today (a sample of them, the rest reckoned), and what the sheets weigh.
    /// `cargo test --release scrub::tests::measure -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measure() {
        let Some(dll) = dll() else { return };
        let films: Vec<PathBuf> = std::env::var("PASTEL_SCRUB_FILMS").unwrap_or_default().split(['|', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from).collect();
        let tmp = scratch("measure-tmp");
        let one = scratch("measure-one");
        let strip = Mpv::new(&dll, Output::Strip(&tmp, WIDTH)).unwrap();
        let single = Mpv::new(&dll, Output::Images(&one)).unwrap();
        println!("file | length | frames (made) | one run | per frame | a run per frame (reckoned from 12) | sheets | bytes | frames before their moment: on average, at worst, over 20 s");
        for film in films {
            let name = film.file_name().unwrap().to_string_lossy().chars().take(40).collect::<String>();
            let out = scratch("measure-out");
            let began = Instant::now();
            let made = pack(&strip, &tmp, &film, EVERY, &out);
            let took = began.elapsed();
            let (index, made, bytes, lates) = match made {
                Ok(m) => m,
                Err(e) => {
                    println!("{name} | failed: {e}");
                    continue;
                }
            };
            let began = Instant::now();
            let mut singles = 0;
            for i in 0..12u8 {
                if single.frame(&film.to_string_lossy(), 4 + i * 8, &one).is_ok() {
                    singles += 1;
                }
            }
            let per_single = began.elapsed().as_secs_f64() / 12.0;
            println!(
                "{name} | {:.0} min | {} ({made}) | {:.1} s | {:.0} ms | {:.0} s ({singles}/12 gave a frame) | {} | {:.2} MB | {:.1} s, {:.1} s, {}",
                index.count as f64 * EVERY / 60.0,
                index.count,
                took.as_secs_f64(),
                took.as_secs_f64() * 1000.0 / index.count as f64,
                per_single * index.count as f64,
                index.sheets,
                bytes as f64 / 1_048_576.0,
                lates.iter().sum::<f64>() / lates.len().max(1) as f64,
                lates.iter().cloned().fold(0.0, f64::max),
                lates.iter().filter(|l| **l > FAR).count()
            );
            std::fs::remove_dir_all(out).ok();
        }
        strip.close();
        single.close();
        std::fs::remove_dir_all(tmp).ok();
        std::fs::remove_dir_all(one).ok();
    }
}
