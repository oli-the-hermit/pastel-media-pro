//! What a person wrote or picked themselves for a title (`file_edits`, `series_edits`): each row is one field of
//! theirs, laid over what was found when the library is read (`apply`). Nothing found online, read from a file or
//! made from a frame replaces it, because none of those ever writes here; deleting the row is "Use automatic".
//!
//! These change what is shown, never what a title is taken for: TMDB is still asked by the name from before
//! (`Library::automatic`, `online_work::pending`). "What is this?" and Find online are what change that.
//!
//! A film's edits are on each of its files, so they stay with any of them and go with the last; a series' are by
//! its key, with one of its episodes as an anchor to find it again when the key changes (`settle`).

use crate::db;
use crate::library::{LibSeries, LibVideo, Library, SeriesWords};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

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

/// The files of a film as the library shows it: its versions, or itself.
pub fn film_files(m: &LibVideo) -> Vec<i64> {
    if m.versions.is_empty() {
        file_id(&m.id).into_iter().collect()
    } else {
        m.versions.iter().filter_map(|v| file_id(&v.id)).collect()
    }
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

/// Writes one field of a film (on every one of its files) or of an episode (its one file).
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
        for id in s.episodes.iter().filter_map(|e| file_id(&e.id)) {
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

fn words<'a>(edits: &'a Edits, field: &str) -> Option<&'a str> {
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

fn film(m: &mut LibVideo, edits: &Edits, kept: &HashSet<String>) -> Was {
    let mut was = Was::new();
    if let Some(title) = words(edits, "title") {
        was.insert("title".into(), Some(std::mem::replace(&mut m.title, title.to_string())));
    }
    year(edits, &mut m.year, &mut was);
    text(edits, "overview", &mut m.overview, &mut was);
    categories(edits, &mut m.categories, &mut m.genres, &mut was);
    picture(edits, "poster", kept, &mut m.poster, &mut was);
    picture(edits, "backdrop", kept, &mut m.backdrop, &mut was);
    was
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
    picture(edits, "poster", kept, &mut s.poster, &mut was);
    picture(edits, "backdrop", kept, &mut s.backdrop, &mut was);
    // Until the window reads `edit_get`: what "Edit series" shows as the person's own.
    let own = SeriesWords { title: words(edits, "title").map(String::from), year: words(edits, "year").and_then(year_of), overview: words(edits, "overview").map(String::from) };
    s.own = (own != SeriesWords::default()).then_some(own);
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
            if let Some(edits) = file_id(&e.id).and_then(|id| files.get(&id)) {
                let was = episode(e, edits, &kept);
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
    let was = lib.automatic.get(key);
    let name = was.and_then(|w| w.get("title")).and_then(|t| t.clone()).unwrap_or_else(|| title.to_string());
    let year = match was.and_then(|w| w.get("year")) {
        Some(y) => y.as_deref().and_then(year_of),
        None => year,
    };
    (name, year)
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
        assert_eq!(s.own, Some(SeriesWords { title: Some("Dark (Netflix)".into()), year: Some(2018), overview: None }));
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
