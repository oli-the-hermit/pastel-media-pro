//! Pictures taken out of the videos themselves: a film's or a series' backdrop when no art gives one, and one
//! picture per episode. A second, windowless engine (`engine::mpv`, `Output::Images`) writes a frame; this module
//! picks the liveliest of a few, makes it small once and keeps it in the image cache as a `frame`.
//!
//! A few files at a time, each on a worker with an engine of its own, as many as `work.rs` has lanes (four engines
//! made a backdrop 2.8 times as fast as one; decoded by the processor: for one frame of a file the graphics card was
//! three to four times slower, its setup costs more than the frame). What a page is showing is asked for first
//! (`frames_want`) and never waits behind the rest; the rest of the library follows, held back while a video
//! plays. Art found later (beside the files, online) takes a frame's place.

use crate::db::{self, Db};
use crate::library::{self, Library};
use image::RgbImage;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// A backdrop's and an episode picture's width in the cache.
const BACKDROP_WIDTH: u32 = 1280;
const STILL_WIDTH: u32 = 780;
/// Where in a video the frames for a backdrop are looked for, in percent; an episode's picture is the middle one.
const MOMENTS: [u8; 3] = [20, 35, 50];
/// While frames are being made, the pages hear of new ones this often at most.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Job {
    /// A film's backdrop.
    Backdrop(i64),
    /// An episode's picture.
    Still(i64),
    /// A series' backdrop, from one of its episodes.
    Show(String, i64),
}

#[derive(Default)]
pub struct Frames {
    queue: Mutex<VecDeque<(Job, bool)>>,
    known: Mutex<HashSet<Job>>,
    wake: Condvar,
    /// How many workers run, each with an engine of its own: as many as the budget has lanes, at most.
    workers: AtomicUsize,
    /// Pictures made since the pages last heard, and the asked ones being made now.
    made: AtomicUsize,
    asked_making: AtomicUsize,
    announced: Mutex<Option<Instant>>,
}

impl Job {
    fn file(&self) -> i64 {
        match self {
            Job::Backdrop(id) | Job::Still(id) | Job::Show(_, id) => *id,
        }
    }
}

/// Puts a job that could not get its lane back where it was: behind what a page asked for, before the rest.
fn put_back(queue: &mut VecDeque<(Job, bool)>, job: Job) {
    let at = queue.iter().take_while(|(_, asked)| *asked).count();
    queue.insert(at, (job, false));
}

fn file_id(video_id: &str) -> Option<i64> {
    video_id.strip_prefix('v')?.parse().ok()
}

/// How lively a frame is: the spread of its brightness, sampled. A frame that is nearly black or nearly white
/// (a fade, a title card) counts for little.
pub fn liveliness(img: &RgbImage) -> f64 {
    let (mut n, mut sum, mut squares) = (0.0f64, 0.0f64, 0.0f64);
    for (i, p) in img.pixels().enumerate() {
        if i % 7 != 0 {
            continue;
        }
        let luma = 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
        n += 1.0;
        sum += luma;
        squares += luma * luma;
    }
    if n == 0.0 {
        return 0.0;
    }
    let mean = sum / n;
    let spread = (squares / n - mean * mean).max(0.0);
    if !(28.0..=235.0).contains(&mean) {
        spread * 0.05
    } else {
        spread
    }
}

/// Keeps a frame in the image cache, made `width` wide at most, and answers its hash.
pub fn store(conn: &Connection, cache: &Path, img: &RgbImage, kind: &str, width: u32) -> Option<String> {
    let rgb = crate::art::at_most(image::DynamicImage::ImageRgb8(img.clone()), width);
    let jpeg = crate::art::jpeg(&rgb, 84)?;
    let mut h = blake3::Hasher::new();
    h.update(kind.as_bytes());
    h.update(&jpeg);
    let hash = h.finalize().to_hex()[..32].to_string();
    let file = cache.join(format!("{hash}.jpg"));
    let size = crate::art::write(cache, &hash, kind, &jpeg, &rgb, "jpg")?;
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'frame')
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at",
        params![hash, kind, file.to_string_lossy(), rgb.width(), rgb.height(), size as i64, db::now()],
    )
    .ok()?;
    Some(hash)
}

