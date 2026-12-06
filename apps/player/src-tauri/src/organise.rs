//! A person's own labels and collections, as Pastel Studio Pro has them. A label is a plain name, matched without
//! case; a collection is a named group that can be pinned. A film, a clip or a series can have several of each, and
//! one call sets a label or a collection for several titles (a selection). Watchlists are another thing: lists in an
//! order, to be watched.

use crate::db::{now, Db};
use crate::library;
use crate::watchlists::Item;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager};

/// A name is trimmed, and kept short enough to read on a chip.
const NAME_MAX: usize = 80;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub name: String,
    pub created_at: i64,
    /// When a title last took it.
    pub used_at: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub pinned: bool,
    pub created_at: i64,
    pub used_at: i64,
}

/// A title's label.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tag {
    pub kind: String,
    pub key: String,
    pub label: String,
}

/// A title in a collection.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub collection: i64,
    pub kind: String,
    pub key: String,
    pub added_at: i64,
}

/// Everything a person organised: the labels and collections there are, and which titles have which.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Organise {
    pub labels: Vec<Label>,
    pub collections: Vec<Collection>,
    pub tags: Vec<Tag>,
    pub members: Vec<Member>,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Organise> {
    Ok(Organise {
        labels: conn
            .prepare("SELECT name, created_at, used_at FROM labels ORDER BY name")?
            .query_map([], |r| Ok(Label { name: r.get(0)?, created_at: r.get(1)?, used_at: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?,
        collections: conn
            .prepare("SELECT id, name, pinned, created_at, used_at FROM collections ORDER BY name")?
            .query_map([], |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, pinned: r.get(2)?, created_at: r.get(3)?, used_at: r.get(4)? }))?
            .collect::<rusqlite::Result<_>>()?,
        tags: conn
            .prepare("SELECT t.kind, t.key, l.name FROM title_labels t JOIN labels l ON l.name = t.label ORDER BY t.added_at, t.key")?
            .query_map([], |r| Ok(Tag { kind: r.get(0)?, key: r.get(1)?, label: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?,
        members: conn
            .prepare("SELECT collection_id, kind, key, added_at FROM collection_items ORDER BY added_at, key")?
            .query_map([], |r| Ok(Member { collection: r.get(0)?, kind: r.get(1)?, key: r.get(2)?, added_at: r.get(3)? }))?
            .collect::<rusqlite::Result<_>>()?,
    })
}

/// The same without what is hidden: no hidden label (its name would tell), no hidden title under a label or in a
/// collection, and no collection that holds hidden titles alone (it would stand there empty).
pub fn seen(conn: &Connection, mut all: Organise, hidden: &crate::privacy::Hidden) -> rusqlite::Result<Organise> {
    let unnamed: Vec<String> = conn.prepare("SELECT name FROM labels WHERE hidden = 1")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    all.labels.retain(|l| !unnamed.contains(&l.name));
    all.tags.retain(|t| !unnamed.contains(&t.label) && !hidden.title(&t.kind, &t.key));
    let had: Vec<i64> = all.members.iter().map(|m| m.collection).collect();
    all.members.retain(|m| !hidden.title(&m.kind, &m.key));
    all.collections.retain(|c| !had.contains(&c.id) || all.members.iter().any(|m| m.collection == c.id));
    Ok(all)
}

/// A name as it is kept: trimmed, its spaces single, and not empty.
fn named(name: &str) -> Result<String, String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.chars().count() {
        0 => Err("it needs a name".into()),
        n if n > NAME_MAX => Err("that name is too long".into()),
        _ => Ok(name),
    }
}

fn titles(items: &[Item]) -> impl Iterator<Item = &Item> {
    items.iter().filter(|i| matches!(i.kind.as_str(), "film" | "series") && !i.key.is_empty())
}

/// Gives these titles a label, or takes it from them. A label that is new is made, also with no title to take it.
/// Its name is kept as it was first written ("Noir" stays "Noir" when "noir" is asked for).
pub fn set_label(conn: &Connection, items: &[Item], name: &str, on: bool, at: i64) -> Result<(), String> {
    let name = named(name)?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let run = || -> rusqlite::Result<()> {
        if on {
            tx.execute("INSERT OR IGNORE INTO labels(name, created_at, used_at) VALUES (?1, ?2, ?2)", params![name, at])?;
            for i in titles(items) {
                tx.execute("INSERT OR IGNORE INTO title_labels(kind, key, label, added_at) VALUES (?1, ?2, ?3, ?4)", params![i.kind, i.key, name, at])?;
            }
            if titles(items).next().is_some() {
                tx.execute("UPDATE labels SET used_at = ?2 WHERE name = ?1", params![name, at])?;
            }
        } else {
            for i in titles(items) {
                tx.execute("DELETE FROM title_labels WHERE kind = ?1 AND key = ?2 AND label = ?3", params![i.kind, i.key, name])?;
            }
        }
        Ok(())
    };
    run().map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

/// Another name for a label, on every title that has it. Another label has that name already: an error (only its
/// own letters' case may change).
pub fn rename_label(conn: &Connection, name: &str, to: &str) -> Result<(), String> {
    let to = named(to)?;
    let known: Option<String> = conn.query_row("SELECT name FROM labels WHERE name = ?1", [name], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    let Some(known) = known else { return Err("no such label".into()) };
    let taken: Option<String> = conn.query_row("SELECT name FROM labels WHERE name = ?1", [&to], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    if taken.is_some_and(|t| t.to_lowercase() != known.to_lowercase()) {
        return Err("a label has that name already".into());
    }
    conn.execute("UPDATE labels SET name = ?2 WHERE name = ?1", params![known, to]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn delete_label(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM labels WHERE name = ?1", [name])? > 0)
}

fn free(conn: &Connection, name: &str, but: Option<i64>) -> Result<(), String> {
    let taken: Option<i64> = conn.query_row("SELECT id FROM collections WHERE name = ?1", [name], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    if taken.is_some_and(|id| Some(id) != but) { Err("a collection has that name already".into()) } else { Ok(()) }
}

pub fn create_collection(conn: &Connection, name: &str, at: i64) -> Result<Collection, String> {
    let name = named(name)?;
    free(conn, &name, None)?;
    conn.execute("INSERT INTO collections(name, created_at, used_at) VALUES (?1, ?2, ?2)", params![name, at]).map_err(|e| e.to_string())?;
    Ok(Collection { id: conn.last_insert_rowid(), name, pinned: false, created_at: at, used_at: at })
}

/// A collection's name, and whether it is pinned.
pub fn update_collection(conn: &Connection, id: i64, name: &str, pinned: bool) -> Result<bool, String> {
    let name = named(name)?;
    free(conn, &name, Some(id))?;
    conn.execute("UPDATE collections SET name = ?2, pinned = ?3 WHERE id = ?1", params![id, name, pinned]).map(|n| n > 0).map_err(|e| e.to_string())
}

pub fn delete_collection(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM collections WHERE id = ?1", [id])? > 0)
}

/// Puts these titles in a collection, or takes them out of it.
pub fn set_collection(conn: &Connection, id: i64, items: &[Item], on: bool, at: i64) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let run = || -> rusqlite::Result<bool> {
        if tx.execute("UPDATE collections SET used_at = CASE WHEN ?3 THEN ?2 ELSE used_at END WHERE id = ?1", params![id, at, on])? == 0 {
            return Ok(false);
        }
        for i in titles(items) {
            if on {
                tx.execute("INSERT OR IGNORE INTO collection_items(collection_id, kind, key, added_at) VALUES (?1, ?2, ?3, ?4)", params![id, i.kind, i.key, at])?;
            } else {
                tx.execute("DELETE FROM collection_items WHERE collection_id = ?1 AND kind = ?2 AND key = ?3", params![id, i.kind, i.key])?;
            }
        }
        Ok(true)
    };
    if !run().map_err(|e| e.to_string())? {
        return Err("no such collection".into());
    }
    tx.commit().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn organise_list(app: AppHandle) -> Result<Organise, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let all = list(&conn).map_err(|e| e.to_string())?;
    if crate::privacy::shown(&app) {
        return Ok(all);
    }
    let hidden = crate::privacy::hidden(&app, &conn);
    seen(&conn, all, &hidden).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn label_set(app: AppHandle, items: Vec<Item>, name: String, on: bool) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    set_label(&conn, &items, &name, on, now())
}

#[tauri::command]
pub async fn label_rename(app: AppHandle, name: String, to: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    rename_label(&conn, &name, &to)
}

#[tauri::command]
pub async fn label_delete(app: AppHandle, name: String) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    delete_label(&conn, &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn collection_create(app: AppHandle, name: String) -> Result<Collection, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    create_collection(&conn, &name, now())
}

#[tauri::command]
pub async fn collection_update(app: AppHandle, id: i64, name: String, pinned: bool) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    update_collection(&conn, id, &name, pinned)
}

#[tauri::command]
pub async fn collection_delete(app: AppHandle, id: i64) -> Result<bool, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    delete_collection(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn collection_set(app: AppHandle, id: i64, items: Vec<Item>, on: bool) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    set_collection(&conn, id, &items, on, now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, key: &str) -> Item {
        Item { kind: kind.into(), key: key.into() }
    }

    fn tags(conn: &Connection) -> Vec<(String, String)> {
        list(conn).unwrap().tags.into_iter().map(|t| (t.key, t.label)).collect()
    }

    #[test]
    fn a_label_is_set_for_several_titles_in_one_call_and_matched_without_case() {
        let conn = crate::db::memory();
        let both = [item("film", "v1"), item("series", "dark"), item("song", "t9"), item("film", "")];
        set_label(&conn, &both, "  Film   noir ", true, 10).unwrap();
        // Only titles take a label: a film or a clip by its file, a series by its key
        assert_eq!(tags(&conn), [("dark".to_string(), "Film noir".to_string()), ("v1".to_string(), "Film noir".to_string())]);
        // Asked for in other letters, it is the same label, named as it was first written
        set_label(&conn, &[item("film", "v2")], "FILM NOIR", true, 20).unwrap();
        set_label(&conn, &[item("film", "v1")], "film noir", true, 30).unwrap();
        let all = list(&conn).unwrap();
        assert_eq!(all.labels, [Label { name: "Film noir".into(), created_at: 10, used_at: 30 }]);
        assert_eq!(all.tags.len(), 3);

        // Taken from one title, it stays on the others; made with no title, it is there to be picked
        set_label(&conn, &[item("film", "v1")], "film NOIR", false, 40).unwrap();
        set_label(&conn, &[], "To rewatch", true, 50).unwrap();
        assert_eq!(tags(&conn), [("dark".to_string(), "Film noir".to_string()), ("v2".to_string(), "Film noir".to_string())]);
        assert_eq!(list(&conn).unwrap().labels.iter().map(|l| (l.name.as_str(), l.used_at)).collect::<Vec<_>>(), [("Film noir", 30), ("To rewatch", 50)]);
        assert!(set_label(&conn, &both, "   ", true, 60).is_err());
        assert!(set_label(&conn, &both, &"x".repeat(NAME_MAX + 1), true, 60).is_err());
    }

    #[test]
    fn a_label_is_renamed_on_every_title_and_goes_from_them_when_deleted() {
        let conn = crate::db::memory();
        set_label(&conn, &[item("film", "v1"), item("series", "dark")], "noir", true, 1).unwrap();
        set_label(&conn, &[item("film", "v1")], "Kids", true, 2).unwrap();
        rename_label(&conn, "NOIR", "Film noir").unwrap();
        assert_eq!(tags(&conn), [("dark".to_string(), "Film noir".to_string()), ("v1".to_string(), "Film noir".to_string()), ("v1".to_string(), "Kids".to_string())]);
        // Only its own letters' case may meet a name that is taken
        rename_label(&conn, "film noir", "FILM NOIR").unwrap();
        assert!(rename_label(&conn, "Film noir", "kids").is_err());
        assert!(rename_label(&conn, "nothing", "x").is_err());
        assert!(delete_label(&conn, "film noir").unwrap());
        assert_eq!(tags(&conn), [("v1".to_string(), "Kids".to_string())]);
        assert!(!delete_label(&conn, "film noir").unwrap());
    }

    #[test]
    fn a_collection_holds_titles_can_be_pinned_and_renamed_and_takes_its_titles_when_deleted() {
        let conn = crate::db::memory();
        let rainy = create_collection(&conn, " Rainy  day ", 5).unwrap();
        assert_eq!(rainy, Collection { id: rainy.id, name: "Rainy day".into(), pinned: false, created_at: 5, used_at: 5 });
        assert!(create_collection(&conn, "rainy DAY", 6).is_err(), "one of a name, whatever its letters' case");
        let other = create_collection(&conn, "Sunday", 6).unwrap();

        set_collection(&conn, rainy.id, &[item("film", "v1"), item("series", "dark"), item("album", "x")], true, 7).unwrap();
        set_collection(&conn, other.id, &[item("film", "v1")], true, 8).unwrap();
        set_collection(&conn, rainy.id, &[item("film", "v1")], true, 9).unwrap();
        let members = |conn: &Connection| list(conn).unwrap().members.into_iter().map(|m| (m.collection, m.key)).collect::<Vec<_>>();
        // A title can be in several, and is in one once
        assert_eq!(members(&conn), [(rainy.id, "dark".to_string()), (rainy.id, "v1".to_string()), (other.id, "v1".to_string())]);
        set_collection(&conn, rainy.id, &[item("series", "dark")], false, 10).unwrap();
        assert_eq!(members(&conn), [(rainy.id, "v1".to_string()), (other.id, "v1".to_string())]);
        assert!(set_collection(&conn, 999, &[item("film", "v1")], true, 11).is_err());

        assert!(update_collection(&conn, rainy.id, "Rainy days", true).unwrap());
        assert!(update_collection(&conn, rainy.id, "sunday", true).is_err());
        assert!(update_collection(&conn, rainy.id, "RAINY DAYS", true).unwrap(), "its own name in other letters");
        let all = list(&conn).unwrap().collections;
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.pinned, c.used_at)).collect::<Vec<_>>(), [("RAINY DAYS", true, 9), ("Sunday", false, 8)]);

        assert!(delete_collection(&conn, rainy.id).unwrap());
        assert_eq!(members(&conn), [(other.id, "v1".to_string())]);
    }

    #[test]
    fn a_file_that_is_gone_takes_its_labels_and_its_place_in_collections() {
        let conn = crate::db::memory();
        conn.execute_batch("INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'video', 1, 1);").unwrap();
        let c = create_collection(&conn, "Rainy day", 1).unwrap();
        let all = [item("film", "v1"), item("film", "v2"), item("series", "dark")];
        set_label(&conn, &all, "noir", true, 2).unwrap();
        set_collection(&conn, c.id, &all, true, 3).unwrap();
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        let left = list(&conn).unwrap();
        assert_eq!(left.tags.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["dark", "v2"]);
        assert_eq!(left.members.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), ["dark", "v2"]);
        // The label itself stays, to be picked again
        assert_eq!(left.labels.len(), 1);
    }

    #[test]
    fn what_is_hidden_is_not_listed_and_no_name_tells_of_it() {
        let conn = crate::db::memory();
        set_label(&conn, &[item("film", "v1"), item("film", "v2")], "Private", true, 1).unwrap();
        set_label(&conn, &[item("film", "v1"), item("series", "dark")], "Noir", true, 2).unwrap();
        let (mixed, secret, empty) = (create_collection(&conn, "Mixed", 3).unwrap().id, create_collection(&conn, "Secret", 3).unwrap().id, create_collection(&conn, "Empty", 3).unwrap().id);
        set_collection(&conn, mixed, &[item("film", "v1"), item("film", "v3")], true, 4).unwrap();
        set_collection(&conn, secret, &[item("film", "v1"), item("film", "v2")], true, 4).unwrap();
        conn.execute("UPDATE labels SET hidden = 1 WHERE name = 'Private'", []).unwrap();
        let hidden = crate::privacy::Hidden { files: [1, 2].into(), ..Default::default() };
        let all = seen(&conn, list(&conn).unwrap(), &hidden).unwrap();
        assert_eq!(all.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Noir"]);
        assert_eq!(all.tags.iter().map(|t| (t.key.as_str(), t.label.as_str())).collect::<Vec<_>>(), [("dark", "Noir")]);
        // A collection of hidden titles alone would stand there empty; one that was always empty stays
        assert_eq!(all.collections.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Empty", "Mixed"]);
        assert_eq!(all.members.iter().map(|m| (m.collection, m.key.as_str())).collect::<Vec<_>>(), [(mixed, "v3")]);
        let _ = empty;
    }
}
