//! Which files are one title, as the person says: files taken for versions of a film are moved to a title of their own
//! (an OVA is not another copy of the film), or put with another title's; and what each version is called
//! (`file_titles`). Nothing here touches a file.

use crate::db::Db;
use crate::{library, lookup, online_work};
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Manager};

fn written(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|t| !t.is_empty())
}

/// The title a file was put in; its own when it was not.
fn put_in(conn: &Connection, id: i64, title: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO file_titles(file_id, title) VALUES (?1, ?2) ON CONFLICT(file_id) DO UPDATE SET title = excluded.title", params![id, title]).map(|_| ())
}

/// Moves files to a title of their own: together as its versions, or each alone. What was matched for the title they
/// were in is not theirs: it goes, and with a name they are looked up by that.
pub fn split(conn: &Connection, files: &[i64], together: bool, name: Option<&str>, year: Option<u16>) -> rusqlite::Result<()> {
    let Some(first) = files.first() else { return Ok(()) };
    let name = written(name);
    for id in files {
        put_in(conn, *id, &format!("own:{}", if together { first } else { id }))?;
        lookup::let_go(conn, *id, name.is_some());
        // A person's name for the title it was in is not its name, nor is anything else they wrote or picked for it.
        conn.execute("UPDATE overrides SET title = NULL, year = NULL WHERE file_id = ?1", [id])?;
        crate::edits::drop_files(conn, &[*id])?;
        if let Some(name) = name {
            conn.execute(
                "INSERT INTO overrides(file_id, kind, title, year) VALUES (?1, 'movie', ?2, ?3) ON CONFLICT(file_id) DO UPDATE SET kind = 'movie', title = excluded.title, year = excluded.year",
                params![id, name, year],
            )?;
        }
    }
    Ok(())
}

