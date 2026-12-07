//! "Needs a look": titles TMDB had no plain answer for, and matches that are less than sure, with why. And what is
//! known of one title beyond its tile: who made it, what it belongs to, what else is like it here.

use crate::art::{self, Want};
use crate::db::Db;
use crate::edits::{self, Edits};
use crate::lookup;
use crate::privacy::Hidden;
use crate::tmdb::Kind;
use crate::{library, online_work, people};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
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

const MOVIES: &str = "FROM lookups l JOIN files f ON l.kind = 'movie' AND l.key = CAST(f.id AS TEXT) AND f.missing = 0 AND f.removed_at IS NULL JOIN videos v ON v.file_id = f.id
     LEFT JOIN overrides o ON o.file_id = f.id LEFT JOIN metadata m ON m.file_id = f.id AND m.source = 'tmdb'
     WHERE l.seen_ok = 0 AND (l.state = 'none' OR (l.state = 'matched' AND l.look = 1)) AND COALESCE(o.kind, 'movie') = 'movie'";

/// A series is listed while it has episodes: its key is how the library groups them, so the window's list decides that.
const SHOWS: &str = "FROM lookups l LEFT JOIN shows s ON s.key = l.key AND s.source = 'tmdb' WHERE l.kind = 'show' AND l.seen_ok = 0 AND (l.state = 'none' OR (l.state = 'matched' AND l.look = 1))";

