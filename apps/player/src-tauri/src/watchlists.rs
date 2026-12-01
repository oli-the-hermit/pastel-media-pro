//! Watchlists: lists of films and series a person makes ("Friday's horror night"), as playlists are of songs. A title is
//! in a list once.

use crate::db::{now, Db};
use crate::library;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    /// film or series.
    pub kind: String,
    /// The film's id (`v12`) or the series' key.
    pub key: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Watchlist {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub items: Vec<Item>,
}

fn items_of(conn: &Connection, id: i64) -> rusqlite::Result<Vec<Item>> {
    conn.prepare("SELECT kind, key FROM watchlist_items WHERE watchlist_id = ?1 ORDER BY position")?
        .query_map([id], |r| Ok(Item { kind: r.get(0)?, key: r.get(1)? }))?
        .collect()
}

/// Every watchlist, the one changed last first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Watchlist>> {
    let mut all: Vec<Watchlist> = conn
        .prepare("SELECT id, name, description, created_at, updated_at FROM watchlists ORDER BY updated_at DESC, id DESC")?
        .query_map([], |r| Ok(Watchlist { id: r.get(0)?, name: r.get(1)?, description: r.get(2)?, created_at: r.get(3)?, updated_at: r.get(4)?, items: vec![] }))?
        .collect::<rusqlite::Result<_>>()?;
    for w in &mut all {
        w.items = items_of(conn, w.id)?;
    }
    Ok(all)
}

pub fn create(conn: &Connection, name: &str, description: &str, at: i64) -> rusqlite::Result<Watchlist> {
    let (name, description) = (name.trim().to_string(), description.trim().to_string());
    conn.execute("INSERT INTO watchlists(name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)", params![name, description, at])?;
    Ok(Watchlist { id: conn.last_insert_rowid(), name, description, created_at: at, updated_at: at, items: vec![] })
}

pub fn update(conn: &Connection, id: i64, name: &str, description: &str, at: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("UPDATE watchlists SET name = ?2, description = ?3, updated_at = ?4 WHERE id = ?1", params![id, name.trim(), description.trim(), at])? > 0)
}

pub fn delete(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM watchlists WHERE id = ?1", [id])? > 0)
}

/// Makes these titles the list's, in this order.
pub fn set_items(conn: &Connection, id: i64, items: &[Item], at: i64) -> rusqlite::Result<Option<Vec<Item>>> {
    let tx = conn.unchecked_transaction()?;
    if tx.execute("UPDATE watchlists SET updated_at = ?2 WHERE id = ?1", params![id, at])? == 0 {
        return Ok(None);
    }
    tx.execute("DELETE FROM watchlist_items WHERE watchlist_id = ?1", [id])?;
    for (position, item) in items.iter().filter(|i| matches!(i.kind.as_str(), "film" | "series") && !i.key.is_empty()).enumerate() {
        tx.execute("INSERT OR IGNORE INTO watchlist_items(watchlist_id, position, kind, key) VALUES (?1, ?2, ?3, ?4)", params![id, position as i64, item.kind, item.key])?;
    }
    let kept = items_of(&tx, id)?;
    tx.commit()?;
    Ok(Some(kept))
}

fn named(name: &str) -> Result<(), String> {
    if name.trim().is_empty() { Err("a watchlist needs a name".into()) } else { Ok(()) }
}

#[tauri::command]
pub async fn watchlists_list(app: AppHandle) -> Result<Vec<Watchlist>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    list(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn watchlist_create(app: AppHandle, name: String, description: String) -> Result<Watchlist, String> {
    named(&name)?;
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    create(&conn, &name, &description, now()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn watchlist_update(app: AppHandle, id: i64, name: String, description: String) -> Result<bool, String> {
    named(&name)?;
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    update(&conn, id, &name, &description, now()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn watchlist_delete(app: AppHandle, id: i64) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    delete(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn watchlist_set(app: AppHandle, id: i64, items: Vec<Item>) -> Result<Option<Vec<Item>>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    set_items(&conn, id, &items, now()).map_err(|e| e.to_string())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watchlist_keeps_films_and_series_in_order_each_once() {
        let conn = crate::db::memory();
        conn.execute_batch("INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1);").unwrap();
        let w = create(&conn, " Friday's horror night ", "", 5).unwrap();
        assert_eq!(w.name, "Friday's horror night");
        let item = |kind: &str, key: &str| Item { kind: kind.into(), key: key.into() };
        let kept = set_items(&conn, w.id, &[item("series", "dark"), item("film", "v1"), item("film", "v1"), item("song", "t1")], 6).unwrap().unwrap();
        assert_eq!(kept, [item("series", "dark"), item("film", "v1")]);
        let other = create(&conn, "Other", "", 7).unwrap();
        assert_eq!(list(&conn).unwrap().iter().map(|w| w.id).collect::<Vec<_>>(), [other.id, w.id]);
        assert!(update(&conn, w.id, "Renamed", "x", 8).unwrap());
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(list(&conn).unwrap()[0].items, [item("series", "dark")], "a film that is gone");
        assert!(delete(&conn, w.id).unwrap() && !delete(&conn, w.id).unwrap());
        assert_eq!(set_items(&conn, 99, &[], 9).unwrap(), None);
    }
}
