//! What a person wrote or picked themselves for a title (`file_edits`, `series_edits`): each row is one field of
//! theirs, laid over what was found when the library is read (`apply`). Nothing found online, read from a file or
//! made from a frame replaces it, because none of those ever writes here; deleting the row is "Use automatic".
//!
//! These change what is shown, never what a title is taken for: TMDB is still asked by the name from before
//! (`Library::automatic`, `online_work::pending`). "What is this?" and Find online are what change that.
//!
//! A film's edits are on each of its files, so they stay with any of them and go with the last; a series' are by
//! its key, with one of its episodes as an anchor to find it again when the key changes (`settle`).

use crate::db::{self, Db};
use crate::library::{self, LibSeries, LibVideo, Library, Said};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use tauri::{AppHandle, Manager};

/// A film's and a series' words.
pub const WORDS: [&str; 6] = ["title", "original_title", "year", "tagline", "overview", "certification"];
/// An episode's own, beside its series'.
pub const EPISODE_WORDS: [&str; 2] = ["episode_name", "episode_overview"];
pub const CATEGORIES: &str = "categories";
pub const PICTURES: [&str; 4] = ["poster", "backdrop", "logo", "still"];
const PICTURE_FIELDS: &str = "'poster', 'backdrop', 'logo', 'still'";

/// One field as the person left it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    /// Words, a year in digits, categories as a JSON list, or a picture's hash.
    pub value: Option<String>,
    /// A picture's: where it came from.
    pub source: Option<String>,
    /// A logo's: light, dark or mixed.
    pub tone: Option<String>,
    pub at: i64,
}

/// A title's edits, by field.
pub type Edits = HashMap<String, Edit>;

/// What a title's edited fields were before the edits were laid over them, by field; a list as JSON.
pub type Was = HashMap<String, Option<String>>;

pub fn file_id(video_id: &str) -> Option<i64> {
    video_id.strip_prefix('v')?.parse().ok()
}

/// The files of a film, or of an episode, as the library shows it: its versions and their parts, or itself.
pub fn film_files(m: &LibVideo) -> Vec<i64> {
    m.files().iter().filter_map(|f| file_id(f.id)).collect()
}

/// A film's key in `Library::automatic`, a series' and an episode's.
pub fn film_key(m: &LibVideo) -> String {
    format!("movie:{}", m.id)
}
pub fn series_key(s: &LibSeries) -> String {
    format!("show:{}", s.key)
}
pub fn episode_key(e: &LibVideo) -> String {
    format!("episode:{}", e.id)
}

fn edit(r: &rusqlite::Row, from: usize) -> rusqlite::Result<(String, Edit)> {
    Ok((r.get(from)?, Edit { value: r.get(from + 1)?, source: r.get(from + 2)?, tone: r.get(from + 3)?, at: r.get(from + 4)? }))
}

fn by_file(conn: &Connection) -> rusqlite::Result<HashMap<i64, Edits>> {
    let mut out: HashMap<i64, Edits> = HashMap::new();
    let mut st = conn.prepare("SELECT file_id, field, value, source, tone, edited_at FROM file_edits")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, edit(r, 1)?)))? {
        let (id, (field, e)) = row?;
        out.entry(id).or_default().insert(field, e);
    }
    Ok(out)
}

fn by_series(conn: &Connection) -> rusqlite::Result<HashMap<String, Edits>> {
    let mut out: HashMap<String, Edits> = HashMap::new();
    let mut st = conn.prepare("SELECT key, field, value, source, tone, edited_at FROM series_edits")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, edit(r, 1)?)))? {
        let (key, (field, e)) = row?;
        out.entry(key).or_default().insert(field, e);
    }
    Ok(out)
}

/// A film's edits: of each field, the newest among its files (a file that joined later has none of its own).
fn newest(all: &HashMap<i64, Edits>, ids: &[i64]) -> Edits {
    let mut out = Edits::new();
    for (field, e) in ids.iter().filter_map(|id| all.get(id)).flatten() {
        if out.get(field).is_none_or(|have| e.at > have.at) {
            out.insert(field.clone(), e.clone());
        }
    }
    out
}

/// The edits of a film, by its files.
pub fn of_files(conn: &Connection, ids: &[i64]) -> rusqlite::Result<Edits> {
    let mut all: HashMap<i64, Edits> = HashMap::new();
    let mut st = conn.prepare("SELECT field, value, source, tone, edited_at FROM file_edits WHERE file_id = ?1")?;
    for id in ids {
        all.insert(*id, st.query_map([id], |r| edit(r, 0))?.collect::<rusqlite::Result<_>>()?);
    }
    Ok(newest(&all, ids))
}

pub fn of_series(conn: &Connection, key: &str) -> rusqlite::Result<Edits> {
    conn.prepare("SELECT field, value, source, tone, edited_at FROM series_edits WHERE key = ?1")?.query_map([key], |r| edit(r, 0))?.collect()
}

/// Writes one field of a film or of an episode: on every one of its files.
pub fn set_files(conn: &Connection, ids: &[i64], field: &str, e: &Edit) -> rusqlite::Result<()> {
    let now = db::now();
    for id in ids {
        conn.execute(
            "INSERT OR REPLACE INTO file_edits(file_id, field, value, source, tone, edited_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, field, e.value, e.source, e.tone, now],
        )?;
    }
    Ok(())
}

/// "Use automatic" for one field.
pub fn clear_files(conn: &Connection, ids: &[i64], field: &str) -> rusqlite::Result<()> {
    for id in ids {
        conn.execute("DELETE FROM file_edits WHERE file_id = ?1 AND field = ?2", params![id, field])?;
    }
    Ok(())
}

