//! Remove from the library: files the app forgets without touching them (`files.removed_at`). A removed file is
//! in no page and is asked about nowhere; its row stays, so a check for changes does not add it again and bringing
//! it back gives it as it was (its match, what was watched of it, its labels). Nothing here touches a file.

use crate::db::{self, Db};
use crate::{library, online_work};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager};

/// A removed file, as Settings lists it.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub path: String,
    pub file_name: String,
    /// "video" or "audio".
    pub kind: String,
    pub removed_at: i64,
    /// It is not where it was any more: bringing it back gives a file that can't be found.
    pub missing: bool,
}

/// Takes files out of the library; how many were in it.
pub fn remove(conn: &Connection, paths: &[String]) -> rusqlite::Result<usize> {
    let now = db::now();
    let mut done = 0;
    for path in paths {
        done += conn.execute("UPDATE files SET removed_at = ?2 WHERE path = ?1 AND removed_at IS NULL", params![path, now])?;
    }
    Ok(done)
}

/// Brings removed files back; how many were removed.
pub fn restore(conn: &Connection, paths: &[String]) -> rusqlite::Result<usize> {
    let mut done = 0;
    for path in paths {
        done += conn.execute("UPDATE files SET removed_at = NULL WHERE path = ?1 AND removed_at IS NOT NULL", [path])?;
    }
    Ok(done)
}

/// Every removed file, the last removed first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Removed>> {
    conn.prepare("SELECT path, kind, removed_at, missing, place_id FROM files WHERE removed_at IS NOT NULL ORDER BY removed_at DESC, path")?
        .query_map([], |r| {
            let path: String = r.get(0)?;
            let gone = r.get::<_, bool>(3)? || (r.get::<_, Option<i64>>(4)?.is_none() && !Path::new(&path).is_file());
            Ok(Removed {
                file_name: Path::new(&path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                kind: r.get(1)?,
                removed_at: r.get(2)?,
                missing: gone,
                path,
            })
        })?
        .collect()
}

fn change(app: &AppHandle, work: impl FnOnce(&Connection) -> rusqlite::Result<usize>) -> Result<usize, String> {
    library::ensure_ready(app)?;
    let done = {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let done = work(&tx).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        done
    };
    library::invalidate(app);
    let _ = app.emit("library://changed", ());
    // What came back may still be waiting to be asked about.
    online_work::restart(app);
    Ok(done)
}

/// "Remove from the library": the files are forgotten, not deleted.
#[tauri::command]
pub async fn file_remove(app: AppHandle, paths: Vec<String>) -> Result<usize, String> {
    change(&app, |conn| remove(conn, &paths))
}

/// Undo, and Settings' "Bring back".
#[tauri::command]
pub async fn file_restore(app: AppHandle, paths: Vec<String>) -> Result<usize, String> {
    change(&app, |conn| restore(conn, &paths))
}

#[tauri::command]
pub async fn removed_list(app: AppHandle) -> Result<Vec<Removed>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    // Not those that would be hidden if they were in the library: this list names files.
    let out = crate::privacy::removed_hidden(&app, &conn);
    list(&conn).map(|all| all.into_iter().filter(|r| !out.contains(&r.path)).collect()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library_of(conn: &Connection) -> (Vec<String>, usize) {
        let (lib, _) = library::from_db(conn).unwrap();
        let mut films: Vec<String> = lib.movies.iter().map(|m| format!("{}:{}", m.id, m.versions.len())).collect();
        films.sort();
        (films, lib.albums.iter().map(|a| a.track_ids.len()).sum())
    }

    fn some() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\Heat.1995.720p.mkv', 10, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Heat.1995.1080p.mkv', 30, 1, 'video', 1, 1),
               (3, 1, 'D:\\F\\Ronin.mkv', 30, 1, 'video', 1, 1), (4, 1, 'D:\\F\\a.flac', 5, 1, 'audio', 1, 1);
             INSERT INTO videos(file_id, kind, title, width, height) VALUES (1, 'movie', 'Heat', 1280, 720), (2, 'movie', 'Heat', 1920, 1080), (3, 'movie', 'Ronin', 1, 1);
             INSERT INTO tracks(file_id, title, artist, album_artist, album, duration_ms) VALUES (4, 'Song', 'Someone', 'Someone', 'Record', 1000);
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) SELECT id, 'tmdb', 'tmdb:949', 'Heat', 1 FROM files WHERE id < 3;
             INSERT INTO file_titles(file_id, label) VALUES (1, 'The small one');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn a_removed_file_is_out_of_the_library_and_comes_back_as_it_was() {
        let conn = some();
        assert_eq!(library_of(&conn), (vec!["v2:2".to_string(), "v3:0".into()], 1));
        // One version of a film, a whole film, a song; one path that is no file of the library
        let paths: Vec<String> = ["D:\\F\\Heat.1995.720p.mkv", "D:\\F\\Ronin.mkv", "D:\\F\\a.flac", "D:\\F\\nothing.mkv"].map(String::from).to_vec();
        assert_eq!(remove(&conn, &paths).unwrap(), 3);
        assert_eq!(library_of(&conn), (vec!["v2:0".to_string()], 0), "the film is its other file alone");
        assert_eq!(remove(&conn, &paths).unwrap(), 0, "removed once");
        let listed = list(&conn).unwrap();
        assert_eq!(listed.iter().map(|r| (r.file_name.as_str(), r.kind.as_str())).collect::<Vec<_>>(), [("Heat.1995.720p.mkv", "video"), ("Ronin.mkv", "video"), ("a.flac", "audio")]);
        // Its row is still there: a check for changes knows the file and does not add it again
        let known: i64 = conn.query_row("SELECT count(*) FROM files WHERE place_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(known, 4);
        assert_eq!(restore(&conn, &paths[..1]).unwrap(), 1);
        assert_eq!(library_of(&conn).0, ["v2:2"]);
        let (lib, _) = library::from_db(&conn).unwrap();
        assert_eq!(lib.movies[0].versions[1].label.as_deref(), Some("The small one"), "with what the person called it");
        assert_eq!(list(&conn).unwrap().len(), 2);
    }
}
