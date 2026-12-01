//! What is in a video file: its streams as the engine reads them, for a title page's Details. Read when it is asked
//! for, by an engine of its own that shows and plays nothing; the player's is untouched.

use crate::db::Db;
use crate::library;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Stream {
    /// "video", "audio" or "sub".
    pub kind: String,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    /// "5.1", "stereo".
    pub channels: Option<String>,
    /// A subtitle in a file of its own beside the video.
    pub external: bool,
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub file_name: String,
    pub folder: String,
    pub size: u64,
    /// Seconds since 1970, when the file was last changed.
    pub changed_at: i64,
    pub added_at: i64,
    /// Read from the file; absent when it could not be opened.
    pub container: Option<String>,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// "HDR10", "HLG"; nothing for a standard picture.
    pub hdr: Option<String>,
    pub chapters: u32,
    pub streams: Vec<Stream>,
}

/// What mpv calls a transfer curve, as people know it.
fn hdr(gamma: Option<&str>) -> Option<String> {
    match gamma {
        Some("pq") => Some("HDR10".into()),
        Some("hlg") => Some("HLG".into()),
        _ => None,
    }
}

/// Reads a file's streams. `get` answers mpv's properties.
fn streams(get: impl Fn(&str) -> Option<String>) -> Vec<Stream> {
    let count: usize = get("track-list/count").and_then(|n| n.parse().ok()).unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let of = |name: &str| get(&format!("track-list/{i}/{name}")).filter(|v| !v.is_empty());
            // A cover picture is not a stream of the film.
            if of("albumart").as_deref() == Some("yes") {
                return None;
            }
            Some(Stream {
                kind: of("type")?,
                codec: of("codec"),
                language: of("lang").filter(|l| l != "und"),
                title: of("title"),
                channels: of("demux-channels").filter(|c| c != "unknown").or_else(|| of("demux-channel-count")),
                external: of("external").as_deref() == Some("yes"),
            })
        })
        .collect()
}

#[cfg(windows)]
pub fn read(mpv: &crate::engine::mpv::Mpv, path: &str, details: &mut Details) {
    use std::time::{Duration, Instant};
    mpv.set("hwdec", "no");
    if mpv.load(path, None, true) < 0 {
        return;
    }
    // The streams are known once the file is open; its picture's properties once its first frame is.
    // (A file that can't be opened leaves the engine idle.)
    let started = Instant::now();
    // The engine writes paths its own way (slashes, the long-path prefix): the file's name is what stays.
    let name = std::path::Path::new(path).file_name();
    let mine = || mpv.get("path").is_some_and(|p| std::path::Path::new(&p).file_name() == name);
    while started.elapsed() < Duration::from_secs(8) {
        if started.elapsed() > Duration::from_millis(400) && mpv.get("idle-active").as_deref() == Some("yes") {
            return;
        }
        let open = mine() && mpv.get("track-list/count").is_some_and(|n| n != "0") && mpv.get("duration").is_some();
        let picture = mpv.get("video-params/w").is_some();
        if open && (picture || mpv.get("vid").as_deref() == Some("no")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if !mine() {
        return;
    }
    let number = |name: &str| mpv.get(name).and_then(|v| v.parse::<f64>().ok());
    details.streams = streams(|name| mpv.get(name));
    details.container = mpv.get("file-format").filter(|f| !f.is_empty());
    details.duration = number("duration");
    details.width = number("video-params/w").map(|n| n as u32);
    details.height = number("video-params/h").map(|n| n as u32);
    details.fps = number("container-fps");
    details.hdr = hdr(mpv.get("video-params/gamma").as_deref());
    details.chapters = number("chapters").unwrap_or(0.0) as u32;
    mpv.cmd(&["stop"]);
}

/// A library video's file: its name, where it is, and what is in it.
#[tauri::command]
pub async fn video_details(app: AppHandle, path: String) -> Result<Details, String> {
    library::ensure_ready(&app)?;
    let added_at: i64 = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let id = library::video_id(&conn, &path)?;
        conn.query_row("SELECT added_at FROM files WHERE id = ?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?
    };
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::path::Path::new(&path);
        let mut details = Details {
            file_name: file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            folder: file.parent().map(library::shown).unwrap_or_default(),
            added_at,
            ..Default::default()
        };
        let Ok(meta) = file.metadata() else { return Ok(details) };
        details.size = meta.len();
        details.changed_at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        #[cfg(windows)]
        if let Ok(mpv) = crate::engine::reading_engine(&app) {
            read(&mpv, &path, &mut details);
            mpv.close();
        }
        Ok(details)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_streams_are_read_from_the_engines_list() {
        let list = |name: &str| -> Option<String> {
            let v = match name {
                "track-list/count" => "4",
                "track-list/0/type" => "video",
                "track-list/0/codec" => "hevc",
                "track-list/1/type" => "audio",
                "track-list/1/codec" => "flac",
                "track-list/1/lang" => "jpn",
                "track-list/1/title" => "Commentary",
                "track-list/1/demux-channels" => "5.1",
                "track-list/2/type" => "sub",
                "track-list/2/lang" => "und",
                "track-list/2/external" => "yes",
                "track-list/3/type" => "video",
                "track-list/3/albumart" => "yes",
                _ => return None,
            };
            Some(v.to_string())
        };
        let found = streams(list);
        assert_eq!(found.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["video", "audio", "sub"], "a cover is not a stream");
        assert_eq!((found[1].language.as_deref(), found[1].channels.as_deref(), found[1].title.as_deref()), (Some("jpn"), Some("5.1"), Some("Commentary")));
        assert_eq!((found[2].language.clone(), found[2].external), (None, true));
        assert_eq!((hdr(Some("pq")).as_deref(), hdr(Some("bt.1886"))), (Some("HDR10"), None));
    }

    /// The real engine on the corpus (skipped without it, like the frame test).
    #[cfg(windows)]
    #[test]
    fn the_engine_says_what_is_in_a_file() {
        let Ok(corpus) = std::env::var("PASTEL_CORPUS") else { return };
        let dll = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        if !dll.is_file() {
            return;
        }
        let mpv = crate::engine::mpv::Mpv::new(dll, crate::engine::mpv::Output::Nothing).unwrap();
        let of = |name: &str| {
            let mut d = Details::default();
            read(&mpv, &std::path::Path::new(&corpus).join(name).to_string_lossy(), &mut d);
            d
        };
        let tracks = of("tracks/multi-track.mkv");
        let count = |kind: &str| tracks.streams.iter().filter(|s| s.kind == kind).count();
        assert!(count("video") == 1 && count("audio") >= 2 && count("sub") >= 2, "{tracks:?}");
        assert!(tracks.duration.is_some_and(|d| d > 0.0) && tracks.width.is_some() && tracks.container.is_some());
        assert!(of("tracks/chapters.mkv").chapters > 0);
        assert_eq!(of("video/hevc-10bit.mkv").streams[0].codec.as_deref(), Some("hevc"));
        // A second file after a first, and one that can't be read
        assert_eq!(of("video/av1.mkv").streams[0].codec.as_deref(), Some("av1"));
        assert!(of("broken/not-a-video.mp4").streams.is_empty());
        mpv.close();
    }
}
