//! `library.db`, the device library (architecture.md §4): SQLite, bundled, in the app's data folder. Opened on the
//! first use of the library, never at launch (D16). Migrations are numbered SQL files in `migrations/`, applied in
//! order and counted in `PRAGMA user_version`; a test replays all of them on an empty database.

use rusqlite::Connection;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Every migration, in order. Append only: a released one is never edited.
pub(crate) const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_library.sql"),
    include_str!("../migrations/002_history.sql"),
    include_str!("../migrations/003_playlists.sql"),
    include_str!("../migrations/004_pictures.sql"),
    include_str!("../migrations/005_settings.sql"),
    include_str!("../migrations/006_online.sql"),
    include_str!("../migrations/007_album_art.sql"),
    include_str!("../migrations/008_details.sql"),
    include_str!("../migrations/009_art.sql"),
    include_str!("../migrations/010_people.sql"),
    include_str!("../migrations/011_watching.sql"),
    include_str!("../migrations/012_categories.sql"),
    include_str!("../migrations/013_library_page.sql"),
    include_str!("../migrations/014_edits.sql"),
    include_str!("../migrations/015_parts.sql"),
    include_str!("../migrations/016_browse.sql"),
    include_str!("../migrations/017_original.sql"),
    include_str!("../migrations/018_organise.sql"),
    include_str!("../migrations/019_clips.sql"),
    include_str!("../migrations/020_removed.sql"),
    include_str!("../migrations/021_hidden.sql"),
    include_str!("../migrations/022_music.sql"),
    include_str!("../migrations/023_fetched.sql"),
    include_str!("../migrations/024_quality.sql"),
    include_str!("../migrations/025_music_edits.sql"),
];

/// Brings a database up to the latest version.
pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let have: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(have) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;")
}

/// Before a library that is in use is changed to a new shape, a copy of it is kept beside it, once per version
/// ("library-before-024.db"): what a person matched and wrote is theirs. Without a copy nothing is changed.
fn keep_copy(conn: &Connection, path: &Path) -> rusqlite::Result<()> {
    let have: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if have == 0 || have >= MIGRATIONS.len() {
        return Ok(());
    }
    let copy = path.with_file_name(format!("library-before-{:03}.db", MIGRATIONS.len()));
    if !copy.exists() {
        conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    }
    Ok(())
}

/// Opens (creating if needed) and migrates a database file.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut conn = Connection::open(path)?;
    configure(&conn)?;
    keep_copy(&conn, path)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// An in-memory database with the full schema, for tests.
pub fn memory() -> Connection {
    let mut conn = Connection::open_in_memory().expect("in-memory database");
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    migrate(&mut conn).expect("migrations apply");
    conn
}

/// The app's one connection, opened lazily. Writes are short transactions; the import's worker batches its rows.
#[derive(Default)]
pub struct Db {
    conn: Mutex<Option<Connection>>,
    path: Mutex<Option<std::path::PathBuf>>,
    /// The thread holding the connection: asking again on the same thread would wait forever.
    owner: Mutex<Option<std::thread::ThreadId>>,
}

impl Db {
    /// Sets where the database lives (the app's data folder); it is opened on first use.
    pub fn set_path(&self, path: std::path::PathBuf) {
        *self.path.lock().unwrap() = Some(path);
    }

    /// For tests: an in-memory database.
    pub fn in_memory() -> Db {
        Db { conn: Mutex::new(Some(memory())), ..Default::default() }
    }

    /// A second connection to the same database, for work that waits on something slow (the internet) and must not
    /// keep the pages from the library meanwhile. SQLite's WAL lets it read and write beside the app's own.
    pub fn another(&self) -> Result<Connection, String> {
        let path = self.path.lock().unwrap().clone().ok_or("the library has no data folder")?;
        open(&path).map_err(|e| format!("the library database could not be opened: {e}"))
    }

