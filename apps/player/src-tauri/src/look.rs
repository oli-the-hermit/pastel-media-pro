//! "Needs a look": titles TMDB had no plain answer for, and matches that are less than sure, with why. And what is
//! known of one title beyond its tile: who made it, what it belongs to, what else is like it here.

use crate::art::{self, Want};
use crate::db::Db;
use crate::lookup;
use crate::tmdb::Kind;
use crate::{library, online_work};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

/// A title that wants a person's look.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// "movie" (`key` is its file's path) or "show" (`key` is the series' key).
    pub kind: String,
    pub key: String,
    /// What its file is called, or the series here.
    pub name: String,
    /// What it was taken for; nothing when nothing was found.
    pub found: Option<String>,
    pub year: Option<u16>,
    pub poster: Option<String>,
    pub reasons: Vec<String>,
}

const MOVIES: &str = "FROM lookups l JOIN files f ON l.kind = 'movie' AND l.key = CAST(f.id AS TEXT) AND f.missing = 0 JOIN videos v ON v.file_id = f.id
     LEFT JOIN overrides o ON o.file_id = f.id LEFT JOIN metadata m ON m.file_id = f.id AND m.source = 'tmdb'
     WHERE l.seen_ok = 0 AND (l.state = 'none' OR (l.state = 'matched' AND l.look = 1)) AND COALESCE(o.kind, 'movie') = 'movie'";

/// A series is listed while it has episodes: its key is how the library groups them, so the window's list decides that.
const SHOWS: &str = "FROM lookups l LEFT JOIN shows s ON s.key = l.key AND s.source = 'tmdb' WHERE l.kind = 'show' AND l.seen_ok = 0 AND (l.state = 'none' OR (l.state = 'matched' AND l.look = 1))";