/// Writes one field of a series. Its anchor is the one its other fields have; `settle` gives it one otherwise.
pub fn set_series(conn: &Connection, key: &str, field: &str, e: &Edit) -> rusqlite::Result<()> {
    let anchor: Option<i64> = conn.query_row("SELECT anchor FROM series_edits WHERE key = ?1 AND anchor IS NOT NULL LIMIT 1", [key], |r| r.get(0)).optional()?;
    conn.execute(
        "INSERT OR REPLACE INTO series_edits(key, field, value, source, tone, edited_at, anchor) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![key, field, e.value, e.source, e.tone, db::now(), anchor],
    )
    .map(|_| ())
}

pub fn clear_series(conn: &Connection, key: &str, field: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM series_edits WHERE key = ?1 AND field = ?2", params![key, field]).map(|_| ())
}

/// Files moved to a title of their own leave the edits of the one they were in (`versions::split`).
pub fn drop_files(conn: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    for id in ids {
        conn.execute("DELETE FROM file_edits WHERE file_id = ?1", [id])?;
    }
    Ok(())
}

/// Files put with another title take its edits, in place of their own (`versions::join`).
pub fn copy_files(conn: &Connection, from: &[i64], to: &[i64]) -> rusqlite::Result<()> {
    let edits = of_files(conn, from)?;
    for id in to.iter().filter(|id| !from.contains(id)) {
        conn.execute("DELETE FROM file_edits WHERE file_id = ?1", [id])?;
        for (field, e) in &edits {
            conn.execute(
                "INSERT INTO file_edits(file_id, field, value, source, tone, edited_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, field, e.value, e.source, e.tone, e.at],
            )?;
        }
    }
    Ok(())
}

/// A series' edits stay with their series. Its key is read from its files' names, so a renamed folder gives it
/// another: the rows follow their anchor, one of its episodes, to the series that episode is in now. With the
/// series gone (its last file left the library, or became a film) they go. A file that can't be found is still
/// in the library, so an unplugged drive loses nothing.
fn settle(conn: &Connection, series: &[LibSeries]) -> rusqlite::Result<()> {
    let rows: Vec<(String, Option<i64>)> =
        conn.prepare("SELECT key, max(anchor) FROM series_edits GROUP BY key")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut home: HashMap<i64, &str> = HashMap::new();
    let mut first: HashMap<&str, i64> = HashMap::new();
    for s in series {
        for id in s.episodes.iter().flat_map(film_files) {
            home.insert(id, &s.key);
            first.entry(&s.key).or_insert(id);
        }
    }
    for (key, anchor) in rows {
        let now_in = anchor.and_then(|a| home.get(&a).copied());
        match (first.get(key.as_str()), now_in) {
            (Some(_), Some(k)) if k == key => {}
            (Some(id), _) => {
                conn.execute("UPDATE series_edits SET anchor = ?2 WHERE key = ?1", params![key, id])?;
            }
            (None, Some(other)) => {
                // What that series already has of its own stays.
                conn.execute("UPDATE OR IGNORE series_edits SET key = ?2 WHERE key = ?1", params![key, other])?;
                conn.execute("DELETE FROM series_edits WHERE key = ?1", [&key])?;
            }
            (None, None) => {
                conn.execute("DELETE FROM series_edits WHERE key = ?1", [&key])?;
            }
        }
    }
    Ok(())
}

/// An edit's words, when it has any.
pub fn words<'a>(edits: &'a Edits, field: &str) -> Option<&'a str> {
    edits.get(field)?.value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// A year as it is kept: four digits a film could have.
pub fn year_of(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|y| (1870..=2100).contains(y))
}

/// Categories as they are kept: a JSON list of keys.
pub fn list_of(json: &str) -> Option<Vec<String>> {
    serde_json::from_str(json).ok()
}

fn json(list: &[String]) -> Option<String> {
    serde_json::to_string(list).ok()
}

/// A text that may be locked as nothing ("no description"): the edit's words, or none.
fn text(edits: &Edits, field: &str, slot: &mut Option<String>, was: &mut Was) {
    if edits.contains_key(field) {
        was.insert(field.to_string(), slot.take());
        *slot = words(edits, field).map(String::from);
    }
}

/// A picked picture over the slot's, while its file is still kept.
fn picture(edits: &Edits, field: &str, kept: &HashSet<String>, slot: &mut Option<String>, was: &mut Was) {
    if let Some(hash) = edits.get(field).and_then(|e| e.value.as_ref()).filter(|h| kept.contains(*h)) {
        was.insert(field.to_string(), slot.replace(hash.clone()));
    }
}

fn year(edits: &Edits, slot: &mut Option<u16>, was: &mut Was) {
    if let Some(y) = words(edits, "year").and_then(year_of) {
        was.insert("year".into(), slot.replace(y).map(|y| y.to_string()));
    }
}

/// The person's list is the whole of it: nothing a genre or a folder says is added.
fn categories(edits: &Edits, slot: &mut Vec<String>, genres: &mut Vec<String>, was: &mut Was) {
    if let Some(list) = edits.get(CATEGORIES).and_then(|e| e.value.as_deref()).and_then(list_of) {
        was.insert(CATEGORIES.into(), json(slot));
        *slot = list;
        genres.clear();
    }
}

/// The person's own age rating is what the shelves filter by too, and their own original title what the search
/// finds (what each was before is the title page's to say: `look.rs own`).
fn own(edits: &Edits, field: &str, slot: &mut Option<String>) {
    if edits.contains_key(field) {
        *slot = words(edits, field).map(String::from);
    }
}

