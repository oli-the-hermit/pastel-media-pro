//! What a person keeps in their Library: songs they like, albums, films and series they saved, and the upright videos
//! they like (`saved`). And the titles they took off Continue watching, which come back when they are watched again.

use crate::db::{now, Db};
use crate::library;
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{AppHandle, Manager};

/// "hide" takes a title off Continue watching; "nofeed" keeps an upright video out of its feed.
const KINDS: [&str; 7] = ["song", "album", "film", "series", "hide", "like", "nofeed"];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub kind: String,
    pub key: String,
    /// Seconds since 1970.
    pub added_at: i64,
}

/// Everything kept, the latest first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Saved>> {
    conn.prepare("SELECT kind, key, added_at FROM saved ORDER BY added_at DESC, key")?
        .query_map([], |r| Ok(Saved { kind: r.get(0)?, key: r.get(1)?, added_at: r.get(2)? }))?
        .collect()
}

pub fn set(conn: &Connection, kind: &str, key: &str, on: bool, at: i64) -> Result<(), String> {
    if !KINDS.contains(&kind) || key.is_empty() {
        return Err("no such kind".into());
    }
    if on {
        conn.execute("INSERT OR REPLACE INTO saved(kind, key, added_at) VALUES (?1, ?2, ?3)", params![kind, key, at])
    } else {
        conn.execute("DELETE FROM saved WHERE kind = ?1 AND key = ?2", params![kind, key])
    }
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_list(app: AppHandle) -> Result<Vec<Saved>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    list(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_set(app: AppHandle, kind: String, key: String, on: bool) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    set(&conn, &kind, &key, on, now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_listed_and_goes_with_its_file() {
        let conn = crate::db::memory();
        conn.execute_batch("INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'audio', 1, 1);").unwrap();
        for (i, (kind, key)) in [("film", "v1"), ("song", "t2"), ("album", "nina\nbaltimore"), ("series", "dark")].into_iter().enumerate() {
            set(&conn, kind, key, true, i as i64).unwrap();
        }
        let keys = |conn: &Connection| list(conn).unwrap().into_iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys(&conn), ["dark", "nina\nbaltimore", "t2", "v1"]);
        set(&conn, "series", "dark", false, 9).unwrap();
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(keys(&conn), ["nina\nbaltimore", "t2"]);
        assert!(set(&conn, "other", "x", true, 1).is_err());
    }
}