pub fn count(conn: &Connection) -> u64 {
    let of = |from: &str| conn.query_row(&format!("SELECT count(*) {from}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
    of(MOVIES) + of(SHOWS)
}

fn reasons(json: Option<String>) -> Vec<String> {
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Those to look at: the unsure matches, then what nothing was found for, each by name.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Look>> {
    let mut out: Vec<Look> = conn
        .prepare(&format!("SELECT f.path, l.state, l.reasons, m.title, m.year, v.poster {MOVIES}"))?
        .query_map([], |r| {
            let (path, state): (String, String) = (r.get(0)?, r.get(1)?);
            let matched = state == "matched";
            Ok(Look {
                kind: "movie".into(),
                name: std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                key: path,
                found: if matched { r.get(3)? } else { None },
                year: if matched { r.get(4)? } else { None },
                poster: r.get(5)?,
                reasons: reasons(r.get(2)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let shows: Vec<Look> = conn
        .prepare(&format!("SELECT l.key, l.state, l.reasons, s.title, s.year, s.poster {SHOWS}"))?
        .query_map([], |r| {
            let state: String = r.get(1)?;
            let matched = state == "matched";
            Ok(Look {
                kind: "show".into(),
                key: r.get(0)?,
                name: r.get(0)?,
                found: if matched { r.get(3)? } else { None },
                year: if matched { r.get(4)? } else { None },
                poster: if matched { r.get(5)? } else { None },
                reasons: reasons(r.get(2)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    out.extend(shows);
    out.sort_by(|a, b| (a.found.is_none(), a.name.to_lowercase()).cmp(&(b.found.is_none(), b.name.to_lowercase())));
    Ok(out)
}

#[tauri::command]
pub async fn look_list(app: AppHandle) -> Result<Vec<Look>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    list(&conn).map_err(|e| e.to_string())
}

/// A lookup's key: a film's is its file's id.
fn row_key(conn: &Connection, kind: &str, key: &str) -> Result<String, String> {
    match kind {
        "movie" => library::video_id(conn, key).map(|id| id.to_string()),
        "show" => Ok(key.to_string()),
        _ => Err("no such kind".into()),
    }
}

/// The person looked: it is right as it is (or it has no match and needs none).
#[tauri::command]
pub async fn look_ok(app: AppHandle, kind: String, key: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        conn.execute("UPDATE lookups SET seen_ok = 1 WHERE kind = ?1 AND key = ?2", params![kind, row_key(&conn, &kind, &key)?]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Asks TMDB again about one title, by its number.
#[tauri::command]
pub async fn title_refresh(app: AppHandle, kind: String, key: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        lookup::ask_again(&conn, &kind, &row_key(&conn, &kind, &key)?);
    }
    online_work::restart(&app);
    Ok(())
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    /// TMDB's number of the person.
    pub id: u64,
    pub name: String,
    pub role: Option<String>,
    /// Their face (a picture's hash), once it was fetched.
    pub face: Option<String>,
}

/// What is known of one title, beyond its tile.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TitleInfo {
    pub tagline: Option<String>,
    pub certification: Option<String>,
    pub original_title: Option<String>,
    pub status: Option<String>,
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
    pub studios: Vec<String>,
    pub collection: Option<String>,
    /// Films of the library in the same collection, and films or series of it that are like this one: ids of videos
    /// ("v12") for films, series' keys for series.
    pub in_collection: Vec<String>,
    pub similar: Vec<String>,
    /// Its name as it is drawn, and a large backdrop: pictures' hashes, once they were fetched. The large one belongs to
    /// `backdrop_of`, TMDB's usual one: another backdrop on the page is the person's own, and stays.
    pub logo: Option<String>,
    /// light, dark or mixed: where it can be seen.
    pub logo_tone: Option<String>,
    pub backdrop: Option<String>,
    pub backdrop_of: Option<String>,
    /// Its match wants a person's look, and why.
    pub look: bool,
    pub reasons: Vec<String>,
}

/// The library's films (or series) by their TMDB number.
fn owned(conn: &Connection, kind: &str) -> HashMap<u64, Vec<String>> {
    let rows: Vec<(String, String)> = conn
        .prepare("SELECT key, external_id FROM lookups WHERE kind = ?1 AND state IN ('matched', 'chosen') AND external_id IS NOT NULL")
        .and_then(|mut st| st.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    let mut out: HashMap<u64, Vec<String>> = HashMap::new();
    for (key, external) in rows {
        if let Some(n) = external.strip_prefix("tmdb:").and_then(|n| n.parse().ok()) {
            out.entry(n).or_default().push(if kind == "movie" { format!("v{key}") } else { key });
        }
    }
    out
}

/// What is known of a title, and the pictures of it that are still to be fetched.
pub fn info(conn: &Connection, kind: &str, key: &str) -> rusqlite::Result<Option<(TitleInfo, Vec<Want>)>> {
    let row: Option<(Option<String>, bool, Option<String>)> = conn
        .query_row("SELECT external_id, look = 1 AND seen_ok = 0 AND state = 'matched', reasons FROM lookups WHERE kind = ?1 AND key = ?2", [kind, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((external, look, why)) = row else { return Ok(None) };
    let which = if kind == "movie" { Kind::Movie } else { Kind::Show };
    let Some(t) = external.as_deref().and_then(|e| e.strip_prefix("tmdb:")?.parse().ok()).and_then(|n| lookup::doc(conn, which, n)) else { return Ok(None) };
    let here = owned(conn, kind);
    let word = art::kind_word(which);
    let mut wants = vec![];
    let mut picture = |kind: &'static str, id: u64, role: &'static str, path: Option<&str>| {
        let path = path?;
        let here = art::kept(conn, kind, id, role);
        if here.is_none() {
            wants.push(Want { kind, id, role, path: path.to_string() });
        }
        here
    };
    let logo = picture(word, t.id, "logo", art::logo_of(&t, &crate::online::language(conn)).as_deref());
    // Worth fetching when it is larger than the usual one, or nobody says how large it is.
    let large = t.backdrop_path.as_deref().filter(|p| t.backdrops.iter().find(|b| b.path == *p).is_none_or(|b| b.width > 1280));
    let backdrop = picture(word, t.id, "backdrop", large);
    let cast: Vec<Credit> = t
        .cast
        .iter()
        .enumerate()
        .map(|(i, p)| Credit { id: p.id, name: p.name.clone(), role: p.role.clone(), face: if i < art::FACES { picture("person", p.id, "face", p.photo.as_deref()) } else { None } })
        .collect();
    let backdrop_of: Option<String> = t.backdrop_path.as_ref().and_then(|p| {
        conn.query_row("SELECT hash FROM images WHERE remote = ?1 AND kind = 'backdrop'", [format!("{}{p}", crate::tmdb::BACKDROP)], |r| r.get(0)).optional().ok().flatten()
    });
    let mut in_collection = vec![];
    if let Some((collection, _)) = &t.collection {
        let same: Vec<i64> = conn
            .prepare("SELECT id FROM tmdb_docs WHERE kind = 'movie' AND sub = '' AND id <> ?1 AND json_extract(json, '$.collection[0]') = ?2")?
            .query_map(params![t.id as i64, *collection as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        in_collection.extend(same.iter().filter_map(|id| here.get(&(*id as u64))).flatten().cloned());
    }
    in_collection.sort();
    let logo_tone: Option<String> = conn.query_row("SELECT tone FROM art WHERE kind = ?1 AND id = ?2 AND role = 'logo'", params![word, t.id as i64], |r| r.get(0)).optional()?.flatten();
    let title = TitleInfo {
        logo,
        logo_tone,
        backdrop,
        backdrop_of,
        similar: t.similar.iter().filter_map(|id| here.get(id)).flatten().cloned().collect(),
        in_collection,
        collection: t.collection.map(|c| c.1),
        cast,
        crew: t.crew.iter().map(|p| Credit { id: p.id, name: p.name.clone(), role: p.role.clone(), face: None }).collect(),
        studios: t.studios,
        tagline: t.tagline,
        certification: t.certification,
        original_title: t.original_title,
        status: t.status,
        look,
        reasons: reasons(why),
    };
    Ok(Some((title, wants)))
}

#[tauri::command]
pub async fn title_get(app: AppHandle, kind: String, key: String) -> Result<Option<TitleInfo>, String> {
    library::ensure_ready(&app)?;
    let found = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        info(&conn, &kind, &row_key(&conn, &kind, &key)?).map_err(|e| e.to_string())?
    };
    Ok(found.map(|(title, wants)| {
        art::want(&app, wants);
        title
    }))
}

/// Someone of a cast or crew, and the library's titles they are in: ids of videos for films, series' keys for series.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersonInfo {
    pub name: String,
    pub face: Option<String>,
    pub films: Vec<String>,
    pub series: Vec<String>,
}

pub fn person(conn: &Connection, id: u64) -> rusqlite::Result<Option<PersonInfo>> {
    let rows: Vec<(String, i64, String)> = conn
        .prepare(
            "SELECT d.kind, d.id, MAX(json_extract(p.value, '$.name')) FROM tmdb_docs d,
               (SELECT value FROM json_each(json_array('$.cast', '$.crew'))) part, json_each(d.json, part.value) p
             WHERE d.sub = '' AND json_extract(p.value, '$.id') = ?1 GROUP BY d.kind, d.id",
        )?
        .query_map([id as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let Some(name) = rows.first().map(|r| r.2.clone()) else { return Ok(None) };
    let (films, series) = (owned(conn, "movie"), owned(conn, "show"));
    let of = |kind: &str, here: &HashMap<u64, Vec<String>>| rows.iter().filter(|r| r.0 == kind).filter_map(|r| here.get(&(r.1 as u64))).flatten().cloned().collect();
    Ok(Some(PersonInfo { name, face: art::kept(conn, "person", id, "face"), films: of("movie", &films), series: of("tv", &series) }))
}

#[tauri::command]
pub async fn person_get(app: AppHandle, id: u64) -> Result<Option<PersonInfo>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    person(&conn, id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Connection {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'D:\\F\\A.mkv', 1, 1, 'video', 1, 1), (2, 'D:\\F\\B.mkv', 1, 1, 'video', 1, 1), (3, 'D:\\F\\C.mkv', 1, 1, 'video', 1, 1), (4, 'D:\\F\\D.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, poster) VALUES (1, 'movie', 'A', 'p'), (2, 'movie', 'B', NULL), (3, 'movie', 'C', NULL), (4, 'movie', 'D', NULL);
             INSERT INTO metadata(file_id, source, external_id, title, year, fetched_at) VALUES (1, 'tmdb', 'tmdb:10', 'Alpha', 1999, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at, look, reasons) VALUES ('movie', '1', 'matched', 'tmdb:10', 1, 1, '[\"no-year\",\"several\"]'),
               ('movie', '2', 'none', NULL, 1, 0, NULL), ('movie', '3', 'matched', 'tmdb:12', 1, 0, NULL), ('movie', '4', 'chosen', 'tmdb:13', 1, 1, NULL), ('show', 'dark', 'none', NULL, 1, 0, NULL);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn the_unsure_come_first_and_what_was_looked_at_is_gone() {
        let conn = library();
        let names = |conn: &Connection| list(conn).unwrap().into_iter().map(|l| (l.name, l.found, l.reasons.len())).collect::<Vec<_>>();
        assert_eq!(names(&conn), [("A.mkv".into(), Some("Alpha".into()), 2), ("B.mkv".into(), None, 0), ("dark".into(), None, 0)]);
        assert_eq!(count(&conn), 3);
        conn.execute("UPDATE lookups SET seen_ok = 1 WHERE key IN ('1', 'dark')", []).unwrap();
        assert_eq!(names(&conn).len(), 1);
        // A file the person marked as a clip needs no title
        conn.execute("INSERT INTO overrides(file_id, kind) VALUES (2, 'clip')", []).unwrap();
        assert_eq!(count(&conn), 0);
    }

    #[test]
    fn a_title_knows_what_else_of_it_is_here() {
        let conn = library();
        let doc = |id: u64, collection: u64, similar: &str| format!(r#"{{"id":{id},"title":"T{id}","collection":[{collection},"The saga"],"similar":[{similar}],"tagline":"Once.","certification":"R","cast":[{{"id":1,"name":"Someone","role":"Hero"}}]}}"#);
        for (id, json) in [(10, doc(10, 7, "12,99,13")), (12, doc(12, 7, "")), (13, doc(13, 8, ""))] {
            conn.execute("INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', ?1, '', 'en-US', ?2, 1)", params![id, json]).unwrap();
        }
        let (of, wants) = info(&conn, "movie", "1").unwrap().unwrap();
        assert_eq!(wants.len(), 0, "no picture is named");
        assert_eq!((of.tagline.as_deref(), of.certification.as_deref(), of.collection.as_deref()), (Some("Once."), Some("R"), Some("The saga")));
        assert_eq!((of.in_collection.clone(), of.similar.clone()), (vec!["v3".to_string()], vec!["v3".to_string(), "v4".to_string()]), "only what is here");
        assert_eq!(of.cast, [Credit { id: 1, name: "Someone".into(), role: Some("Hero".into()), face: None }]);
        assert_eq!((of.look, of.reasons.len()), (true, 2));
        let someone = person(&conn, 1).unwrap().unwrap();
        assert_eq!((someone.name.as_str(), someone.films.len(), someone.series.len()), ("Someone", 3, 0), "every film of theirs that is here, each once");
        assert_eq!(person(&conn, 99).unwrap(), None);
        assert_eq!(info(&conn, "movie", "2").unwrap(), None);
        // Its logo, its large backdrop and the faces of its cast are asked for once, and shown when they are here
        conn.execute(
            "UPDATE tmdb_docs SET json = json_set(json, '$.backdropPath', '/b.jpg', '$.logos', json('[{\"path\":\"/l.svg\",\"lang\":\"en\"}]'), '$.cast[0].photo', '/f.jpg', '$.backdrops', json('[{\"path\":\"/b.jpg\",\"width\":3840}]')) WHERE id = 10",
            [],
        )
        .unwrap();
        let wanted = |conn: &Connection| info(conn, "movie", "1").unwrap().unwrap().1.into_iter().map(|w| (w.kind, w.role)).collect::<Vec<_>>();
        assert_eq!(wanted(&conn), [("movie", "logo"), ("movie", "backdrop"), ("person", "face")]);
        conn.execute("INSERT INTO art(kind, id, role, hash) VALUES ('movie', 10, 'logo', 'hl'), ('person', 1, 'face', 'hf')", []).unwrap();
        assert_eq!(wanted(&conn), [("movie", "backdrop")]);
        let (of, _) = info(&conn, "movie", "1").unwrap().unwrap();
        assert_eq!((of.logo.as_deref(), of.cast[0].face.as_deref(), of.backdrop), (Some("hl"), Some("hf"), None));
    }
}
