//! What is in every video file (picture, HDR, audio, subtitles), read once in the background and kept (`file_tech`), so
//! titles can say it and be found by it. One file at a time, behind everything else (`work.rs`: held back while a
//! video plays).

use crate::db::Db;
use crate::details::{self, Details};
use crate::library;
use rusqlite::{params, Connection};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Raised when more is read of a file: every file is read again.
const VERSION: i64 = 1;
const ANNOUNCE_EVERY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Tech {
    running: AtomicBool,
}

/// How many channels a layout has, roughly: "5.1" before "stereo".
fn many(layout: &str) -> u32 {
    let name = layout.split('(').next().unwrap_or(layout);
    match name {
        "mono" => 1,
        "stereo" | "downmix" => 2,
        "quad" => 4,
        n => n.split('.').filter_map(|p| p.parse::<u32>().ok()).sum(),
    }
}

/// A layout as people know it ("5.1(side)" is 5.1); nothing for stereo and less, which is nothing to name.
pub fn surround(d: &Details) -> Option<String> {
    let most = d.streams.iter().filter(|s| s.kind == "audio").filter_map(|s| s.channels.as_deref()).max_by_key(|c| many(c))?;
    (many(most) > 4).then(|| most.split('(').next().unwrap_or(most).to_string()).map(|c| if c == "6" { "5.1".into() } else if c == "8" { "7.1".into() } else { c })
}

fn languages(d: &Details, kind: &str) -> Option<String> {
    let mut out: Vec<&str> = vec![];
    for l in d.streams.iter().filter(|s| s.kind == kind).filter_map(|s| s.language.as_deref()) {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    (!out.is_empty()).then(|| out.join(","))
}

/// Keeps what was read of a file; one that could not be read is kept as such, and not tried again until it changes.
pub fn keep(conn: &Connection, file_id: i64, mtime: i64, d: &Details) -> rusqlite::Result<()> {
    let read = !d.streams.is_empty();
    conn.execute(
        "INSERT OR REPLACE INTO file_tech(file_id, mtime, version, hdr, channels, codec, audio, subtitles, json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            file_id,
            mtime,
            VERSION,
            d.hdr,
            surround(d),
            d.streams.iter().find(|s| s.kind == "video").and_then(|s| s.codec.clone()),
            languages(d, "audio"),
            languages(d, "sub"),
            read.then(|| serde_json::to_string(d).ok()).flatten()
        ],
    )
    .map(|_| ())
}

/// A video to read: its file, path and when it was changed.
pub fn next(conn: &Connection) -> Option<(i64, String, i64)> {
    conn.query_row(
        "SELECT f.id, f.path, f.mtime FROM videos v JOIN files f ON f.id = v.file_id LEFT JOIN file_tech k ON k.file_id = f.id
         WHERE f.missing = 0 AND f.removed_at IS NULL AND (k.file_id IS NULL OR k.mtime <> f.mtime OR k.version < ?1) ORDER BY f.id DESC LIMIT 1",
        [VERSION],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .ok()
}

/// Called with each library the pages are given: what was not read yet is, behind everything else.
pub fn after_library(app: &AppHandle) {
    if !cfg!(windows) || app.state::<Tech>().running.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("tech".into())
        .spawn(move || {
            work(&app);
            app.state::<Tech>().running.store(false, Ordering::SeqCst);
        })
        .ok();
}

#[cfg(not(windows))]
fn work(_app: &AppHandle) {}

#[cfg(windows)]
fn work(app: &AppHandle) {
    // The page that is opening, and its pictures, come first.
    std::thread::sleep(Duration::from_secs(15));
    let Ok(conn) = app.state::<Db>().another() else { return };
    if next(&conn).is_none() {
        return;
    }
    let Ok(mpv) = crate::engine::reading_engine(app) else { return };
    let (mut read, mut announced) = (0usize, Instant::now());
    let lanes = app.state::<crate::work::Scheduler>();
    while let Some((id, path, mtime)) = next(&conn) {
        // Behind everything else, held back while a video plays, one reader on a spinning disk.
        let place = crate::work::disk::place_of(&path);
        let _lane = lanes.take("tech", crate::work::Urgency::Later, place.as_ref());
        let mut d = Details::default();
        // A drive that is not connected: its files are read another time.
        if !std::path::Path::new(&path).is_file() {
            break;
        }
        details::read(&mpv, &path, &mut d);
        if keep(&conn, id, mtime, &d).is_err() {
            break;
        }
        read += 1;
        if announced.elapsed() > ANNOUNCE_EVERY {
            announce(app);
            (read, announced) = (0, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    mpv.close();
    if read > 0 {
        announce(app);
    }
}

fn announce(app: &AppHandle) {
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details::Stream;

    fn audio(channels: &str, language: Option<&str>) -> Stream {
        Stream { kind: "audio".into(), channels: Some(channels.into()), language: language.map(Into::into), ..Default::default() }
    }

    #[test]
    fn the_most_channels_are_named_as_people_know_them() {
        let of = |list: &[&str]| surround(&Details { streams: list.iter().map(|c| audio(c, None)).collect(), ..Default::default() });
        assert_eq!(of(&["stereo", "5.1(side)"]).as_deref(), Some("5.1"));
        assert_eq!(of(&["5.1", "7.1"]).as_deref(), Some("7.1"));
        assert_eq!(of(&["6"]).as_deref(), Some("5.1"));
        assert_eq!(of(&["stereo"]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn a_file_is_read_once_until_it_changes() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 10, 'video', 1, 1), (2, 'b', 1, 10, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title) VALUES (1, 'movie', 'a'), (2, 'movie', 'b');",
        )
        .unwrap();
        assert_eq!(next(&conn).map(|n| n.0), Some(2), "the newest first");
        keep(&conn, 2, 10, &Details { hdr: Some("HDR10".into()), streams: vec![audio("5.1", Some("eng")), audio("stereo", Some("jpn")), audio("stereo", Some("eng"))], ..Default::default() }).unwrap();
        // One that can't be read is not tried over and over
        keep(&conn, 1, 10, &Details::default()).unwrap();
        assert_eq!(next(&conn), None);
        let (audio, json): (String, Option<String>) = conn.query_row("SELECT audio, (SELECT json FROM file_tech WHERE file_id = 1) FROM file_tech WHERE file_id = 2", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((audio.as_str(), json), ("eng,jpn", None));
        let (lib, _) = library::from_db(&conn).unwrap();
        let of = lib.movies.iter().find(|m| m.id == "v2").unwrap();
        assert_eq!((of.hdr.as_deref(), of.channels.as_deref()), (Some("HDR10"), Some("5.1")));
        conn.execute("UPDATE files SET mtime = 20 WHERE id = 1", []).unwrap();
        assert_eq!(next(&conn).map(|n| n.0), Some(1));
    }
}