/// Gives a video its frame, unless a picture (TMDB's, the person's own) came while the frame was being made.
fn keep_frame(conn: &Connection, column: &str, file_id: i64, hash: &str) -> bool {
    conn.execute(&format!("UPDATE videos SET {column} = ?2 WHERE file_id = ?1 AND {column} IS NULL"), params![file_id, hash]).is_ok_and(|n| n > 0)
}

/// The jobs a library still has for the frame maker: films with no backdrop, episodes with no picture, series with
/// no backdrop. Files that can't be found, or that were asked before, are left out.
fn pending(lib: &Library) -> Vec<Job> {
    let mut jobs = vec![];
    for s in &lib.series {
        let there = |e: &&library::LibVideo| !e.missing;
        if s.backdrop.is_none() && !s.frame_tried {
            // Not from a special, and not from the very first minutes of the first episode alone: the first real one.
            let from = s.episodes.iter().filter(there).find(|e| e.season.unwrap_or(1) > 0).or(s.episodes.iter().find(there));
            if let Some(id) = from.and_then(|e| file_id(&e.id)) {
                jobs.push(Job::Show(s.key.clone(), id));
            }
        }
    }
    // A film's extras are shown with a picture too, and a series'.
    let of_series = lib.series.iter().flat_map(|s| &s.extras);
    for m in lib.movies.iter().flat_map(|m| std::iter::once(m).chain(&m.extras)).chain(of_series).filter(|m| !m.missing && !m.frames_tried && m.backdrop.is_none()) {
        jobs.extend(file_id(&m.id).map(Job::Backdrop));
    }
    for e in lib.series.iter().flat_map(|s| &s.episodes).filter(|e| !e.missing && !e.frames_tried && e.still.is_none()) {
        jobs.extend(file_id(&e.id).map(Job::Still));
    }
    jobs
}

fn push(app: &AppHandle, jobs: Vec<Job>, asked: bool) {
    if jobs.is_empty() {
        return;
    }
    let state = app.state::<Frames>();
    {
        let mut known = state.known.lock().unwrap();
        let mut queue = state.queue.lock().unwrap();
        if asked {
            // What a page shows now goes first, in its own order, even if it was waiting further back.
            for job in jobs.into_iter().rev() {
                queue.retain(|(j, _)| *j != job);
                queue.push_front((job.clone(), true));
                known.insert(job);
            }
        } else {
            for job in jobs {
                if known.insert(job.clone()) {
                    queue.push_back((job, false));
                }
            }
        }
    }
    // As many workers as there are jobs, up to the lanes; read after the jobs are in (a worker that found the queue
    // empty has gone by then, see `worker`).
    let lanes = app.try_state::<crate::work::Scheduler>().map_or(1, |s| s.budget().lanes);
    let waiting = state.queue.lock().unwrap().len();
    while state.workers.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < lanes.min(waiting)).then_some(n + 1)).is_ok() {
        let app = app.clone();
        if std::thread::Builder::new().name("frames".into()).spawn(move || worker(app)).is_err() {
            state.workers.fetch_sub(1, Ordering::SeqCst);
            break;
        }
    }
    state.wake.notify_all();
    // A worker that waits for its lane with a job that can wait gives it up for what a page asked.
    if let Some(s) = app.try_state::<crate::work::Scheduler>() {
        s.nudge();
    }
}

/// Called with each library the pages are given: what it still lacks is queued, behind everything else.
pub fn after_library(app: &AppHandle, lib: &Library) {
    if cfg!(windows) {
        push(app, pending(lib), false);
    }
}

/// Forgets what waits and what was asked this session (the cache was cleared: everything may be asked again).
pub fn forget_queue(app: &AppHandle) {
    let state = app.state::<Frames>();
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
}