pub fn count(conn: &Connection) -> u64 {
    let of = |from: &str| conn.query_row(&format!("SELECT count(*) {from}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
    of(MOVIES) + of(SHOWS)
}

/// The same count without what is hidden: a number must not say that something is not shown.
pub fn count_but(conn: &Connection, hidden: &Hidden) -> u64 {
    if hidden.is_empty() {
        return count(conn);
    }
    let films: Vec<i64> = conn.prepare(&format!("SELECT f.id {MOVIES}")).and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    let shows: Vec<String> = conn.prepare(&format!("SELECT l.key {SHOWS}")).and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    (films.iter().filter(|id| !hidden.file(**id)).count() + shows.iter().filter(|key| !hidden.series.contains(*key)).count()) as u64
}

fn reasons(json: Option<String>) -> Vec<String> {
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Those to look at: the unsure matches, then what nothing was found for, each by name. Not the hidden ones.
pub fn list(conn: &Connection, hidden: &Hidden) -> rusqlite::Result<Vec<Look>> {
    let mut out: Vec<Look> = conn
        .prepare(&format!("SELECT f.path, l.state, l.reasons, m.title, m.year, v.poster, f.id {MOVIES}"))?
        .query_map([], |r| {
            let (path, state): (String, String) = (r.get(0)?, r.get(1)?);
            let matched = state == "matched";
            if hidden.file(r.get(6)?) {
                return Ok(None);
            }
            Ok(Some(Look {
                kind: "movie".into(),
                name: std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                key: path,
                found: if matched { r.get(3)? } else { None },
                year: if matched { r.get(4)? } else { None },
                poster: r.get(5)?,
                reasons: reasons(r.get(2)?),
            }))
        })?
        .collect::<rusqlite::Result<Vec<Option<Look>>>>()?
        .into_iter()
        .flatten()
        .collect();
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
    out.extend(shows.into_iter().filter(|s| !hidden.series.contains(&s.key)));
    out.sort_by(|a, b| (a.found.is_none(), a.name.to_lowercase()).cmp(&(b.found.is_none(), b.name.to_lowercase())));
    Ok(out)
}

#[tauri::command]
pub async fn look_list(app: AppHandle) -> Result<Vec<Look>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let hidden = crate::privacy::hidden(&app, &conn);
    list(&conn, &hidden).map_err(|e| e.to_string())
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
    /// The saga a film is of (TMDB's collection), by its name as it is shown.
    pub saga: Option<String>,
    /// Films of the library in the same saga, and films or series of it that are like this one: ids of videos
    /// ("v12") for films, series' keys for series.
    pub in_saga: Vec<String>,
    pub similar: Vec<String>,
    /// Its name as it is drawn, and a large backdrop: pictures' hashes, once they were fetched. The large one belongs to
    /// `backdrop_of`, TMDB's usual one: another backdrop on the page is the person's own, and stays.
    pub logo: Option<String>,
    /// light, dark or mixed: where it can be seen.
    pub logo_tone: Option<String>,
    /// The logo is one the person picked themselves (Choose pictures): it shows even over a name of their own.
    pub logo_own: bool,
    pub backdrop: Option<String>,
    pub backdrop_of: Option<String>,
    /// Its match wants a person's look, and why.
    pub look: bool,
    pub reasons: Vec<String>,
}

/// What is known of a title, and the pictures of it that are still to be fetched.
pub fn info(conn: &Connection, kind: &str, key: &str) -> rusqlite::Result<Option<(TitleInfo, Vec<Want>)>> {
    let row: Option<(Option<String>, bool, Option<String>)> = conn
        .query_row("SELECT external_id, look = 1 AND seen_ok = 0 AND state = 'matched', reasons FROM lookups WHERE kind = ?1 AND key = ?2", [kind, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((external, look, why)) = row else { return Ok(None) };
    let which = if kind == "movie" { Kind::Movie } else { Kind::Show };
    let Some(t) = external.as_deref().and_then(|e| e.strip_prefix("tmdb:")?.parse().ok()).and_then(|n| lookup::doc(conn, which, n)) else { return Ok(None) };
    let here = people::owned(conn, kind);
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
        logo_own: false,
        backdrop,
        backdrop_of,
        similar: t.similar.iter().filter_map(|id| here.get(id)).flatten().cloned().collect(),
        in_saga: in_collection,
        saga: t.collection.map(|c| crate::library::saga_name(&c.1)),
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

/// What the person wrote or picked for a title themselves, over what TMDB says of it. A title TMDB doesn't know has
/// these alone: its tagline, its logo.
pub fn own(conn: &Connection, found: Option<(TitleInfo, Vec<Want>)>, edits: &Edits) -> Option<(TitleInfo, Vec<Want>)> {
    // A picked logo shows while its file is kept; TMDB's meanwhile.
    let logo = edits
        .get("logo")
        .and_then(|e| Some((e.value.clone()?, e.tone.clone())))
        .filter(|(hash, _)| conn.query_row("SELECT 1 FROM images WHERE hash = ?1", [hash], |_| Ok(())).is_ok());
    const WORDS: [&str; 3] = ["original_title", "tagline", "certification"];
    if found.is_none() && logo.is_none() && !WORDS.iter().any(|f| edits.contains_key(*f)) {
        return None;
    }
    let (mut t, mut wants) = found.unwrap_or_default();
    for (field, slot) in WORDS.into_iter().zip([&mut t.original_title, &mut t.tagline, &mut t.certification]) {
        if edits.contains_key(field) {
            *slot = edits::words(edits, field).map(String::from);
        }
    }
    if let Some((hash, tone)) = logo {
        (t.logo, t.logo_tone, t.logo_own) = (Some(hash), tone, true);
        wants.retain(|w| w.role != "logo");
    }
    Some((t, wants))
}

/// A title's edits, by the key its lookup has: a film's file, a series' key.
pub fn edits_of(conn: &Connection, kind: &str, row: &str) -> rusqlite::Result<Edits> {
    match (kind, row.parse::<i64>()) {
        ("movie", Ok(id)) => edits::of_files(conn, &library::files_of_film(conn, id)?),
        _ => edits::of_series(conn, row),
    }
}

#[tauri::command]
pub async fn title_get(app: AppHandle, kind: String, key: String) -> Result<Option<TitleInfo>, String> {
    library::ensure_ready(&app)?;
    let found = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let row = row_key(&conn, &kind, &key)?;
        let found = info(&conn, &kind, &row).map_err(|e| e.to_string())?;
        own(&conn, found, &edits_of(&conn, &kind, &row).map_err(|e| e.to_string())?)
    };
    Ok(found.map(|(title, wants)| {
        art::want(&app, wants);
        title
    }))
}

/// What is known of one episode beyond its row: when it aired, who is in it, who made it, and what its season is called.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeInfo {
    /// "2017-12-01", as TMDB writes it.
    pub air_date: Option<String>,
    pub guests: Vec<Credit>,
    /// Its director and writers.
    pub crew: Vec<Credit>,
    pub season_name: Option<String>,
}

/// One episode as TMDB lists it in its season, the faces still to fetch, and whether the season was kept before
/// guests were read (it is asked again then, once). `season` and `number` are the file's own; where TMDB counts them
/// otherwise the place it was given is used (`episode_map`).
pub fn episode(conn: &Connection, key: &str, file_id: i64, season: Option<u32>, number: Option<u32>) -> rusqlite::Result<Option<(EpisodeInfo, Vec<Want>, bool)>> {
    let external: Option<String> = conn.query_row("SELECT external_id FROM lookups WHERE kind = 'show' AND key = ?1 AND state IN ('matched', 'chosen')", [key], |r| r.get(0)).optional()?.flatten();
    let Some(show) = external.as_deref().and_then(|e| e.strip_prefix("tmdb:")?.parse::<u64>().ok()) else { return Ok(None) };
    let placed: Option<(u32, u32)> = conn.query_row("SELECT season, number FROM episode_map WHERE file_id = ?1", [file_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((season, number)) = placed.or_else(|| Some((season.unwrap_or(1), number?))) else { return Ok(None) };
    let json: Option<String> = conn.query_row("SELECT json FROM tmdb_docs WHERE kind = 'tv' AND id = ?1 AND sub = ?2", params![show as i64, format!("s{season}")], |r| r.get(0)).optional()?;
    let Some(json) = json else { return Ok(None) };
    let listed: Vec<crate::tmdb::Episode> = serde_json::from_str(&json).unwrap_or_default();
    let Some(e) = listed.into_iter().find(|e| e.number == number) else { return Ok(None) };
    let mut wants = vec![];
    let guests = e
        .guests
        .iter()
        .map(|p| {
            let face = art::kept(conn, "person", p.id, "face");
            if let (None, Some(path)) = (&face, &p.photo) {
                wants.push(Want { kind: "person", id: p.id, role: "face", path: path.clone() });
            }
            Credit { id: p.id, name: p.name.clone(), role: p.role.clone(), face }
        })
        .collect();
    let season_name = lookup::doc(conn, Kind::Show, show).and_then(|t| t.seasons.into_iter().find(|s| s.number == season)?.name);
    let info = EpisodeInfo { air_date: e.air_date, guests, crew: e.crew.iter().map(|p| Credit { id: p.id, name: p.name.clone(), role: p.role.clone(), face: None }).collect(), season_name };
    Ok(Some((info, wants, !json.contains("\"guests\""))))
}

/// The series whose seasons were asked for again this session, for their guests.
static ASKED_AGAIN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// What an episode's page shows beyond its row (`path` is its file's); nothing for a series TMDB doesn't know.
#[tauri::command]
pub async fn episode_get(app: AppHandle, path: String) -> Result<Option<EpisodeInfo>, String> {
    let lib = library::library_get(app.clone()).await?;
    let Some((key, e)) = lib.series.iter().find_map(|s| Some((s.key.clone(), s.episodes.iter().find(|e| e.path == path || e.files().iter().any(|f| f.path == path))?))) else { return Ok(None) };
    let Some(file_id) = edits::file_id(&e.id) else { return Ok(None) };
    let (found, old) = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        match episode(&conn, &key, file_id, e.season, e.episode).map_err(|e| e.to_string())? {
            Some((info, wants, old)) => {
                // A season kept before guests were read is asked for again, by the series' number: once a session,
                // since the page asks here again each time the library changes, and an answer may be a while.
                let old = old && {
                    let mut asked = ASKED_AGAIN.lock().unwrap_or_else(|e| e.into_inner());
                    !asked.contains(&key) && {
                        asked.push(key.clone());
                        true
                    }
                };
                if old {
                    lookup::ask_again(&conn, "show", &key);
                }
                (Some((info, wants)), old)
            }
            None => (None, false),
        }
    };
    if old {
        online_work::restart(&app);
    }
    Ok(found.map(|(info, wants)| {
        art::want(&app, wants);
        info
    }))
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
        let names = |conn: &Connection| list(conn, &Hidden::default()).unwrap().into_iter().map(|l| (l.name, l.found, l.reasons.len())).collect::<Vec<_>>();
        assert_eq!(names(&conn), [("A.mkv".into(), Some("Alpha".into()), 2), ("B.mkv".into(), None, 0), ("dark".into(), None, 0)]);
        assert_eq!(count(&conn), 3);
        // A hidden film or series is not in the list, and the count does not give it away
        let hidden = Hidden { files: conn.prepare("SELECT id FROM files WHERE path LIKE '%A.mkv'").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect(), series: ["dark".to_string()].into(), ..Default::default() };
        assert_eq!(list(&conn, &hidden).unwrap().into_iter().map(|l| l.name).collect::<Vec<_>>(), ["B.mkv"]);
        assert_eq!((count_but(&conn, &hidden), count_but(&conn, &Hidden::default())), (1, 3));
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
        assert_eq!((of.tagline.as_deref(), of.certification.as_deref(), of.saga.as_deref()), (Some("Once."), Some("R"), Some("The saga")));
        assert_eq!((of.in_saga.clone(), of.similar.clone()), (vec!["v3".to_string()], vec!["v3".to_string(), "v4".to_string()]), "only what is here");
        assert_eq!(of.cast, [Credit { id: 1, name: "Someone".into(), role: Some("Hero".into()), face: None }]);
        assert_eq!((of.look, of.reasons.len()), (true, 2));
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

    #[test]
    fn an_episode_knows_when_it_aired_and_who_is_in_it() {
        let conn = library();
        conn.execute_batch(
            r#"UPDATE lookups SET state = 'matched', external_id = 'tmdb:70' WHERE kind = 'show';
               INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES
                 ('tv', 70, '', 'en-US', '{"id":70,"title":"Dark","seasons":[{"number":1,"name":"Season One"},{"number":2,"name":"The second cycle"}]}', 1),
                 ('tv', 70, 's1', 'en-US', '[{"season":1,"number":1,"name":"Secrets","airDate":"2017-12-01","guests":[{"id":5,"name":"A Guest","role":"The stranger","photo":"/g.jpg"},{"id":6,"name":"Another"}],"crew":[{"id":7,"name":"B. Odar","role":"Director"}]},{"season":1,"number":2,"name":"Lies","guests":[],"crew":[]}]', 1),
                 ('tv', 70, 's2', 'en-US', '[{"season":2,"number":3,"name":"Ghosts","airDate":"2019-06-21"}]', 1);
               INSERT INTO art(kind, id, role, hash) VALUES ('person', 6, 'face', 'hf');"#,
        )
        .unwrap();
        let (of, wants, old) = episode(&conn, "dark", 3, Some(1), Some(1)).unwrap().unwrap();
        assert_eq!((of.air_date.as_deref(), of.season_name.as_deref(), old), (Some("2017-12-01"), Some("Season One"), false));
        assert_eq!(of.guests, [Credit { id: 5, name: "A Guest".into(), role: Some("The stranger".into()), face: None }, Credit { id: 6, name: "Another".into(), role: None, face: Some("hf".into()) }]);
        assert_eq!(of.crew, [Credit { id: 7, name: "B. Odar".into(), role: Some("Director".into()), face: None }]);
        assert_eq!(wants, [Want { kind: "person", id: 5, role: "face", path: "/g.jpg".into() }], "the face that is not here is fetched");
        // A file with no season in its name is taken for the first; one TMDB counts otherwise is where it was put
        assert_eq!(episode(&conn, "dark", 3, None, Some(2)).unwrap().unwrap().0.guests.len(), 0);
        conn.execute("INSERT INTO episode_map(file_id, season, number, how) VALUES (4, 2, 3, 'counted')", []).unwrap();
        let (of, _, old) = episode(&conn, "dark", 4, None, Some(15)).unwrap().unwrap();
        assert_eq!((of.air_date.as_deref(), of.season_name.as_deref(), old), (Some("2019-06-21"), Some("The second cycle"), true), "kept before guests were read");
        // Nothing for an episode TMDB doesn't list, a season that was not fetched, or a series it doesn't know
        assert_eq!(episode(&conn, "dark", 3, Some(1), Some(9)).unwrap(), None);
        assert_eq!(episode(&conn, "dark", 3, Some(5), Some(1)).unwrap(), None);
        assert_eq!(episode(&conn, "other", 3, Some(1), Some(1)).unwrap(), None);
    }
}
