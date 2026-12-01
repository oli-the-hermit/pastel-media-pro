//! The audio and subtitles a person chose for a film, or for a series (its next episodes start with them). What is
//! kept is the choice as the page describes it (a language, a track's title), never a track's number: another file
//! has other tracks.

use crate::db::Db;
use crate::library;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub audio: Option<Value>,
    pub subtitles: Option<Value>,
}

/// What was chosen for a video: its series' choice when it is of one, otherwise its file's.
pub fn get(conn: &Connection, path: &str, series: Option<&str>) -> rusqlite::Result<Option<Choice>> {
    let row = |r: &rusqlite::Row| {
        let value = |i: usize| -> rusqlite::Result<Option<Value>> { Ok(r.get::<_, Option<String>>(i)?.and_then(|s| serde_json::from_str(&s).ok())) };
        Ok(Choice { audio: value(0)?, subtitles: value(1)? })
    };
    match series {
        Some(key) => conn.query_row("SELECT audio, subtitles FROM series_choices WHERE key = ?1", [key], row).optional(),
        None => conn.query_row("SELECT c.audio, c.subtitles FROM file_choices c JOIN files f ON f.id = c.file_id WHERE f.path = ?1", [path], row).optional(),
    }
}

/// Keeps a choice; what it says nothing about stays as it was. A file that is not in the library keeps nothing.
pub fn set(conn: &Connection, path: &str, series: Option<&str>, choice: &Choice) -> rusqlite::Result<bool> {
    let text = |v: &Option<Value>| v.as_ref().map(Value::to_string);
    let (audio, subtitles) = (text(&choice.audio), text(&choice.subtitles));
    let keep = "ON CONFLICT DO UPDATE SET audio = coalesce(excluded.audio, audio), subtitles = coalesce(excluded.subtitles, subtitles)";
    if let Some(key) = series {
        conn.execute(&format!("INSERT INTO series_choices(key, audio, subtitles) VALUES (?1, ?2, ?3) {keep}"), params![key, audio, subtitles])?;
        return Ok(true);
    }
    let Some(id) = conn.query_row("SELECT id FROM files WHERE path = ?1", [path], |r| r.get::<_, i64>(0)).optional()? else { return Ok(false) };
    conn.execute(&format!("INSERT INTO file_choices(file_id, audio, subtitles) VALUES (?1, ?2, ?3) {keep}"), params![id, audio, subtitles])?;
    Ok(true)
}

#[tauri::command]
pub async fn choice_get(app: AppHandle, path: String, series: Option<String>) -> Result<Option<Choice>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    get(&conn, &path, series.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn choice_set(app: AppHandle, path: String, series: Option<String>, choice: Choice) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    set(&conn, &path, series.as_deref(), &choice).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_choice_is_a_films_own_or_a_whole_series() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a.mkv', 1, 1, 'video', 1, 1), (2, 'b.mkv', 1, 1, 'video', 1, 1);",
        )
        .unwrap();
        let japanese = Choice { audio: Some(json!({ "language": "jpn" })), subtitles: None };
        assert!(set(&conn, "a.mkv", None, &japanese).unwrap());
        assert_eq!(get(&conn, "a.mkv", None).unwrap(), Some(japanese.clone()));
        assert_eq!(get(&conn, "b.mkv", None).unwrap(), None);
        // The other half later: the first stays
        set(&conn, "a.mkv", None, &Choice { audio: None, subtitles: Some(json!("off")) }).unwrap();
        assert_eq!(get(&conn, "a.mkv", None).unwrap(), Some(Choice { subtitles: Some(json!("off")), ..japanese.clone() }));
        // A series: any of its episodes
        set(&conn, "b.mkv", Some("trigun"), &japanese).unwrap();
        assert_eq!(get(&conn, "c.mkv", Some("trigun")).unwrap(), Some(japanese));
        // A file that is not in the library keeps nothing, and a deleted one takes its choice along
        assert!(!set(&conn, "elsewhere.mkv", None, &Choice::default()).unwrap());
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM file_choices", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