/// Puts files with another title's, as its versions: what that title was matched as is theirs too.
pub fn join(conn: &Connection, host: &[i64], files: &[i64]) -> rusqlite::Result<()> {
    let Some(first) = host.first() else { return Ok(()) };
    let mut title = None;
    for id in host {
        title = title.or(conn.query_row("SELECT title FROM file_titles WHERE file_id = ?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten());
    }
    let title = title.unwrap_or_else(|| format!("own:{first}"));
    for id in host {
        put_in(conn, *id, &title)?;
    }
    let matched: Option<String> = conn
        .query_row("SELECT external_id FROM lookups WHERE kind = 'movie' AND key = ?1 AND state IN ('matched', 'chosen')", [first.to_string()], |r| r.get(0))
        .optional()?
        .flatten();
    let own: Option<(Option<String>, Option<u16>)> = conn.query_row("SELECT title, year FROM overrides WHERE file_id = ?1", [first], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    for id in files.iter().filter(|id| !host.contains(id)) {
        put_in(conn, *id, &title)?;
        lookup::let_go(conn, *id, false);
        if let Some(external) = &matched {
            lookup::same_as(conn, *id, external)?;
        }
        let (name, year) = own.clone().unwrap_or_default();
        conn.execute(
            "INSERT INTO overrides(file_id, kind, title, year) VALUES (?1, 'movie', ?2, ?3)
             ON CONFLICT(file_id) DO UPDATE SET kind = 'movie', title = excluded.title, year = excluded.year, season = NULL, episode = NULL, external_id = NULL",
            params![id, name, year],
        )?;
    }
    // What the person wrote or picked for that title is theirs too.
    crate::edits::copy_files(conn, host, files)?;
    Ok(())
}

/// What a version is called; nothing for what its file says.
pub fn label(conn: &Connection, id: i64, label: Option<&str>) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO file_titles(file_id, label) VALUES (?1, ?2) ON CONFLICT(file_id) DO UPDATE SET label = excluded.label", params![id, written(label)]).map(|_| ())
}

fn ids(conn: &Connection, paths: &[String]) -> Result<Vec<i64>, String> {
    paths.iter().map(|p| library::video_id(conn, p)).collect()
}

fn change(app: &AppHandle, work: impl FnOnce(&Connection) -> Result<(), String>) -> Result<(), String> {
    library::ensure_ready(app)?;
    {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        work(&tx)?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    online_work::restart(app);
    Ok(())
}

#[tauri::command]
pub async fn files_split(app: AppHandle, paths: Vec<String>, together: bool, name: Option<String>, year: Option<u16>) -> Result<(), String> {
    change(&app, |conn| split(conn, &ids(conn, &paths)?, together, name.as_deref(), year).map_err(|e| e.to_string()))
}

#[tauri::command]
pub async fn files_join(app: AppHandle, host: Vec<String>, paths: Vec<String>) -> Result<(), String> {
    change(&app, |conn| join(conn, &ids(conn, &host)?, &ids(conn, &paths)?).map_err(|e| e.to_string()))
}

#[tauri::command]
pub async fn version_label(app: AppHandle, path: String, text: Option<String>) -> Result<(), String> {
    change(&app, |conn| label(conn, library::video_id(conn, &path)?, text.as_deref()).map_err(|e| e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four() -> Connection {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'video', 1, 1), (3, 'c', 1, 1, 'video', 1, 1), (4, 'd', 1, 1, 'video', 1, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'chosen', 'tmdb:7', 5), ('movie', '2', 'chosen', 'tmdb:7', 5), ('movie', '3', 'chosen', 'tmdb:7', 5), ('movie', '4', 'matched', 'tmdb:9', 5);
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (2, 'tmdb', 'tmdb:7', 'Film', 1), (3, 'tmdb', 'tmdb:7', 'Film', 1), (4, 'tmdb', 'tmdb:9', 'Other', 1);
             INSERT INTO overrides(file_id, kind, title) VALUES (1, 'movie', 'Film'), (2, 'movie', 'Film');",
        )
        .unwrap();
        conn
    }
    fn titles(conn: &Connection) -> Vec<(i64, Option<String>)> {
        conn.prepare("SELECT file_id, title FROM file_titles ORDER BY file_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().flatten().collect()
    }
    fn state(conn: &Connection, id: i64) -> Option<(String, Option<String>, i64)> {
        conn.query_row("SELECT state, external_id, tried_at FROM lookups WHERE kind = 'movie' AND key = ?1", [id.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().unwrap()
    }

    #[test]
    fn files_that_are_not_versions_get_a_title_of_their_own() {
        let conn = four();
        split(&conn, &[2, 3], true, Some(" The OVA "), Some(1990)).unwrap();
        assert_eq!(titles(&conn), [(2, Some("own:2".into())), (3, Some("own:2".into()))]);
        // Looked up by the new name; the film's words are gone from them
        assert_eq!((state(&conn, 2), state(&conn, 3), state(&conn, 1).unwrap().0.as_str()), (None, None, "chosen"));
        let left: i64 = conn.query_row("SELECT count(*) FROM metadata WHERE file_id IN (2, 3)", [], |r| r.get(0)).unwrap();
        let named: Vec<(i64, Option<String>, Option<u16>)> =
            conn.prepare("SELECT file_id, title, year FROM overrides ORDER BY file_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().flatten().collect();
        assert_eq!(left, 0);
        assert_eq!(named, [(1, Some("Film".into()), None), (2, Some("The OVA".into()), Some(1990)), (3, Some("The OVA".into()), Some(1990))]);
        // Each alone and with no name: not looked up again, or the same film would be found
        split(&conn, &[2, 3], false, None, None).unwrap();
        assert_eq!(titles(&conn), [(2, Some("own:2".into())), (3, Some("own:3".into()))]);
        assert_eq!(state(&conn, 3).unwrap().0, "removed");
        split(&conn, &[], true, None, None).unwrap();
    }

    #[test]
    fn files_join_another_title_and_are_what_it_is() {
        let conn = four();
        join(&conn, &[1, 2], &[4, 1]).unwrap();
        assert_eq!(titles(&conn), [(1, Some("own:1".into())), (2, Some("own:1".into())), (4, Some("own:1".into()))]);
        assert_eq!(state(&conn, 4), Some(("chosen".into(), Some("tmdb:7".into()), 0)), "asked by that title's number");
        assert_eq!(state(&conn, 1).unwrap().2, 5, "the title itself stays as it was");
        // Into one that was put together before
        join(&conn, &[4, 2], &[3]).unwrap();
        assert_eq!(titles(&conn)[2], (3, Some("own:1".into())));
    }

    #[test]
    fn a_version_is_called_what_the_person_says() {
        let conn = four();
        split(&conn, &[2], true, None, None).unwrap();
        label(&conn, 2, Some(" 1080p Blu-ray ")).unwrap();
        let of = |conn: &Connection| conn.query_row("SELECT title, label FROM file_titles WHERE file_id = 2", [], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))).unwrap();
        assert_eq!(of(&conn), (Some("own:2".into()), Some("1080p Blu-ray".into())));
        label(&conn, 2, Some("  ")).unwrap();
        assert_eq!(of(&conn), (Some("own:2".into()), None));
    }
}
