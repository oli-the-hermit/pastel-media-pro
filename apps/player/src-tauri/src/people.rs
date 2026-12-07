//! The people of the library's titles: who is found by a name, what of theirs is here, and a few words about them
//! (their biography and what they are known for, asked of TMDB when their page is opened and kept like a title's).

use crate::art;
use crate::db::{self, Db};
use crate::library;
use crate::lookup::DAY;
use crate::online::{self, Failure, Http};
use crate::parse;
use crate::privacy::Hidden;
use crate::tmdb::{Kind, Person, Title, Tmdb};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

/// How long what is said of someone is good for.
const GOOD_DAYS: i64 = 30;
const KNOWN: usize = 14;

/// A name as a search compares it. More letters than titles need (`parse::words`, whose keys are kept and can't change).
fn folded(name: &str) -> String {
    let plain: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ā' | 'ă' | 'ą' => 'a',
            'ē' | 'ę' | 'ě' | 'ė' => 'e',
            'ī' | 'ı' | 'į' => 'i',
            'ō' | 'ő' | 'ø' => 'o',
            'ū' | 'ů' | 'ű' => 'u',
            'ć' | 'č' => 'c',
            'ś' | 'š' | 'ş' | 'ș' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            'ń' | 'ň' => 'n',
            'ř' => 'r',
            'ý' | 'ÿ' => 'y',
            'ğ' => 'g',
            'ț' | 'ţ' | 'ť' => 't',
            'đ' | 'ď' => 'd',
            c => c,
        })
        .collect();
    parse::words(&plain).join(" ")
}

/// Writes down who is in a title and who made it.
pub fn keep(conn: &Connection, kind: &str, t: &Title) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM credits WHERE kind = ?1 AND title = ?2", params![kind, t.id as i64])?;
    let mut person = conn.prepare_cached("INSERT INTO people(id, name, folded) VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET name = excluded.name, folded = excluded.folded")?;
    let mut credit = conn.prepare_cached("INSERT OR IGNORE INTO credits(kind, title, person, part) VALUES (?1, ?2, ?3, ?4)")?;
    let mut add = |p: &Person, part: &str| -> rusqlite::Result<()> {
        person.execute(params![p.id as i64, p.name, folded(&p.name)])?;
        credit.execute(params![kind, t.id as i64, p.id as i64, part])?;
        Ok(())
    };
    for p in &t.cast {
        add(p, "cast")?;
    }
    for p in &t.crew {
        add(p, p.role.as_deref().unwrap_or("crew"))?;
    }
    Ok(())
}

/// Once: the people of the answers that were kept before there was a list of them.
pub fn fill(conn: &Connection) {
    const DONE: &str = "people_filled";
    if online::setting(conn, DONE).is_some() {
        return;
    }
    let docs: Vec<(String, String)> = conn
        .prepare("SELECT kind, json FROM tmdb_docs WHERE sub = '' AND kind IN ('movie', 'tv')")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    let Ok(tx) = conn.unchecked_transaction() else { return };
    for (kind, json) in docs {
        if let Ok(t) = serde_json::from_str::<Title>(&json) {
            let _ = keep(&tx, &kind, &t);
        }
    }
    let _ = online::set_setting(&tx, DONE, "1");
    let _ = tx.commit();
}

/// The library's titles by their TMDB number, of one kind: videos' ids for films, keys for series.
pub fn owned(conn: &Connection, kind: &str) -> HashMap<u64, Vec<String>> {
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

/// Someone, and what of theirs is in the library: videos' ids for films, series' keys for series.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersonInfo {
    pub id: u64,
    pub name: String,
    pub face: Option<String>,
    /// What they did in these, the most frequent first: "cast", "Director"…
    pub parts: Vec<String>,
    pub films: Vec<String>,
    pub series: Vec<String>,
}