fn film(m: &mut LibVideo, edits: &Edits, kept: &HashSet<String>) -> Was {
    let mut was = Was::new();
    if let Some(title) = words(edits, "title") {
        was.insert("title".into(), Some(std::mem::replace(&mut m.title, title.to_string())));
    }
    year(edits, &mut m.year, &mut was);
    text(edits, "overview", &mut m.overview, &mut was);
    categories(edits, &mut m.categories, &mut m.genres, &mut was);
    own(edits, "certification", &mut m.certification);
    own(edits, "original_title", &mut m.original_title);
    picture(edits, "poster", kept, &mut m.poster, &mut was);
    picture(edits, "backdrop", kept, &mut m.backdrop, &mut was);
    m.said = before(&was, &m.title, m.year);
    was
}

/// What a title was called and its year before the person's own, when they gave it either.
fn before(was: &Was, title: &str, year: Option<u16>) -> Option<Said> {
    if !was.contains_key("title") && !was.contains_key("year") {
        return None;
    }
    Some(Said {
        title: was.get("title").and_then(|t| t.clone()).unwrap_or_else(|| title.to_string()),
        year: match was.get("year") {
            Some(y) => y.as_deref().and_then(year_of),
            None => year,
        },
    })
}

fn series(s: &mut LibSeries, edits: &Edits, kept: &HashSet<String>) -> Was {
    let mut was = Was::new();
    if let Some(title) = words(edits, "title") {
        was.insert("title".into(), Some(std::mem::replace(&mut s.title, title.to_string())));
        for e in &mut s.episodes {
            e.title = s.title.clone();
        }
    }
    year(edits, &mut s.year, &mut was);
    text(edits, "overview", &mut s.overview, &mut was);
    categories(edits, &mut s.categories, &mut s.genres, &mut was);
    own(edits, "certification", &mut s.certification);
    own(edits, "original_title", &mut s.original_title);
    picture(edits, "poster", kept, &mut s.poster, &mut was);
    picture(edits, "backdrop", kept, &mut s.backdrop, &mut was);
    s.said = before(&was, &s.title, s.year);
    was
}

fn episode(e: &mut LibVideo, edits: &Edits, kept: &HashSet<String>) -> Was {
    let mut was = Was::new();
    if let Some(name) = words(edits, "episode_name") {
        was.insert("episode_name".into(), e.episode_title.replace(name.to_string()));
    }
    text(edits, "episode_overview", &mut e.overview, &mut was);
    picture(edits, "still", kept, &mut e.still, &mut was);
    was
}

/// The picked pictures that are still in the cache: one whose file is gone shows the automatic one meanwhile.
fn pictures_kept(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare(&format!(
        "SELECT value FROM file_edits WHERE field IN ({PICTURE_FIELDS}) AND value IN (SELECT hash FROM images)
         UNION SELECT value FROM series_edits WHERE field IN ({PICTURE_FIELDS}) AND value IN (SELECT hash FROM images)"
    ))?
    .query_map([], |r| r.get(0))?
    .collect()
}

/// Lays the person's edits over a library that was just read, and keeps what each edited field was before
/// (`Library::automatic`): what "Use automatic" would bring back, and the name TMDB is asked by.
pub fn apply(conn: &Connection, lib: &mut Library) -> rusqlite::Result<()> {
    settle(conn, &lib.series)?;
    let (files, shows) = (by_file(conn)?, by_series(conn)?);
    lib.automatic.clear();
    if files.is_empty() && shows.is_empty() {
        return Ok(());
    }
    let kept = pictures_kept(conn)?;
    let mut renamed = false;
    for m in &mut lib.movies {
        let edits = newest(&files, &film_files(m));
        if edits.is_empty() {
            continue;
        }
        let was = film(m, &edits, &kept);
        renamed |= was.contains_key("title") || was.contains_key("year");
        lib.automatic.insert(film_key(m), was);
    }
    for s in &mut lib.series {
        if let Some(edits) = shows.get(&s.key) {
            let was = series(s, edits, &kept);
            lib.automatic.insert(series_key(s), was);
        }
        for e in &mut s.episodes {
            // An episode in several copies: what was written for any of its files, the newest of it.
            let edits = newest(&files, &film_files(e));
            if !edits.is_empty() {
                let was = episode(e, &edits, &kept);
                lib.automatic.insert(episode_key(e), was);
            }
        }
    }
    if renamed {
        lib.movies.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.year.cmp(&b.year)));
    }
    Ok(())
}

/// What a title was called before the person's edits, and its year: what TMDB is asked by.
pub fn said(lib: &Library, key: &str, title: &str, year: Option<u16>) -> (String, Option<u16>) {
    match lib.automatic.get(key).and_then(|was| before(was, title, year)) {
        Some(Said { title, year }) => (title, year),
        None => (title.to_string(), year),
    }
}

/// A title as the window names it: "movie" or "episode" with its file's path, "show" with the series' key.
#[derive(Deserialize, Debug, Clone)]
pub struct What {
    pub kind: String,
    pub key: String,
}

/// One field in Edit details: what it holds, what it would hold by itself, and whether it is the person's own.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FieldState {
    pub value: String,
    pub automatic: String,
    pub own: bool,
}

/// The same for the categories, with every one that can be chosen.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListState {
    pub value: Vec<String>,
    pub automatic: Vec<String>,
    pub own: bool,
    pub choices: Vec<String>,
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditState {
    /// By field, as the tables name them: `WORDS` for a film or a series, `EPISODE_WORDS` for an episode.
    pub fields: BTreeMap<String, FieldState>,
    /// A film's or a series'; an episode has none of its own.
    pub categories: Option<ListState>,
}

/// One field to write: words, a list of keys for the categories, or nothing for "Use automatic".
#[derive(Deserialize, Debug, Clone)]
pub struct Change {
    pub field: String,
    pub value: Option<serde_json::Value>,
}