/// A page shows these videos now (a film, a series' episodes; `show` is the series' key when its page has no
/// backdrop): their pictures are made first, even ones asked before that gave none.
#[tauri::command]
pub fn frames_want(app: AppHandle, paths: Vec<String>, show: Option<String>) -> Result<(), String> {
    if !cfg!(windows) || paths.is_empty() {
        return Ok(());
    }
    library::ensure_ready(&app)?;
    let mut jobs = vec![];
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        if let Some(key) = show {
            let has: Option<String> = conn.query_row("SELECT backdrop FROM shows WHERE key = ?1 AND backdrop IS NOT NULL LIMIT 1", [&key], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
            let from: Option<i64> = conn.query_row("SELECT id FROM files WHERE path = ?1 AND missing = 0", [&paths[0]], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
            if let (None, Some(id)) = (has, from) {
                jobs.push(Job::Show(key, id));
            }
        }
        for path in &paths {
            let row: Option<(i64, String, Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT f.id, v.kind, v.backdrop, v.still FROM videos v JOIN files f ON f.id = v.file_id WHERE f.path = ?1 AND f.missing = 0",
                    [path],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            match row {
                Some((id, kind, None, _)) if kind == "movie" => jobs.push(Job::Backdrop(id)),
                Some((id, kind, _, None)) if kind != "movie" => jobs.push(Job::Still(id)),
                _ => {}
            }
        }
    }
    push(&app, jobs, true);
    Ok(())
}

/// Tells the pages that pictures were made, if any were since they last heard: the library is read again (the songs'
/// covers are kept). The cache is kept under its limit on the way.
fn announce(app: &AppHandle) {
    let state = app.state::<Frames>();
    if state.made.swap(0, Ordering::SeqCst) == 0 {
        return;
    }
    *state.announced.lock().unwrap() = Some(Instant::now());
    if let Ok(conn) = app.state::<Db>().conn() {
        crate::cache::tidy(&conn, &images_dir(app));
    }
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

fn images_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("images");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(not(windows))]
fn worker(_app: AppHandle) {}

/// One of the workers: takes the next job, waits for a lane (`work.rs`: what a page asked for goes first, the rest
/// waits behind other work and while a video plays), makes it with an engine of its own. After a while with
/// nothing to do it lets its engine go and ends.
#[cfg(windows)]
fn worker(app: AppHandle) {
    use crate::engine::mpv::Mpv;
    use crate::work::{Scheduler, Urgency};
    let state = app.state::<Frames>();
    let lanes = app.state::<Scheduler>();
    let cache = images_dir(&app);
    // A folder per engine: each writes its own pictures.
    let base = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir());
    let tmp = (0..).map(|n| base.join(format!("frames-tmp-{n}"))).find(|d| std::fs::create_dir(d).is_ok()).unwrap_or_else(|| base.join("frames-tmp"));
    let mut engine: Option<Mpv> = None;
    loop {
        let (job, asked) = {
            let mut queue = state.queue.lock().unwrap();
            loop {
                if let Some(next) = queue.pop_front() {
                    break next;
                }
                // Nothing left: the pages hear of what was made (unless an asked one is still being made).
                if state.made.load(Ordering::SeqCst) > 0 && state.asked_making.load(Ordering::SeqCst) == 0 {
                    drop(queue);
                    announce(&app);
                    queue = state.queue.lock().unwrap();
                    continue;
                }
                let (q, timeout) = state.wake.wait_timeout(queue, Duration::from_secs(20)).unwrap();
                queue = q;
                // Idle for a while: the worker ends, under the queue's lock so a job pushed now finds it gone.
                if timeout.timed_out() && queue.is_empty() {
                    state.workers.fetch_sub(1, Ordering::SeqCst);
                    drop(queue);
                    if let Some(e) = engine.take() {
                        e.close();
                    }
                    let _ = std::fs::remove_dir_all(&tmp);
                    return;
                }
            }
        };
        let Ok(Some((path, duration))) = source(&app, job.file()) else {
            mark_tried(&app, &job);
            continue;
        };
        let place = crate::work::disk::place_of(&path);
        let urgency = if asked { Urgency::Now } else { Urgency::Later };
        // A job that can wait is given up for one a page asks for meanwhile, and goes back in the queue.
        let lane = lanes.take_unless("frames", urgency, place.as_ref(), || !asked && state.queue.lock().unwrap().front().is_some_and(|(_, a)| *a));
        let Some(lane) = lane else {
            put_back(&mut state.queue.lock().unwrap(), job);
            continue;
        };
        if asked {
            state.asked_making.fetch_add(1, Ordering::SeqCst);
        }
        if engine.is_none() {
            engine = crate::engine::frame_engine(&app, &tmp).ok();
        }
        let Some(mpv) = engine.as_ref() else {
            // No engine (the DLL isn't there): nothing can be made this session.
            drop(lane);
            state.queue.lock().unwrap().clear();
            if asked {
                state.asked_making.fetch_sub(1, Ordering::SeqCst);
            }
            continue;
        };
        if make(&app, mpv, &tmp, &cache, &job, &path, duration).unwrap_or(false) {
            state.made.fetch_add(1, Ordering::SeqCst);
        }
        drop(lane);
        let asked_left = if asked { state.asked_making.fetch_sub(1, Ordering::SeqCst) - 1 } else { state.asked_making.load(Ordering::SeqCst) };
        // What a page asked for shows as soon as the last of it is made; the rest of the library every so often.
        let more_asked = state.queue.lock().unwrap().front().is_some_and(|(_, a)| *a);
        let due = state.announced.lock().unwrap().is_none_or(|at| at.elapsed() > ANNOUNCE_EVERY);
        if (asked && asked_left == 0 && !more_asked) || due {
            announce(&app);
        }
        // Behind everything else: a breath between files.
        if !asked {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// A video's file and length, if it is still there to be read.
#[cfg(windows)]
fn source(app: &AppHandle, id: i64) -> Result<Option<(String, Option<i64>)>, String> {
    let db = app.state::<Db>();
    let conn = db.conn()?;
    conn.query_row("SELECT f.path, v.duration_ms FROM videos v JOIN files f ON f.id = v.file_id WHERE f.id = ?1 AND f.missing = 0", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(|e| e.to_string())
}

/// Marks a job as asked, with no picture: it is not asked again by itself.
#[cfg(windows)]
fn mark_tried(app: &AppHandle, job: &Job) {
    let db = app.state::<Db>();
    let Ok(conn) = db.conn() else { return };
    match job {
        Job::Show(key, _) => {
            let _ = conn.execute("INSERT OR REPLACE INTO shows(key, source, fetched_at) VALUES (?1, 'frame', ?2)", params![key, db::now()]);
        }
        _ => {
            let _ = conn.execute("UPDATE videos SET frames_tried = 1 WHERE file_id = ?1", [job.file()]);
        }
    }
}

/// The liveliest of the frames at `moments`, read back from the files the engine wrote.
#[cfg(windows)]
fn best_frame(mpv: &crate::engine::mpv::Mpv, tmp: &Path, path: &str, moments: &[u8]) -> Option<RgbImage> {
    let mut best: Option<(f64, RgbImage)> = None;
    for &at in moments {
        let Ok(file) = mpv.frame(path, at, tmp) else { continue };
        let Ok(img) = image::open(&file) else { continue };
        let img = img.to_rgb8();
        let score = liveliness(&img);
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, img));
        }
    }
    best.map(|(_, img)| img)
}

/// Does one job; whether a picture was made. The file is marked as asked either way.
#[cfg(windows)]
fn make(app: &AppHandle, mpv: &crate::engine::mpv::Mpv, tmp: &Path, cache: &Path, job: &Job, path: &str, duration: Option<i64>) -> Result<bool, String> {
    let id = job.file();
    // The engine works without the database held: a frame of a large film takes a moment.
    let img = if Path::new(path).is_file() {
        // A very short video has one moment worth taking.
        let short = duration.is_some_and(|d| d < 60_000);
        match job {
            Job::Still(_) => best_frame(mpv, tmp, &path, &MOMENTS[1..2]),
            _ if short => best_frame(mpv, tmp, &path, &MOMENTS[1..2]),
            _ => best_frame(mpv, tmp, &path, &MOMENTS),
        }
    } else {
        None
    };
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let made = match (job, &img) {
        (Job::Backdrop(_), Some(img)) => store(&conn, cache, img, "backdrop", BACKDROP_WIDTH)
            .is_some_and(|hash| keep_frame(&conn, "backdrop", id, &hash)),
        (Job::Still(_), Some(img)) => store(&conn, cache, img, "still", STILL_WIDTH)
            .is_some_and(|hash| keep_frame(&conn, "still", id, &hash)),
        (Job::Show(key, _), Some(img)) => store(&conn, cache, img, "backdrop", BACKDROP_WIDTH)
            .map(|hash| conn.execute("INSERT OR REPLACE INTO shows(key, source, backdrop, fetched_at) VALUES (?1, 'frame', ?2, ?3)", params![key, hash, db::now()]))
            .is_some(),
        _ => false,
    };
    match job {
        // A series that gave no frame is marked with a row that has no picture, so it is not asked again by itself.
        Job::Show(key, _) if !made => {
            let _ = conn.execute("INSERT OR REPLACE INTO shows(key, source, fetched_at) VALUES (?1, 'frame', ?2)", params![key, db::now()]);
        }
        Job::Show(..) => {}
        _ => {
            let _ = conn.execute("UPDATE videos SET frames_tried = 1 WHERE file_id = ?1", [id]);
        }
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{LibSeries, LibVideo};

    fn flat(value: u8) -> RgbImage {
        RgbImage::from_pixel(64, 36, image::Rgb([value, value, value]))
    }

    #[test]
    fn a_frame_with_something_in_it_beats_a_fade() {
        let mut busy = flat(120);
        for (i, p) in busy.pixels_mut().enumerate() {
            let v = if (i / 5) % 2 == 0 { 40 } else { 210 };
            *p = image::Rgb([v, v, v]);
        }
        let mut dark = flat(4);
        for (i, p) in dark.pixels_mut().enumerate() {
            if i % 3 == 0 {
                *p = image::Rgb([30, 30, 30]);
            }
        }
        assert!(liveliness(&busy) > liveliness(&flat(120)), "a flat frame is the dullest");
        assert!(liveliness(&busy) > liveliness(&dark) * 10.0, "a nearly black frame counts for little");
        assert_eq!(liveliness(&flat(0)), 0.0);
    }

    #[test]
    fn a_frame_is_kept_small_once_and_marked_as_a_frame() {
        let mut conn = Connection::open_in_memory().unwrap();
        db::migrate(&mut conn).unwrap();
        let cache = std::env::temp_dir().join(format!("pmp-frames-store-{}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        let wide = RgbImage::from_fn(1920, 1080, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 90]));
        let hash = store(&conn, &cache, &wide, "backdrop", BACKDROP_WIDTH).unwrap();
        assert_eq!(hash.len(), 32);
        let (w, h, origin): (u32, u32, String) = conn.query_row("SELECT w, h, origin FROM images WHERE hash = ?1", [&hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((w, h, origin.as_str()), (1280, 720, "frame"));
        assert_eq!(image::image_dimensions(cache.join(format!("{hash}.jpg"))).unwrap(), (1280, 720));
        // The same frame again is the same picture
        assert_eq!(store(&conn, &cache, &wide, "backdrop", BACKDROP_WIDTH), Some(hash));
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_frame_never_takes_the_place_of_a_picture_that_came_first() {
        let mut conn = Connection::open_in_memory().unwrap();
        db::migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'D:\\S\\a.mkv', 1, 1, 'video', 1, 1), (2, 'D:\\S\\b.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, still) VALUES (1, 'episode', 'a', 'tmdb'), (2, 'episode', 'b', NULL);",
        )
        .unwrap();
        assert!(!keep_frame(&conn, "still", 1, "frame"));
        assert!(keep_frame(&conn, "still", 2, "frame"));
        let stills: Vec<String> = conn.prepare("SELECT still FROM videos ORDER BY file_id").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
        assert_eq!(stills, ["tmdb", "frame"]);
    }

    #[test]
    fn only_what_lacks_a_picture_and_can_be_found_is_asked() {
        let video = |id: &str, more: LibVideo| LibVideo { id: id.into(), ..more };
        let lib = Library {
            movies: vec![
                video("v1", LibVideo::default()),
                video("v2", LibVideo { backdrop: Some("aa".into()), ..Default::default() }),
                video("v3", LibVideo { missing: true, ..Default::default() }),
                video("v4", LibVideo { frames_tried: true, ..Default::default() }),
            ],
            series: vec![LibSeries {
                id: "s0".into(),
                key: "dark".into(),
                episodes: vec![
                    video("v10", LibVideo { season: Some(0), ..Default::default() }),
                    video("v11", LibVideo { season: Some(1), still: Some("bb".into()), ..Default::default() }),
                    video("v12", LibVideo { season: Some(1), ..Default::default() }),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(pending(&lib), vec![Job::Show("dark".into(), 11), Job::Backdrop(1), Job::Still(10), Job::Still(12)]);
    }
}

/// How fast a film's backdrop is made (Plan 8, Round Q: a change is kept only if these numbers get better).
#[cfg(all(test, windows))]
mod measuring {
    use super::*;
    use crate::engine::mpv::{Mpv, Output};

    /// The processor time this process has used, in milliseconds (all its threads, mpv's included).
    fn cpu_ms() -> f64 {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let zero = || FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut a, mut b, mut kernel, mut user) = (zero(), zero(), zero(), zero());
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) };
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64;
        (ticks(kernel) + ticks(user)) / 10_000.0
    }

    /// Films named in `PASTEL_FRAME_FILMS` (paths separated by `|`), each given a backdrop (three moments) the way
    /// the frame maker does, with mpv's settings in `PASTEL_FRAME_SETUPS` ("label:name=value,name=value;label:…";
    /// as the app has them when not given) and as many engines at once as `PASTEL_FRAME_LANES` says ("1,2,4").
    /// Printed: the time for all of them, per film, and the processor time it took.
    /// `cargo test --release frames::measuring -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measure() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        assert!(dll.is_file(), "no libmpv-2.dll in lib/");
        let films: Vec<String> = std::env::var("PASTEL_FRAME_FILMS").unwrap_or_default().split('|').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
        assert!(!films.is_empty(), "no PASTEL_FRAME_FILMS");
        let setups: Vec<(String, String)> = std::env::var("PASTEL_FRAME_SETUPS")
            .unwrap_or_else(|_| "as it is:".into())
            .split(';')
            .filter_map(|s| s.split_once(':').map(|(l, o)| (l.to_string(), o.to_string())))
            .collect();
        let lanes: Vec<usize> = std::env::var("PASTEL_FRAME_LANES").unwrap_or_else(|_| "1".into()).split(',').filter_map(|n| n.trim().parse().ok()).collect();
        println!("{} films; {} cores", films.len(), std::thread::available_parallelism().map_or(0, |n| n.get()));
        println!("{:<34} {:>5} {:>9} {:>9} {:>10} {:>6}", "setup", "lanes", "all (s)", "per film", "cpu (s)", "made");
        for (label, options) in &setups {
            std::env::set_var("PASTEL_MPV_OPTS", options);
            for &n in &lanes {
                let queue = Mutex::new(films.clone());
                let made = std::sync::atomic::AtomicUsize::new(0);
                let (began, cpu) = (Instant::now(), cpu_ms());
                std::thread::scope(|s| {
                    for lane in 0..n {
                        let (queue, made, dll) = (&queue, &made, &dll);
                        s.spawn(move || {
                            let tmp = std::env::temp_dir().join(format!("pmp-frames-measure-{}-{lane}", std::process::id()));
                            std::fs::create_dir_all(&tmp).unwrap();
                            let m = Mpv::new(dll, Output::Images(&tmp)).expect("the engine starts");
                            loop {
                                // Not in `while let`: the lock would be held for the whole frame.
                                let next = queue.lock().unwrap().pop();
                                let Some(film) = next else { break };
                                if best_frame(&m, &tmp, &film, &MOMENTS).is_some() {
                                    made.fetch_add(1, Ordering::SeqCst);
                                }
                            }
                            m.close();
                            std::fs::remove_dir_all(tmp).ok();
                        });
                    }
                });
                let all = began.elapsed().as_secs_f64();
                println!("{label:<34} {n:>5} {all:>9.2} {:>8.0}ms {:>10.2} {:>3}/{}", all * 1000.0 / films.len() as f64, (cpu_ms() - cpu) / 1000.0, made.load(Ordering::SeqCst), films.len());
            }
        }
    }
}