/// What of someone's is in the library; nothing when nothing is. `out`: the files and series that are not to be
/// named (hidden ones, and files taken out of the library): someone who is in those alone is nobody here.
pub fn of(conn: &Connection, id: u64, out: &Hidden) -> rusqlite::Result<Option<PersonInfo>> {
    let name: Option<String> = conn.query_row("SELECT name FROM people WHERE id = ?1", [id as i64], |r| r.get(0)).optional()?;
    let Some(name) = name else { return Ok(None) };
    // Through the lookups, so only what is here is named.
    let rows: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT c.kind, l.key, c.part FROM credits c JOIN lookups l ON l.external_id = 'tmdb:' || c.title AND l.kind = CASE c.kind WHEN 'movie' THEN 'movie' ELSE 'show' END
             WHERE c.person = ?1 AND l.state IN ('matched', 'chosen')",
        )?
        .query_map([id as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let all = rows.len();
    let rows: Vec<_> = rows.into_iter().filter(|(kind, key, _)| if kind == "movie" { !key.parse().is_ok_and(|id| out.file(id)) } else { !out.series.contains(key) }).collect();
    if rows.is_empty() && all > 0 {
        return Ok(None);
    }
    let mut info = PersonInfo { id, name, face: art::kept(conn, "person", id, "face"), ..Default::default() };
    let mut parts: HashMap<&str, usize> = HashMap::new();
    for (kind, key, part) in &rows {
        *parts.entry(part).or_default() += 1;
        let (list, key) = if kind == "movie" { (&mut info.films, format!("v{key}")) } else { (&mut info.series, key.clone()) };
        if !list.contains(&key) {
            list.push(key);
        }
    }
    let mut parts: Vec<(&str, usize)> = parts.into_iter().collect();
    parts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    info.parts = parts.into_iter().map(|p| p.0.to_string()).collect();
    Ok(Some(info))
}

/// The people of the library whose name has what was typed, those with most titles here first.
pub fn find(conn: &Connection, query: &str, most: usize, out: &Hidden) -> rusqlite::Result<Vec<PersonInfo>> {
    let wanted = folded(query);
    if wanted.chars().count() < 2 {
        return Ok(vec![]);
    }
    // At the start of a word: "reed" finds Oliver Reed, "eed" does not.
    let (start, inside) = (format!("{wanted}%"), format!("% {wanted}%"));
    let ids: Vec<i64> = conn
        .prepare(
            "SELECT p.id FROM people p JOIN credits c ON c.person = p.id JOIN lookups l ON l.external_id = 'tmdb:' || c.title AND l.state IN ('matched', 'chosen')
               AND l.kind = CASE c.kind WHEN 'movie' THEN 'movie' ELSE 'show' END
             WHERE p.folded LIKE ?1 OR p.folded LIKE ?2 GROUP BY p.id ORDER BY count(DISTINCT c.kind || c.title) DESC, p.name LIMIT ?3",
        )?
        // Some of those found may be in nothing that can be named: more are asked for, so the list still fills.
        .query_map(params![start, inside, if out.is_empty() { most } else { most * 5 } as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids.into_iter().filter_map(|id| of(conn, id as u64, out).ok().flatten()).take(most).collect())
}

/// Where the faces of those who have none yet can be had, out of the titles they are in.
fn faces(conn: &Connection, people: &[PersonInfo]) -> Vec<art::Want> {
    let Ok(mut titles) = conn.prepare("SELECT DISTINCT d.json FROM credits c JOIN tmdb_docs d ON d.kind = c.kind AND d.id = c.title AND d.sub = '' WHERE c.person = ?1 LIMIT 3") else {
        return vec![];
    };
    people
        .iter()
        .filter(|p| p.face.is_none())
        .filter_map(|p| {
            let kept: Vec<String> = titles.query_map([p.id as i64], |r| r.get(0)).ok()?.flatten().collect();
            let path = kept.iter().find_map(|json| {
                let t: Title = serde_json::from_str(json).ok()?;
                t.cast.into_iter().chain(t.crew).find(|x| x.id == p.id && x.photo.is_some())?.photo
            })?;
            Some(art::Want { kind: "person", id: p.id, role: "face", path })
        })
        .collect()
}

/// A title someone is known for.
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Known {
    /// movie or tv.
    pub kind: String,
    pub id: u64,
    pub title: String,
    pub year: Option<u16>,
    /// Who they played, or what they did.
    pub part: Option<String>,
    pub poster_path: Option<String>,
    /// The library's: a video's id or a series' key.
    #[serde(skip_deserializing)]
    pub owned: Option<String>,
    /// TMDB's "adult" mark: not listed while NSFW titles are hidden.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adult: bool,
}

/// A few words about someone.
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct About {
    pub name: String,
    pub biography: Option<String>,
    /// "1930-05-31".
    pub born: Option<String>,
    pub died: Option<String>,
    pub birthplace: Option<String>,
    /// "Acting", "Directing".
    pub department: Option<String>,
    pub photo: Option<String>,
    pub known: Vec<Known>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// What someone is known for: what they mostly do, the titles most people voted on first. Not their visits to talk shows.
fn known(v: &Value, department: Option<&str>) -> Vec<Known> {
    const TALK: [u64; 2] = [10767, 10763];
    let Some(credits) = v.get("combined_credits") else { return vec![] };
    let list = |key: &str| credits.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let acts = department.is_none_or(|d| d == "Acting");
    let mut all = if acts { list("cast") } else { list("crew").into_iter().filter(|c| text(c, "department").as_deref() == department).collect() };
    all.retain(|c| {
        let talk = c.get("genre_ids").and_then(Value::as_array).is_some_and(|g| g.iter().filter_map(Value::as_u64).any(|g| TALK.contains(&g)));
        let themselves = text(c, "character").is_some_and(|n| n.to_lowercase().starts_with("self"));
        !talk && !(acts && themselves)
    });
    all.sort_by_key(|c| std::cmp::Reverse(c.get("vote_count").and_then(Value::as_u64).unwrap_or(0)));
    let mut out: Vec<Known> = vec![];
    for c in all {
        let Some(id) = c.get("id").and_then(Value::as_u64) else { continue };
        let kind = text(&c, "media_type").unwrap_or_else(|| "movie".into());
        if !matches!(kind.as_str(), "movie" | "tv") || out.iter().any(|k| k.id == id && k.kind == kind) {
            continue;
        }
        let Some(title) = text(&c, "title").or_else(|| text(&c, "name")) else { continue };
        let date = text(&c, "release_date").or_else(|| text(&c, "first_air_date"));
        out.push(Known {
            year: date.and_then(|d| d.get(..4)?.parse().ok()),
            part: text(&c, "character").or_else(|| text(&c, "job")),
            poster_path: text(&c, "poster_path"),
            adult: c.get("adult").and_then(Value::as_bool).unwrap_or(false),
            kind,
            id,
            title,
            owned: None,
        });
        if out.len() == KNOWN {
            break;
        }
    }
    out
}

/// Asks TMDB about someone. Where the language asked has no biography, the English one.
pub fn ask(tmdb: &Tmdb, id: u64) -> Result<About, Failure> {
    let v = tmdb.person(id, &tmdb.language)?;
    let mut biography = text(&v, "biography");
    if biography.is_none() && !tmdb.language.starts_with("en") {
        biography = text(&tmdb.person(id, "en-US")?, "biography");
    }
    let department = text(&v, "known_for_department");
    Ok(About {
        name: text(&v, "name").unwrap_or_default(),
        biography,
        born: text(&v, "birthday"),
        died: text(&v, "deathday"),
        birthplace: text(&v, "place_of_birth"),
        known: known(&v, department.as_deref()),
        department,
        photo: text(&v, "profile_path"),
    })
}

/// What is kept of someone, and when it came.
fn kept(conn: &Connection, id: u64, language: &str) -> Option<(About, i64)> {
    let (json, at): (String, i64) =
        conn.query_row("SELECT json, fetched_at FROM tmdb_docs WHERE kind = 'person' AND id = ?1 AND sub = '' AND lang = ?2", params![id as i64, language], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()?;
    Some((serde_json::from_str(&json).ok()?, at))
}

/// The same, with what of it is in the library marked.
/// A title that is not to be named (`out`) is one the library does not have.
fn marked(conn: &Connection, mut about: About, out: &Hidden) -> About {
    let (films, series) = (owned(conn, "movie"), owned(conn, "show"));
    if out.no_adult {
        about.known.retain(|k| !k.adult);
    }
    for k in &mut about.known {
        let (here, kind) = if k.kind == "movie" { (&films, "film") } else { (&series, "series") };
        k.owned = here.get(&k.id).and_then(|o| o.iter().find(|key| !out.title(kind, key)).cloned());
    }
    about
}

#[tauri::command]
pub async fn person_get(app: AppHandle, id: u64) -> Result<Option<PersonInfo>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let out = crate::privacy::left_out(&app, &conn);
    of(&conn, id, &out).map_err(|e| e.to_string())
}

/// A few words about someone: what is kept, or asked now. Nothing without a key or a connection.
#[tauri::command]
pub async fn person_about(app: AppHandle, id: u64) -> Result<Option<About>, String> {
    library::ensure_ready(&app)?;
    let here = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let out = crate::privacy::left_out(&app, &conn);
        kept(&conn, id, &online::language(&conn)).map(|(about, at)| (marked(&conn, about, &out), at))
    };
    let fresh = here.as_ref().is_some_and(|(_, at)| *at > db::now() - GOOD_DAYS * DAY);
    if fresh {
        return Ok(here.map(|h| h.0));
    }
    let work = app.clone();
    let asked = tauri::async_runtime::spawn_blocking(move || -> Option<About> {
        let key = online::key("tmdb")?;
        let conn = work.state::<Db>().another().ok()?;
        let http = Http::new();
        let tmdb = Tmdb::new(&http, key, online::language(&conn));
        let about = ask(&tmdb, id).ok()?;
        let json = serde_json::to_string(&about).ok()?;
        conn.execute("INSERT OR REPLACE INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('person', ?1, '', ?2, ?3, ?4)", params![id as i64, tmdb.language, json, db::now()]).ok()?;
        if let Some(path) = about.photo.clone() {
            art::want(&work, vec![art::Want { kind: "person", id, role: "face", path }]);
        }
        let out = crate::privacy::left_out(&work, &conn);
        Some(marked(&conn, about, &out))
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(asked.or(here.map(|h| h.0)))
}

/// The page on the web of a title someone is known for, for one the library does not have: IMDb's, by the number
/// kept of the title or asked from TMDB now (`tmdb`: nothing without a key); TMDB's own page when there is none.
/// Only a title's kind and number come from the window: no address does.
pub fn page_of(conn: &Connection, tmdb: Option<&Tmdb>, kind: &str, id: u64) -> Result<String, String> {
    let which = match kind {
        "movie" => Kind::Movie,
        "tv" => Kind::Show,
        _ => return Err("not a film or a series".into()),
    };
    let kept: Option<String> = conn.query_row("SELECT json FROM tmdb_docs WHERE kind = ?1 AND id = ?2 AND sub = ''", params![kind, id as i64], |r| r.get(0)).optional().ok().flatten();
    let known = kept.and_then(|json| serde_json::from_str::<Title>(&json).ok()).and_then(|t| t.imdb_id);
    let imdb = known.or_else(|| tmdb.and_then(|t| t.imdb_id(which, id).ok().flatten())).filter(|i| crate::tmdb::is_imdb_id(i));
    Ok(match imdb {
        Some(imdb) => format!("https://www.imdb.com/title/{imdb}/"),
        None => format!("https://www.themoviedb.org/{kind}/{id}"),
    })
}

/// The same, asked the way the window asks: with the person's key when there is one.
pub async fn known_page(app: AppHandle, kind: String, id: u64) -> Result<String, String> {
    library::ensure_ready(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let conn = app.state::<Db>().another()?;
        let http = Http::new();
        let tmdb = online::key("tmdb").map(|key| Tmdb::new(&http, key, online::language(&conn)));
        page_of(&conn, tmdb.as_ref(), &kind, id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Opens that page in the computer's own browser.
#[tauri::command]
pub async fn known_page_open(app: AppHandle, kind: String, id: u64) -> Result<(), String> {
    // In Big Picture the browser would open under the window (the page says so instead of asking).
    if crate::tv::is_on(&app) {
        return Err("Big Picture is on".into());
    }
    let url = known_page(app, kind, id).await?;
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Streaming's search: the people whose name has what was typed.
#[tauri::command]
pub async fn people_find(app: AppHandle, query: String) -> Result<Vec<PersonInfo>, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let out = crate::privacy::left_out(&app, &conn);
    let people = find(&conn, &query, 12, &out).map_err(|e| e.to_string())?;
    art::want(&app, faces(&conn, &people));
    Ok(people)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;

    fn person(id: u64, name: &str, role: &str) -> Person {
        Person { id, name: name.into(), role: Some(role.into()), photo: None }
    }

    #[test]
    fn faces_are_asked_for_where_a_title_has_one() {
        let conn = library();
        let with = |id: u64, photo: &str| Person { photo: Some(photo.into()), ..person(id, "Akira Kurosawa", "Director") };
        keep(&conn, "movie", &Title { id: 13, crew: vec![with(2, "/k.jpg")], ..Default::default() }).unwrap();
        let doc = |t: Title| conn.execute("INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', ?1, '', 'en', ?2, 1)", params![t.id as i64, serde_json::to_string(&t).unwrap()]).unwrap();
        doc(Title { id: 10, crew: vec![person(2, "Akira Kurosawa", "Director")], ..Default::default() });
        doc(Title { id: 13, crew: vec![with(2, "/k.jpg")], ..Default::default() });
        let found = find(&conn, "kurosawa", 5, &Hidden::default()).unwrap();
        let wants = faces(&conn, &found);
        assert_eq!(wants.iter().map(|w| (w.id, w.role, w.path.as_str())).collect::<Vec<_>>(), [(2, "face", "/k.jpg")]);
        assert!(faces(&conn, &find(&conn, "mifune", 5, &Hidden::default()).unwrap()).is_empty(), "nothing has one");
    }

    fn library() -> Connection {
        let conn = db::memory();
        let film = Title { id: 10, title: "Yojimbo".into(), cast: vec![person(1, "Toshirō Mifune", "Sanjuro")], crew: vec![person(2, "Akira Kurosawa", "Director"), person(2, "Akira Kurosawa", "Screenplay")], ..Default::default() };
        let other = Title { id: 11, title: "Ran".into(), cast: vec![person(3, "Tatsuya Nakadai", "Hidetora")], crew: vec![person(2, "Akira Kurosawa", "Director")], ..Default::default() };
        let away = Title { id: 12, title: "Away".into(), cast: vec![person(4, "Not Here", "x")], ..Default::default() };
        for t in [&film, &other, &away] {
            keep(&conn, "movie", t).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'video', 1, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:10', 1), ('movie', '2', 'chosen', 'tmdb:11', 1);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn someone_is_found_by_the_start_of_a_name_with_what_of_theirs_is_here() {
        let conn = library();
        let names = |q: &str| find(&conn, q, 10, &Hidden::default()).unwrap().into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names("toshiro"), ["Toshirō Mifune"], "accents don't count");
        assert_eq!(names("kuro"), ["Akira Kurosawa"]);
        assert_eq!(names("rosawa"), Vec::<String>::new());
        assert_eq!(names("not here"), Vec::<String>::new(), "only people of titles that are here");
        assert_eq!(names("a"), Vec::<String>::new());
        let director = of(&conn, 2, &Hidden::default()).unwrap().unwrap();
        let mut films = director.films.clone();
        films.sort();
        assert_eq!((films, director.parts), (vec!["v1".to_string(), "v2".into()], vec!["Director".to_string(), "Screenplay".into()]));
        assert_eq!(of(&conn, 99, &Hidden::default()).unwrap(), None);
        // A hidden film is not theirs here; someone who is in hidden titles alone is nobody, and is not found
        let one = Hidden { files: [1].into(), ..Default::default() };
        assert_eq!(of(&conn, 2, &one).unwrap().unwrap().films, ["v2"]);
        let both = Hidden { files: [1, 2].into(), ..Default::default() };
        assert_eq!(of(&conn, 2, &both).unwrap(), None);
        assert_eq!(find(&conn, "kuro", 10, &both).unwrap(), vec![]);
        assert_eq!(find(&conn, "kuro", 10, &one).unwrap().len(), 1);
        // Asked again, a title's people are what TMDB says now
        keep(&conn, "movie", &Title { id: 11, cast: vec![person(5, "Someone New", "x")], ..Default::default() }).unwrap();
        assert_eq!(of(&conn, 2, &Hidden::default()).unwrap().unwrap().films, ["v1"]);
    }

    #[test]
    fn the_people_of_answers_kept_before_are_filled_in_once() {
        let conn = db::memory();
        conn.execute("INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', 10, '', 'en-US', ?1, 1), ('tv', 10, 's1', 'en-US', '[]', 1)", [r#"{"id":10,"title":"T","cast":[{"id":1,"name":"Someone"}]}"#]).unwrap();
        fill(&conn);
        let n = |conn: &Connection| conn.query_row("SELECT count(*) FROM credits", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n(&conn), 1);
        conn.execute("DELETE FROM credits", []).unwrap();
        fill(&conn);
        assert_eq!(n(&conn), 0);
    }

    #[test]
    fn a_few_words_about_someone_are_read() {
        let fake = Fake::start(vec![
            ("/person/2?language=es-ES&append_to_response=combined_credits&api_key=k", 200, br#"{"name":"Akira Kurosawa","biography":"","birthday":"1910-03-23","deathday":"1998-09-06","place_of_birth":"Tokyo","known_for_department":"Directing","profile_path":"/k.jpg",
                "combined_credits":{"cast":[{"id":90,"media_type":"movie","title":"An interview","character":"Self","vote_count":999}],
                "crew":[{"id":10,"media_type":"movie","title":"Yojimbo","release_date":"1961-04-25","department":"Directing","job":"Director","vote_count":1500,"poster_path":"/y.jpg"},
                        {"id":10,"media_type":"movie","title":"Yojimbo","department":"Writing","job":"Screenplay","vote_count":1500},
                        {"id":11,"media_type":"movie","title":"Seven Samurai","release_date":"1954-04-26","department":"Directing","job":"Director","vote_count":3500}]}}"#.to_vec()),
            ("/person/2?language=en-US&append_to_response=combined_credits&api_key=k", 200, br#"{"name":"Akira Kurosawa","biography":"A Japanese filmmaker."}"#.to_vec()),
            ("/person/3", 200, br#"{"name":"An Actor","known_for_department":"Acting","combined_credits":{"cast":[
                {"id":1,"media_type":"tv","name":"A talk show","genre_ids":[10767],"vote_count":9000},{"id":2,"media_type":"movie","title":"As himself","character":"Self (archive)","vote_count":8000},
                {"id":3,"media_type":"tv","name":"A series","first_air_date":"2010-01-01","character":"Hero","vote_count":7000}],"crew":[]}}"#.to_vec()),
        ]);
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: String::new(), key: "k".into(), language: "es-ES".into() };
        let about = ask(&tmdb, 2).unwrap();
        assert_eq!((about.biography.as_deref(), about.birthplace.as_deref(), about.department.as_deref()), (Some("A Japanese filmmaker."), Some("Tokyo"), Some("Directing")));
        assert_eq!(about.known.iter().map(|k| (k.title.as_str(), k.year)).collect::<Vec<_>>(), [("Seven Samurai", Some(1954)), ("Yojimbo", Some(1961))], "what they mostly do, the best known first");
        let conn = library();
        assert_eq!(marked(&conn, about, &Hidden::default()).known.iter().map(|k| k.owned.as_deref()).collect::<Vec<_>>(), [Some("v2"), Some("v1")]);
        assert_eq!(ask(&tmdb, 3).unwrap().known.iter().map(|k| k.title.as_str()).collect::<Vec<_>>(), ["A series"]);
    }

    #[test]
    fn a_title_that_is_not_here_has_a_page_on_the_web() {
        let fake = Fake::start(vec![
            ("/movie/603/external_ids?api_key=k", 200, br#"{"id":603,"imdb_id":"tt0133093"}"#.to_vec()),
            ("/tv/70523/external_ids?api_key=k", 200, br#"{"id":70523,"imdb_id":null}"#.to_vec()),
        ]);
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: String::new(), key: "k".into(), language: "en-US".into() };
        let conn = db::memory();
        assert_eq!(page_of(&conn, Some(&tmdb), "movie", 603).unwrap(), "https://www.imdb.com/title/tt0133093/");
        // TMDB knows no number at IMDb, nobody can be asked, or the answer fails: TMDB's own page
        assert_eq!(page_of(&conn, Some(&tmdb), "tv", 70523).unwrap(), "https://www.themoviedb.org/tv/70523");
        assert_eq!(page_of(&conn, None, "movie", 603).unwrap(), "https://www.themoviedb.org/movie/603");
        assert_eq!(page_of(&conn, Some(&tmdb), "movie", 1).unwrap(), "https://www.themoviedb.org/movie/1");
        // What is kept of a title answers without asking
        conn.execute(r#"INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', 949, '', 'en-US', '{"id":949,"imdbId":"tt0113277"}', 1)"#, []).unwrap();
        assert_eq!(page_of(&conn, None, "movie", 949).unwrap(), "https://www.imdb.com/title/tt0113277/");
        // Only a film or a series, by number
        assert!(page_of(&conn, None, "person", 2).is_err() && page_of(&conn, None, "../x", 2).is_err());
    }
}