/// The title a `What` names, as the library has it: a film with its files, a series, or an episode with its file.
pub(crate) enum Target<'a> {
    Film(&'a LibVideo, Vec<i64>),
    Series(&'a LibSeries),
    /// An episode, and its files: what is written for it is on each of them, as a film's is.
    Episode(&'a LibVideo, Vec<i64>),
}

/// Writes one field of a title, or lets go of it (`None`).
pub(crate) fn write(conn: &Connection, target: &Target, field: &str, edit: Option<&Edit>) -> rusqlite::Result<()> {
    match (target, edit) {
        (Target::Film(_, ids), Some(e)) => set_files(conn, ids, field, e),
        (Target::Film(_, ids), None) => clear_files(conn, ids, field),
        (Target::Series(s), Some(e)) => set_series(conn, &s.key, field, e),
        (Target::Series(s), None) => clear_series(conn, &s.key, field),
        (Target::Episode(_, ids), Some(e)) => set_files(conn, ids, field, e),
        (Target::Episode(_, ids), None) => clear_files(conn, ids, field),
    }
}

pub(crate) fn target<'a>(lib: &'a Library, what: &What) -> Result<Target<'a>, String> {
    match what.kind.as_str() {
        "movie" => lib.movies.iter().find(|m| m.path == what.key || m.files().iter().any(|f| f.path == what.key)).map(|m| Target::Film(m, film_files(m))),
        "show" => lib.series.iter().find(|s| s.key == what.key).map(Target::Series),
        "episode" => lib.series.iter().flat_map(|s| &s.episodes).find(|e| e.path == what.key || e.files().iter().any(|f| f.path == what.key)).map(|e| Target::Episode(e, film_files(e))),
        _ => None,
    }
    .ok_or_else(|| "this title is not in the library".to_string())
}

/// A field the library shows: it is the person's own when what it was before was kept.
fn shown(was: Option<&Was>, field: &str, value: Option<String>) -> FieldState {
    let value = value.unwrap_or_default();
    match was.and_then(|w| w.get(field)) {
        Some(before) => FieldState { automatic: before.clone().unwrap_or_default(), value, own: true },
        None => FieldState { automatic: value.clone(), value, own: false },
    }
}

/// A field only the title's page shows (`look.rs`): TMDB's, or the person's over it.
fn told(edits: &Edits, field: &str, found: Option<String>) -> FieldState {
    let automatic = found.unwrap_or_default();
    match edits.contains_key(field) {
        true => FieldState { value: words(edits, field).unwrap_or_default().to_string(), automatic, own: true },
        false => FieldState { value: automatic.clone(), automatic, own: false },
    }
}

fn listed(was: Option<&Was>, value: &[String], series: bool) -> ListState {
    let before = was.and_then(|w| w.get(CATEGORIES));
    ListState {
        value: value.to_vec(),
        automatic: before.map(|b| b.as_deref().and_then(list_of).unwrap_or_default()).unwrap_or_else(|| value.to_vec()),
        own: before.is_some(),
        choices: crate::categories::all(series).into_iter().map(String::from).collect(),
    }
}

/// What Edit details shows of a title.
pub fn state(conn: &Connection, lib: &Library, what: &What) -> Result<EditState, String> {
    let failed = |e: rusqlite::Error| e.to_string();
    let mut out = EditState::default();
    let mut put = |field: &str, state: FieldState| {
        out.fields.insert(field.to_string(), state);
    };
    // The words the page shows that the library doesn't carry: TMDB's, with the person's over them.
    let mut page = |edits: &Edits, found: Option<crate::look::TitleInfo>| {
        let t = found.unwrap_or_default();
        put("original_title", told(edits, "original_title", t.original_title));
        put("tagline", told(edits, "tagline", t.tagline));
        put("certification", told(edits, "certification", t.certification));
    };
    match target(lib, what)? {
        Target::Film(m, ids) => {
            // Any of its files may be the one TMDB was asked about.
            let found = ids.iter().find_map(|id| crate::look::info(conn, "movie", &id.to_string()).ok().flatten()).map(|(t, _)| t);
            page(&of_files(conn, &ids).map_err(failed)?, found);
            let was = lib.automatic.get(&film_key(m));
            put("title", shown(was, "title", Some(m.title.clone())));
            put("year", shown(was, "year", m.year.map(|y| y.to_string())));
            put("overview", shown(was, "overview", m.overview.clone()));
            out.categories = Some(listed(was, &m.categories, false));
        }
        Target::Series(s) => {
            let found = crate::look::info(conn, "show", &s.key).map_err(failed)?.map(|(t, _)| t);
            page(&of_series(conn, &s.key).map_err(failed)?, found);
            let was = lib.automatic.get(&series_key(s));
            put("title", shown(was, "title", Some(s.title.clone())));
            put("year", shown(was, "year", s.year.map(|y| y.to_string())));
            put("overview", shown(was, "overview", s.overview.clone()));
            out.categories = Some(listed(was, &s.categories, true));
        }
        Target::Episode(e, _) => {
            let was = lib.automatic.get(&episode_key(e));
            put("episode_name", shown(was, "episode_name", e.episode_title.clone()));
            put("episode_overview", shown(was, "episode_overview", e.overview.clone()));
        }
    }
    Ok(out)
}

/// A change as it is kept: nothing for "Use automatic". A title, a year or an episode's name left empty is that too;
/// other words left empty are kept as nothing ("no tagline").
fn kept(field: &str, value: &Option<serde_json::Value>, words: &[&str], series: Option<bool>) -> Result<Option<String>, String> {
    use serde_json::Value;
    let value = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v,
    };
    if let (CATEGORIES, Some(series)) = (field, series) {
        let mut list: Vec<String> = serde_json::from_value(value.clone()).map_err(|_| "categories: a list of keys".to_string())?;
        let known = crate::categories::all(series);
        if let Some(bad) = list.iter().find(|k| !known.contains(&k.as_str())) {
            return Err(format!("no such category: {bad}"));
        }
        list.sort();
        list.dedup();
        return Ok(json(&list));
    }
    let (true, Value::String(text)) = (words.contains(&field), value) else { return Err(format!("no such field: {field}")) };
    let text = text.trim();
    Ok(match field {
        "title" | "year" | "episode_name" if text.is_empty() => None,
        "year" => Some(year_of(text).ok_or("a year is four digits")?.to_string()),
        _ => Some(text.to_string()),
    })
}