    /// The connection, opened on the first call.
    pub fn conn(&self) -> Result<DbGuard<'_>, String> {
        let me = std::thread::current().id();
        if *self.owner.lock().unwrap() == Some(me) {
            debug_assert!(false, "the library connection was asked for twice on one thread");
            return Err("the library database is busy on this thread".into());
        }
        let mut guard = self.conn.lock().unwrap();
        if guard.is_none() {
            let path = self.path.lock().unwrap().clone().ok_or("the library has no data folder")?;
            *guard = Some(open(&path).map_err(|e| format!("the library database could not be opened: {e}"))?);
        }
        *self.owner.lock().unwrap() = Some(me);
        Ok(DbGuard(guard, &self.owner))
    }
}

pub struct DbGuard<'a>(MutexGuard<'a, Option<Connection>>, &'a Mutex<Option<std::thread::ThreadId>>);

impl Drop for DbGuard<'_> {
    fn drop(&mut self) {
        *self.1.lock().unwrap() = None;
    }
}

impl std::ops::Deref for DbGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.0.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for DbGuard<'_> {
    fn deref_mut(&mut self) -> &mut Connection {
        self.0.as_mut().unwrap()
    }
}

/// Seconds since 1970, for the `*_at` columns.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_migration_replays_on_an_empty_database() {
        let conn = memory();
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for t in ["album_art", "app_settings", "files", "images", "import_items", "import_jobs", "lookups", "metadata", "overrides", "place_filters", "places", "shows", "skipped", "tmdb_docs", "episode_map", "art", "file_tech", "people", "credits", "file_choices", "series_choices", "title_facts", "saved", "watchlists", "watchlist_items", "file_titles", "image_focus", "file_edits", "series_edits", "labels", "title_labels", "collections", "collection_items", "clip_details", "extras", "music_lookups", "music_docs", "album_edits", "artist_edits", "tracks", "videos"] {
            assert!(tables.iter().any(|x| x == t), "missing table {t}");
        }
    }

    #[test]
    fn asking_twice_on_one_thread_is_an_error_not_a_hang() {
        let db = Db::in_memory();
        let held = db.conn().unwrap();
        let again = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| db.conn().is_err()));
        // A debug build panics (to be found in tests); a release build answers with an error.
        assert!(again.unwrap_or(true));
        drop(held);
        assert!(db.conn().is_ok());
    }

    #[test]
    fn a_library_in_use_is_copied_before_its_shape_changes_and_its_matches_stay() {
        let dir = std::env::temp_dir().join(format!("pmp-db-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        {
            // As version 7 left it, with a lookup in every state and one whose file is gone
            let mut conn = Connection::open(&path).unwrap();
            for (i, sql) in MIGRATIONS.iter().enumerate().take(7) {
                let tx = conn.transaction().unwrap();
                tx.execute_batch(sql).unwrap();
                tx.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
                tx.commit().unwrap();
            }
            conn.execute_batch(
                "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'video', 1, 1), (3, 'c', 1, 1, 'video', 1, 1), (4, 'd', 1, 1, 'video', 1, 1), (5, 'e', 1, 1, 'video', 1, 1);
                 INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:1', 9), ('movie', '2', 'chosen', 'tmdb:2', 9),
                   ('movie', '3', 'removed', NULL, 9), ('movie', '4', 'none', NULL, 9), ('movie', '5', 'failed', NULL, 9), ('movie', '99', 'matched', 'tmdb:9', 9), ('show', 'dark', 'chosen', 'tmdb:7', 9);",
            )
            .unwrap();
        }
        for _ in 0..2 {
            let conn = open(&path).unwrap();
            let rows: Vec<(String, String, Option<String>)> =
                conn.prepare("SELECT key, state, external_id FROM lookups ORDER BY key").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().flatten().collect();
            let states: Vec<(&str, &str)> = rows.iter().map(|r| (r.0.as_str(), r.1.as_str())).collect();
            assert_eq!(states, [("1", "matched"), ("2", "chosen"), ("3", "removed"), ("4", "none"), ("5", "failed"), ("dark", "chosen")]);
            assert_eq!(rows[1].2.as_deref(), Some("tmdb:2"));
        }
        // The copy is the library as it was
        let copy = Connection::open(dir.join(format!("library-before-{:03}.db", MIGRATIONS.len()))).unwrap();
        let version: i64 = copy.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        let rows: i64 = copy.query_row("SELECT count(*) FROM lookups", [], |r| r.get(0)).unwrap();
        assert_eq!((version, rows), (7, 7));
        drop(copy);
        // A removed file takes its lookup along
        let conn = open(&path).unwrap();
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM lookups WHERE key = '1'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        drop(conn);
        // A new library has nothing to copy
        open(&dir.join("new").join("library.db")).unwrap();
        assert!(!dir.join("new").join("library-before-024.db").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_library_from_before_clips_takes_the_new_tables_and_keeps_what_was_said() {
        let dir = std::env::temp_dir().join(format!("pmp-db-clips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        {
            // As version 18 left it: a film TMDB knows, and a video the person called a clip
            let mut conn = Connection::open(&path).unwrap();
            for (i, sql) in MIGRATIONS.iter().enumerate().take(18) {
                let tx = conn.transaction().unwrap();
                tx.execute_batch(sql).unwrap();
                tx.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
                tx.commit().unwrap();
            }
            conn.execute_batch(
                "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
                 INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 1, 'D:\\F\\Heat (1995).mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Evening.mkv', 1, 1, 'video', 1, 1);
                 INSERT INTO videos(file_id, kind, title, duration_ms) VALUES (1, 'movie', 'Heat', 10200000), (2, 'movie', 'Evening', 5400000);
                 INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (1, 'tmdb', 'tmdb:949', 'Heat', 1);
                 INSERT INTO overrides(file_id, kind) VALUES (2, 'clip');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        // Nothing is said of any clip's kind or of any extra yet, and no video was read for yt-dlp's file
        let rows: (i64, i64, i64) = conn.query_row("SELECT (SELECT count(*) FROM clip_details), (SELECT count(*) FROM extras), (SELECT count(*) FROM overrides WHERE clip_kind IS NOT NULL)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(rows, (0, 0, 0));
        // The library reads as before: the film a film, the person's clip a clip
        let (lib, _) = crate::library::from_db(&conn).unwrap();
        let shown: Vec<(&str, Option<&str>, Option<&str>)> = lib.movies.iter().map(|m| (m.title.as_str(), m.shelf.as_deref(), m.clip_kind.as_deref())).collect();
        assert_eq!(shown, [("Evening", Some("clip"), None), ("Heat", Some("film"), None)]);
        // The new tables go with their files
        conn.execute_batch("INSERT INTO clip_details(file_id, channel) VALUES (2, 'Me'); INSERT INTO extras(file_id, host) VALUES (2, 1); DELETE FROM files WHERE id = 1;").unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM extras", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "said to be an extra of a film that is gone");
        conn.execute("DELETE FROM files WHERE id = 2", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM clip_details", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        drop(conn);
        // The library as it was is kept beside it
        let copy = Connection::open(dir.join(format!("library-before-{:03}.db", MIGRATIONS.len()))).unwrap();
        assert_eq!(copy.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 18);
        drop(copy);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrating_twice_changes_nothing_and_a_file_survives_a_reopen() {
        let dir = std::env::temp_dir().join(format!("pmp-db-{}", std::process::id()));
        let path = dir.join("library.db");
        {
            let conn = open(&path).unwrap();
            conn.execute("INSERT INTO places(path, created_at) VALUES ('D:\\Films', 1)", []).unwrap();
        }
        let mut conn = open(&path).unwrap();
        migrate(&mut conn).unwrap();
        let n: i64 = conn.query_row("SELECT count(*) FROM places", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        drop(conn);
        std::fs::remove_dir_all(&dir).ok();
    }
}
