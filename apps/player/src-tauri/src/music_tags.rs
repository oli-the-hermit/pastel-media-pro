//! What a song's tags say beyond its names (`library::TrackTags`: genre, the compilation mark, the label, the ids
//! MusicBrainz Picard writes), kept beside the song. A song is read for them when it is imported; songs that were in
//! the library before migration 022 are read again once, in the background, a file at a time and not while
//! something plays. Nothing here goes online.

use crate::db::Db;
use crate::library::{self, TrackTags};
use rusqlite::{params, Connection};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const ANNOUNCE_EVERY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct MusicTags {
    running: AtomicBool,
}

/// Keeps what a song's tags say, and that they were read.
pub fn keep(conn: &Connection, file_id: i64, tags: &TrackTags) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE tracks SET genre = ?2, compilation = ?3, label = ?4, mb_release = ?5, mb_group = ?6, mb_artist = ?7, mb_recording = ?8, mb_track = ?9, tags_read = 1,
                           bitrate = ?10, sample_rate = ?11, bit_depth = ?12, quality_read = 1 WHERE file_id = ?1",
        params![file_id, tags.genre, tags.compilation, tags.label, tags.mb_release, tags.mb_group, tags.mb_artist, tags.mb_recording, tags.mb_track, tags.kbps, tags.sample_rate, tags.bit_depth],
    )
    .map(|_| ())
}

/// Songs not read for these tags yet, after a file id: their file and path.
fn unread(conn: &Connection, after: i64) -> Vec<(i64, String)> {
    conn.prepare(
        "SELECT f.id, f.path FROM tracks t JOIN files f ON f.id = t.file_id
         WHERE (t.tags_read = 0 OR t.quality_read = 0) AND f.missing = 0 AND f.removed_at IS NULL AND f.id > ?1 ORDER BY f.id LIMIT 100",
    )
    .and_then(|mut st| st.query_map([after], |r| Ok((r.get(0)?, r.get(1)?))).map(|m| m.flatten().collect()))
    .unwrap_or_default()
}

/// Reads one song again for its tags. A file that is not there now (a drive that is not connected) is left for
/// another time; one that can't be read at all has nothing to say, and is not tried again.
fn read_one(conn: &Connection, file_id: i64, path: &str) -> bool {
    let path = std::path::Path::new(path);
    if !path.is_file() {
        return false;
    }
    let tags = library::read_track_full(path).map(|(_, _, tags)| tags).unwrap_or_default();
    keep(conn, file_id, &tags).is_ok()
}

/// Reads every song that was not read yet; how many were. `between` runs before each file (a pause, a wait).
pub fn read_all(conn: &Connection, mut between: impl FnMut(usize)) -> usize {
    let (mut read, mut after) = (0, 0);
    loop {
        let batch = unread(conn, after);
        let Some(last) = batch.last().map(|b| b.0) else { return read };
        for (id, path) in batch {
            between(read);
            read += read_one(conn, id, &path) as usize;
        }
        after = last;
    }
}

/// Called with each library the pages are given: songs from before these tags were read are read now, once.
pub fn after_library(app: &AppHandle) {
    if app.state::<MusicTags>().running.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("music-tags".into())
        .spawn(move || {
            work(&app);
            // Once a session: a drive that is connected later is read at the next start.
        })
        .ok();
}