/// Writes what Edit details changed. Each field is its own: one that is not named stays as it is.
pub fn save(conn: &Connection, lib: &Library, what: &What, changes: &[Change]) -> Result<(), String> {
    let target = target(lib, what)?;
    for c in changes {
        let field = c.field.as_str();
        let value = match &target {
            Target::Film(..) => kept(field, &c.value, &WORDS, Some(false)),
            Target::Series(_) => kept(field, &c.value, &WORDS, Some(true)),
            Target::Episode(..) => kept(field, &c.value, &EPISODE_WORDS, None),
        }?
        .map(|v| Edit { value: Some(v), ..Default::default() });
        write(conn, &target, field, value.as_ref()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// What Edit details shows of a title: each field, what it would be by itself, and whether it is the person's own.
#[tauri::command]
pub async fn edit_get(app: AppHandle, what: What) -> Result<EditState, String> {
    let lib = library::library_get(app.clone()).await?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    state(&conn, &lib, &what)
}

/// Saves Edit details: the fields that changed, each with its words or with nothing ("Use automatic").
#[tauri::command]
pub async fn edit_save(app: AppHandle, what: What, changes: Vec<Change>) -> Result<(), String> {
    let lib = library::library_get(app.clone()).await?;
    {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        save(&tx, &lib, &what, &changes)?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    // Nothing about what the title is changed: the pages read it again, and no lookup starts over.
    crate::online_work::announce(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::from_db;

    fn word(value: &str) -> Edit {
        Edit { value: Some(value.into()), ..Default::default() }
    }

    /// Two films (the second in two files, matched as one by the person), a series of two episodes and a film on its own.
    fn library() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\Media', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\Media\\Films\\Heat (1995).mkv', 1, 1, 'video', 1, 1),
               (2, 1, 'D:\\Media\\Films\\Ronin (1998) 720p.mkv', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\Media\\Films\\Ronin (1998) 1080p.mkv', 2, 1, 'video', 1, 1),
               (4, 1, 'D:\\Media\\Dark\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1),
               (5, 1, 'D:\\Media\\Dark\\Dark.S01E02.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, year, season, episode, height) VALUES
               (1, 'movie', 'Heat', 1995, NULL, NULL, 720), (2, 'movie', 'Ronin', 1998, NULL, NULL, 720), (3, 'movie', 'Ronin', 1998, NULL, NULL, 1080),
               (4, 'episode', 'Dark', NULL, 1, 1, 720), (5, 'episode', 'Dark', NULL, 1, 2, 720);
             INSERT INTO metadata(file_id, source, external_id, title, year, overview, genres, fetched_at) VALUES
               (1, 'nfo', NULL, 'Heat', 1995, 'Beside the file.', 'Crime', 1), (1, 'tmdb', 'tmdb:1', 'Heat', 1995, 'A thief.', 'Crime, Drama', 1),
               (2, 'tmdb', 'tmdb:2', 'Ronin', 1998, 'A case.', 'Action', 1), (3, 'tmdb', 'tmdb:2', 'Ronin', 1998, 'A case.', 'Action', 1),
               (4, 'tmdb', 'tmdb:70', 'Secrets', NULL, 'What happens first.', NULL, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:1', 5), ('movie', '2', 'chosen', 'tmdb:2', 5),
               ('movie', '3', 'chosen', 'tmdb:2', 5), ('show', 'dark', 'matched', 'tmdb:7', 5);
             INSERT INTO shows(key, source, external_id, title, year, overview, genres, fetched_at) VALUES ('dark', 'tmdb', 'tmdb:7', 'Dark', 2017, 'A town.', 'Drama, Mystery', 1);
             INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin) VALUES ('aaaa', 'poster', 'a.jpg', 1, 1, 1, 1, 'tmdb'), ('bbbb', 'poster', 'b.jpg', 1, 1, 1, 1, 'pick');
             UPDATE videos SET poster = 'aaaa' WHERE file_id = 1;",
        )
        .unwrap();
        conn
    }

    fn read(conn: &Connection) -> Library {
        from_db(conn).unwrap().0
    }
    fn film_named<'a>(lib: &'a Library, title: &str) -> &'a LibVideo {
        lib.movies.iter().find(|m| m.title == title).unwrap_or_else(|| panic!("no film {title}: {:?}", lib.movies.iter().map(|m| &m.title).collect::<Vec<_>>()))
    }

    #[test]
    fn a_persons_edit_is_over_everything_found_and_use_automatic_brings_that_back() {
        let conn = library();
        conn.execute("INSERT INTO overrides(file_id, kind, title, year) VALUES (1, 'movie', 'Heat, as I marked it', 1996)", []).unwrap();
        assert_eq!(read(&conn).automatic.len(), 0);
        for (field, value) in [("title", "Fuego contra fuego"), ("year", "1994"), ("overview", "Mine."), ("poster", "bbbb"), ("categories", r#"["thriller","crime"]"#)] {
            set_files(&conn, &[1], field, &word(value)).unwrap();
        }
        let lib = read(&conn);
        let m = film_named(&lib, "Fuego contra fuego");
        assert_eq!((m.year, m.overview.as_deref(), m.poster.as_deref()), (Some(1994), Some("Mine."), Some("bbbb")));
        // The person's list is the whole of it, and the genres' words don't say otherwise
        assert_eq!((m.categories.clone(), m.genres.len()), (vec!["thriller".to_string(), "crime".to_string()], 0));
        // What each was: the mark over the file's, the `.nfo` over TMDB's
        let was = &lib.automatic["movie:v1"];
        assert_eq!(was["title"].as_deref(), Some("Heat, as I marked it"));
        assert_eq!((was["year"].as_deref(), was["overview"].as_deref(), was["poster"].as_deref()), (Some("1996"), Some("Beside the file."), Some("aaaa")));
        assert_eq!(was["categories"].as_deref(), Some(r#"["crime"]"#));
        assert_eq!(said(&lib, "movie:v1", &m.title, m.year), ("Heat, as I marked it".to_string(), Some(1996)));
        // An untouched title is asked by what it is called
        assert_eq!(said(&lib, "movie:v2", "Ronin", Some(1998)), ("Ronin".to_string(), Some(1998)));
        // Words can be locked as nothing; a title or a year can't
        set_files(&conn, &[1], "overview", &word("  ")).unwrap();
        set_files(&conn, &[1], "title", &word("")).unwrap();
        set_files(&conn, &[1], "year", &word("soon")).unwrap();
        let lib = read(&conn);
        let m = film_named(&lib, "Heat, as I marked it");
        assert_eq!((m.year, m.overview.as_deref()), (Some(1996), None));
        // Use automatic
        for field in ["title", "year", "overview", "poster", "categories"] {
            clear_files(&conn, &[1], field).unwrap();
        }
        let lib = read(&conn);
        let m = film_named(&lib, "Heat, as I marked it");
        assert_eq!((m.overview.as_deref(), m.poster.as_deref(), m.categories.join(" ")), (Some("Beside the file."), Some("aaaa"), "crime".to_string()));
        assert!(lib.automatic.is_empty());
    }

    #[test]
    fn a_picked_picture_shows_only_while_it_is_kept() {
        let conn = library();
        set_files(&conn, &[1], "poster", &Edit { value: Some("gone".into()), source: Some("tmdb:/x.jpg".into()), ..Default::default() }).unwrap();
        let lib = read(&conn);
        assert_eq!(film_named(&lib, "Heat").poster.as_deref(), Some("aaaa"));
        assert!(!lib.automatic["movie:v1"].contains_key("poster"));
        assert_eq!(of_files(&conn, &[1]).unwrap()["poster"].source.as_deref(), Some("tmdb:/x.jpg"), "and can be fetched again");
    }

    #[test]
    fn a_films_edit_is_on_all_its_files_and_goes_with_the_last() {
        let conn = library();
        assert_eq!(film_files(film_named(&read(&conn), "Ronin")), [3, 2], "the better picture first");
        set_files(&conn, &[3, 2], "title", &word("Ronin, the long cut")).unwrap();
        conn.execute("DELETE FROM files WHERE id = 3", []).unwrap();
        assert_eq!(film_named(&read(&conn), "Ronin, the long cut").id, "v2");
        // A file that joins later has no rows of its own: the newest among the film's files is the film's
        conn.execute("INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (3, 1, 'D:\\Media\\Films\\Ronin (1998) 4K.mkv', 3, 1, 'video', 1, 1)", []).unwrap();
        conn.execute_batch(
            "INSERT INTO videos(file_id, kind, title, year, height) VALUES (3, 'movie', 'Ronin', 1998, 2160);
             INSERT INTO metadata(file_id, source, external_id, title, year, fetched_at) VALUES (3, 'tmdb', 'tmdb:2', 'Ronin', 1998, 1);",
        )
        .unwrap();
        let lib = read(&conn);
        assert_eq!((film_named(&lib, "Ronin, the long cut").id.as_str(), lib.automatic["movie:v3"]["title"].as_deref()), ("v3", Some("Ronin")));
        conn.execute("UPDATE file_edits SET edited_at = 5 WHERE file_id = 2", []).unwrap();
        conn.execute("INSERT INTO file_edits(file_id, field, value, edited_at) VALUES (3, 'title', 'Ronin 4K', 9)", []).unwrap();
        assert_eq!(of_files(&conn, &[2, 3]).unwrap()["title"].value.as_deref(), Some("Ronin 4K"));
        conn.execute("DELETE FROM files WHERE id IN (2, 3)", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM file_edits", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn files_that_leave_a_title_leave_its_edits_and_files_that_join_take_them() {
        let conn = library();
        set_files(&conn, &[2, 3], "tagline", &word("Loyalty is bought")).unwrap();
        set_files(&conn, &[1], "tagline", &word("A Los Angeles crime saga")).unwrap();
        crate::versions::split(&conn, &[3], true, None, None).unwrap();
        assert!(of_files(&conn, &[3]).unwrap().is_empty());
        assert_eq!(of_files(&conn, &[2]).unwrap()["tagline"].value.as_deref(), Some("Loyalty is bought"));
        crate::versions::join(&conn, &[2], &[1, 2]).unwrap();
        assert_eq!(of_files(&conn, &[1]).unwrap()["tagline"].value.as_deref(), Some("Loyalty is bought"));
    }

    #[test]
    fn a_series_and_its_episodes_have_their_own() {
        let conn = library();
        set_series(&conn, "dark", "title", &word("Dark (Netflix)")).unwrap();
        set_series(&conn, "dark", "year", &word("2018")).unwrap();
        set_series(&conn, "dark", "categories", &word(r#"["mystery"]"#)).unwrap();
        set_files(&conn, &[4], "episode_name", &word("Geheimnisse")).unwrap();
        set_files(&conn, &[4], "episode_overview", &word("Mine.")).unwrap();
        let lib = read(&conn);
        let s = &lib.series[0];
        assert_eq!((s.title.as_str(), s.year, s.overview.as_deref(), s.categories.join(" ")), ("Dark (Netflix)", Some(2018), Some("A town."), "mystery".to_string()));
        assert_eq!(s.said, Some(Said { title: "Dark".into(), year: Some(2017) }));
        let e = &s.episodes[0];
        assert_eq!((e.title.as_str(), e.episode_title.as_deref(), e.overview.as_deref()), ("Dark (Netflix)", Some("Geheimnisse"), Some("Mine.")));
        assert_eq!(s.episodes[1].title, "Dark (Netflix)");
        assert_eq!(lib.automatic["show:dark"]["title"].as_deref(), Some("Dark"));
        assert_eq!(lib.automatic["show:dark"]["categories"].as_deref(), Some(r#"["drama","mystery"]"#));
        assert_eq!((lib.automatic["episode:v4"]["episode_name"].as_deref(), lib.automatic["episode:v4"]["episode_overview"].as_deref()), (Some("Secrets"), Some("What happens first.")));
        assert_eq!(said(&lib, "show:dark", &s.title, s.year), ("Dark".to_string(), Some(2017)));
        // The first read gave the rows their anchor
        assert_eq!(conn.query_row("SELECT count(*) FROM series_edits WHERE anchor = 4", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
        clear_series(&conn, "dark", "title").unwrap();
        assert_eq!(read(&conn).series[0].title, "Dark");
    }

    #[test]
    fn a_series_edits_follow_it_to_a_new_key_and_go_with_its_last_file() {
        let conn = library();
        set_series(&conn, "dark", "title", &word("Dark (Netflix)")).unwrap();
        set_series(&conn, "dark", "overview", &word("Mine.")).unwrap();
        read(&conn);
        // The anchor is gone but the series is not: another episode holds the rows
        conn.execute("DELETE FROM files WHERE id = 4", []).unwrap();
        assert_eq!(read(&conn).series[0].title, "Dark (Netflix)");
        assert_eq!(conn.query_row("SELECT count(*) FROM series_edits WHERE anchor = 5", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        // The folder and its files are renamed: another key, the same file. What that series has of its own stays
        conn.execute("UPDATE files SET path = 'D:\\Media\\Darkness\\Darkness.S01E02.mkv' WHERE id = 5", []).unwrap();
        conn.execute("INSERT INTO series_edits(key, field, value, edited_at) VALUES ('darkness', 'overview', 'Already here.', 1)", []).unwrap();
        let lib = read(&conn);
        assert_eq!((lib.series[0].key.as_str(), lib.series[0].title.as_str(), lib.series[0].overview.as_deref()), ("darkness", "Dark (Netflix)", Some("Already here.")));
        assert_eq!(conn.query_row("SELECT count(*) FROM series_edits WHERE key = 'dark'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        // A file that can't be found is still its series
        conn.execute("UPDATE files SET missing = 1 WHERE id = 5", []).unwrap();
        assert_eq!(read(&conn).series[0].title, "Dark (Netflix)");
        // The last file leaves the library
        conn.execute("DELETE FROM files WHERE id = 5", []).unwrap();
        assert!(read(&conn).series.is_empty());
        assert_eq!(conn.query_row("SELECT count(*) FROM series_edits", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    fn what(kind: &str, key: &str) -> What {
        What { kind: kind.into(), key: key.into() }
    }
    fn change(field: &str, value: serde_json::Value) -> Change {
        Change { field: field.into(), value: Some(value) }
    }
    fn field(state: &EditState, name: &str) -> (String, String, bool) {
        let f = &state.fields[name];
        (f.value.clone(), f.automatic.clone(), f.own)
    }

    #[test]
    fn edit_details_shows_each_field_with_what_it_would_be_and_saves_what_changed() {
        use serde_json::json;
        let conn = library();
        conn.execute(
            r#"INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', 2, '', 'en', '{"id":2,"tagline":"Loyalty is bought.","certification":"R","originalTitle":"Ronin","genreIds":[28]}', 1)"#,
            [],
        )
        .unwrap();
        let ronin = what("movie", r"D:\Media\Films\Ronin (1998) 720p.mkv");
        let s = state(&conn, &read(&conn), &ronin).unwrap();
        assert_eq!(field(&s, "title"), ("Ronin".into(), "Ronin".into(), false));
        assert_eq!(field(&s, "year"), ("1998".into(), "1998".into(), false));
        assert_eq!(field(&s, "tagline"), ("Loyalty is bought.".into(), "Loyalty is bought.".into(), false));
        assert_eq!(field(&s, "certification").0, "R");
        let c = s.categories.unwrap();
        assert_eq!((c.value, c.own, c.choices.contains(&"science-fiction".to_string()), c.choices.contains(&"scifi-fantasy".to_string())), (vec!["action".to_string()], false, true, false));

        let changes = [change("title", json!("  Ronin, uncut ")), change("tagline", json!("")), change("year", json!("1999")), change("categories", json!(["thriller", "action", "thriller"]))];
        save(&conn, &read(&conn), &ronin, &changes).unwrap();
        // On both of its files, and read by either
        assert_eq!(conn.query_row("SELECT count(*) FROM file_edits WHERE file_id IN (2, 3)", [], |r| r.get::<_, i64>(0)).unwrap(), 8);
        let s = state(&conn, &read(&conn), &what("movie", r"D:\Media\Films\Ronin (1998) 1080p.mkv")).unwrap();
        assert_eq!(field(&s, "title"), ("Ronin, uncut".into(), "Ronin".into(), true));
        assert_eq!(field(&s, "year"), ("1999".into(), "1998".into(), true));
        assert_eq!(field(&s, "tagline"), ("".into(), "Loyalty is bought.".into(), true), "kept as nothing");
        assert_eq!(field(&s, "overview").2, false);
        let c = s.categories.unwrap();
        assert_eq!((c.value, c.automatic, c.own), (vec!["action".to_string(), "thriller".to_string()], vec!["action".to_string()], true));
        // The page shows the same
        let found = crate::look::info(&conn, "movie", "3").unwrap();
        let page = crate::look::own(&conn, found, &crate::look::edits_of(&conn, "movie", "3").unwrap()).unwrap().0;
        assert_eq!((page.tagline, page.certification.as_deref()), (None, Some("R")));
        // Their own original title is the library's too: the search finds the film by it
        save(&conn, &read(&conn), &ronin, &[change("original_title", json!("Ronin, the masterless"))]).unwrap();
        assert!(read(&conn).movies.iter().any(|m| m.original_title.as_deref() == Some("Ronin, the masterless")));
        save(&conn, &read(&conn), &ronin, &[Change { field: "original_title".into(), value: None }]).unwrap();
        assert!(read(&conn).movies.iter().all(|m| m.original_title.as_deref() != Some("Ronin, the masterless")));

        // Use automatic, one field at a time; an empty title or year is that too
        let back = [Change { field: "tagline".into(), value: None }, change("title", json!(" ")), change("year", json!("")), Change { field: "categories".into(), value: None }];
        save(&conn, &read(&conn), &ronin, &back).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM file_edits", [], |r| r.get::<_, i64>(0)).unwrap(), 0);

        // What can't be kept is refused, and nothing of it is written
        let lib = read(&conn);
        assert!(save(&conn, &lib, &ronin, &[change("year", json!("soon"))]).is_err());
        assert!(save(&conn, &lib, &ronin, &[change("categories", json!(["scifi-fantasy"]))]).is_err(), "a series' pair is not a film's");
        assert!(save(&conn, &lib, &ronin, &[change("episode_name", json!("x"))]).is_err());
        assert!(save(&conn, &lib, &ronin, &[change("poster", json!("x"))]).is_err(), "pictures are picked, not typed");
        assert!(save(&conn, &lib, &what("movie", "nowhere"), &[]).is_err());
    }

    #[test]
    fn a_series_an_episode_and_a_title_tmdb_does_not_know_are_edited_too() {
        use serde_json::json;
        let conn = library();
        save(&conn, &read(&conn), &what("show", "dark"), &[change("overview", json!("Mine.")), change("categories", json!(["scifi-fantasy"])), change("tagline", json!("Everything is connected."))]).unwrap();
        let s = state(&conn, &read(&conn), &what("show", "dark")).unwrap();
        assert_eq!(field(&s, "overview"), ("Mine.".into(), "A town.".into(), true));
        assert_eq!(field(&s, "tagline"), ("Everything is connected.".into(), "".into(), true));
        assert_eq!(s.categories.unwrap().value, ["scifi-fantasy"]);
        // No answer of TMDB's is kept for it: the page still has the person's words
        let page = crate::look::own(&conn, None, &crate::look::edits_of(&conn, "show", "dark").unwrap()).unwrap().0;
        assert_eq!((page.tagline.as_deref(), page.cast.len()), (Some("Everything is connected."), 0));
        assert!(crate::look::own(&conn, None, &Edits::new()).is_none());

        let first = what("episode", r"D:\Media\Dark\Dark.S01E01.mkv");
        save(&conn, &read(&conn), &first, &[change("episode_name", json!("Geheimnisse"))]).unwrap();
        let s = state(&conn, &read(&conn), &first).unwrap();
        assert_eq!(field(&s, "episode_name"), ("Geheimnisse".into(), "Secrets".into(), true));
        assert_eq!((field(&s, "episode_overview").2, s.categories.is_none()), (false, true));
        assert!(save(&conn, &read(&conn), &first, &[change("title", json!("x"))]).is_err(), "its series' name is the series'");
    }

    #[test]
    fn a_picked_logo_is_the_pages_while_it_is_kept() {
        let conn = library();
        set_files(&conn, &[1], "logo", &Edit { value: Some("bbbb".into()), source: Some("own".into()), tone: Some("light".into()), ..Default::default() }).unwrap();
        let page = crate::look::own(&conn, None, &crate::look::edits_of(&conn, "movie", "1").unwrap()).unwrap().0;
        assert_eq!((page.logo.as_deref(), page.logo_tone.as_deref()), (Some("bbbb"), Some("light")));
        conn.execute("DELETE FROM images WHERE hash = 'bbbb'", []).unwrap();
        assert!(crate::look::own(&conn, None, &crate::look::edits_of(&conn, "movie", "1").unwrap()).is_none());
    }

    #[test]
    fn what_a_person_wrote_about_a_series_before_moves_into_the_edits() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE files(id INTEGER PRIMARY KEY);
             CREATE TABLE shows(key TEXT NOT NULL, source TEXT NOT NULL, title TEXT, year INTEGER, overview TEXT, fetched_at INTEGER NOT NULL, PRIMARY KEY (key, source));
             INSERT INTO shows VALUES ('dark', 'user', 'Dark (Netflix)', 2018, '', 7), ('dark', 'tmdb', 'Dark', 2017, 'A town.', 1), ('frieren', 'user', NULL, NULL, 'Mine.', 8);",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(include_str!("../migrations/014_edits.sql")).unwrap();
        tx.commit().unwrap();
        let rows: Vec<(String, String, String, i64)> =
            conn.prepare("SELECT key, field, value, edited_at FROM series_edits ORDER BY key, field").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().flatten().collect();
        assert_eq!(rows, [("dark".into(), "title".into(), "Dark (Netflix)".into(), 7), ("dark".into(), "year".into(), "2018".into(), 7), ("frieren".into(), "overview".into(), "Mine.".into(), 8)]);
        assert_eq!(conn.query_row("SELECT count(*), max(source) FROM shows", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).unwrap(), (1, "tmdb".into()));
    }
}