fn announce(app: &AppHandle) {
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

fn work(app: &AppHandle) {
    let Ok(conn) = app.state::<Db>().another() else { return };
    if unread(&conn, 0).is_empty() {
        return;
    }
    // The page that is opening comes first.
    std::thread::sleep(Duration::from_secs(10));
    let mut announced = Instant::now();
    let read = read_all(&conn, |read| {
        while crate::engine::is_playing(app) {
            std::thread::sleep(Duration::from_secs(5));
        }
        if read > 0 && announced.elapsed() > ANNOUNCE_EVERY {
            announce(app);
            announced = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(5));
    });
    if read > 0 {
        announce(app);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::tag::{ItemKey, Tag, TagExt, TagType};

    /// A second of silence as a WAV file, with these tags.
    pub fn song(path: &std::path::Path, tags: &[(ItemKey, &str)]) {
        let (rate, samples) = (8000u32, 8000u32);
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        wav.resize(wav.len() + samples as usize * 2, 0);
        std::fs::write(path, wav).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        for (key, value) in tags {
            tag.insert_text(key.clone(), value.to_string());
        }
        tag.save_to_path(path, WriteOptions::default()).unwrap();
    }

    const RELEASE: &str = "b84ee12a-09ef-421b-82de-0441a926375b";
    const GROUP: &str = "1b022e01-4da6-387b-8658-8678046e4cef";
    const ARTIST: &str = "a74b1b7f-71a5-4011-9441-d0b5e4122711";
    const OTHER: &str = "65f4f0c5-ef9e-490c-aee3-909e7ae6b2ab";

    #[test]
    fn a_songs_other_tags_are_read_and_an_id_that_is_none_is_left_out() {
        let dir = std::env::temp_dir().join(format!("pmp-music-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tagged = dir.join("01 Airbag.wav");
        song(
            &tagged,
            &[
                (ItemKey::TrackTitle, "Airbag"),
                (ItemKey::TrackArtist, "Radiohead"),
                (ItemKey::AlbumTitle, "OK Computer"),
                (ItemKey::Genre, "Alternative Rock"),
                (ItemKey::Publisher, "Parlophone"),
                (ItemKey::FlagCompilation, "0"),
                (ItemKey::MusicBrainzReleaseId, RELEASE),
                (ItemKey::MusicBrainzReleaseGroupId, &GROUP.to_uppercase()),
                // Two artists on one song: the first id is the one kept
                (ItemKey::MusicBrainzArtistId, &format!("{ARTIST}/{OTHER}")),
            ],
        );
        let (track, _, tags) = library::read_track_full(&tagged).unwrap();
        assert_eq!((track.title.as_str(), track.album.as_str()), ("Airbag", "OK Computer"));
        assert_eq!(tags.genre.as_deref(), Some("Alternative Rock"));
        assert_eq!(tags.label.as_deref(), Some("Parlophone"));
        assert!(!tags.compilation);
        assert_eq!((tags.mb_release.as_deref(), tags.mb_group.as_deref(), tags.mb_artist.as_deref()), (Some(RELEASE), Some(GROUP), Some(ARTIST)));

        let plain = dir.join("02 Other.wav");
        song(&plain, &[(ItemKey::TrackTitle, "Other"), (ItemKey::FlagCompilation, "1"), (ItemKey::MusicBrainzReleaseId, "not an id"), (ItemKey::MusicBrainzReleaseArtistId, OTHER), (ItemKey::MusicBrainzArtistId, ARTIST)]);
        let (_, _, tags) = library::read_track_full(&plain).unwrap();
        assert!(tags.compilation);
        assert_eq!(tags.mb_release, None);
        // The album artist's id is before the song's artist's
        assert_eq!(tags.mb_artist.as_deref(), Some(OTHER));
        assert_eq!(tags.genre, None);
        assert!(library::is_mbid(RELEASE) && !library::is_mbid("b84ee12a09ef421b82de0441a926375b") && !library::is_mbid(""));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn songs_from_before_are_read_again_once_and_a_file_that_is_away_waits() {
        let dir = std::env::temp_dir().join(format!("pmp-music-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let here = dir.join("here.wav");
        song(&here, &[(ItemKey::TrackTitle, "Here"), (ItemKey::Genre, "Folk"), (ItemKey::MusicBrainzReleaseGroupId, GROUP)]);
        let conn = crate::db::memory();
        conn.execute_batch(&format!(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, '{}', 1, 1, 'audio', 1, 1), (2, '{}', 1, 1, 'audio', 1, 1);
             INSERT INTO tracks(file_id, title, artist, album_artist, album, duration_ms) VALUES (1, 'Here', 'A', 'A', 'Album', 1000), (2, 'Away', 'A', 'A', 'Album', 1000);",
            here.to_string_lossy(),
            dir.join("away.wav").to_string_lossy()
        ))
        .unwrap();
        assert_eq!(read_all(&conn, |_| {}), 1);
        let row = |id: i64| conn.query_row("SELECT genre, mb_group, tags_read FROM tracks WHERE file_id = ?1", [id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?))).unwrap();
        assert_eq!(row(1), (Some("Folk".into()), Some(GROUP.into()), 1));
        // The file that is not there stays to be read; the one that was read is not read twice
        assert_eq!(row(2), (None, None, 0));
        assert_eq!(read_all(&conn, |_| {}), 0);
        std::fs::remove_dir_all(dir).ok();
    }
}
