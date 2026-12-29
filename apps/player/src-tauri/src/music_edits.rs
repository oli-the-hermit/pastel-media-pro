//! What a person wrote themselves about an album, a song or an artist (Edit details in Music): each row is one field
//! of theirs (`album_edits`, `artist_edits`, and `file_edits` for a song), laid over what the files say when the
//! library is read (`music_groups.rs`). Nothing read from a file or found online writes here; deleting a row is "Use
//! automatic". The files themselves are never changed.
//!
//! Two albums given the same title and artist are one album, and "Use automatic" makes them two again: that is how a
//! set whose discs are tagged as albums of their own is put together by hand.

use crate::albums::name_key;
use crate::db::{self, Db};
use crate::edits::{Change, EditState, FieldState, Was, What};
use crate::library::{self, LibAlbum, LibTrack, Library};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

pub const ALBUM: [&str; 6] = ["title", "artist", "year", "genre", "label", "disc"];
pub const SONG: [&str; 7] = ["title", "artist", "album", "album_artist", "number", "disc", "year"];

/// The cover the person chose for an album: the picture's hash (`album_covers.rs`). Not a field of Edit details.
pub const COVER: &str = "cover";

/// The person's own words, by field.
pub type Words = HashMap<String, String>;

struct Renamed {
    name: String,
    was: String,
}

/// Everything the person wrote about their music.
#[derive(Default)]
pub struct MusicEdits {
    /// By the song's file.
    pub songs: HashMap<i64, Words>,
    /// By `music_groups::raw_key`.
    pub albums: HashMap<String, Words>,
    artists: HashMap<String, Renamed>,
}

impl MusicEdits {
    /// An artist's name as the person has it, or as it is.
    pub fn artist(&self, name: &str) -> String {
        if self.artists.is_empty() {
            return name.to_string();
        }
        self.artists.get(&name_key(name)).map_or_else(|| name.to_string(), |a| a.name.clone())
    }
}

pub fn load(conn: &Connection) -> rusqlite::Result<MusicEdits> {
    let mut out = MusicEdits::default();
    let mut st = conn.prepare("SELECT file_id, substr(field, 6), value FROM file_edits WHERE field LIKE 'song\\_%' ESCAPE '\\' AND value IS NOT NULL")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))? {
        let (id, field, value) = row?;
        out.songs.entry(id).or_default().insert(field, value);
    }
    let mut st = conn.prepare("SELECT key, field, value FROM album_edits")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))? {
        let (key, field, value) = row?;
        out.albums.entry(key).or_default().insert(field, value);
    }
    let mut st = conn.prepare("SELECT key, name, was FROM artist_edits")?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, Renamed { name: r.get(1)?, was: r.get(2)? })))? {
        let (key, renamed) = row?;
        out.artists.insert(key, renamed);
    }
    Ok(out)
}

/// An album's genres and label as the person wrote them: over the files' own and over MusicBrainz's.
pub fn over(info: &mut crate::music_lookup::AlbumInfo, own: &Words) {
    if let Some(genres) = own.get("genre") {
        info.genres = genres.split([',', ';']).map(str::trim).filter(|g| !g.is_empty()).map(String::from).collect();
        info.genres_online = false;
    }
    if let Some(label) = own.get("label") {
        (info.label, info.catalog) = (Some(label.clone()).filter(|l| !l.is_empty()), None);
    }
}

enum Target<'a> {
    Album(&'a LibAlbum),
    /// The copy that shows, the album it is in, and every file of the song.
    Song(&'a LibTrack, Option<&'a LibAlbum>, Vec<i64>),
    Artist(String),
}

fn target<'a>(lib: &'a Library, what: &What) -> Result<Target<'a>, String> {
    match what.kind.as_str() {
        "album" => lib.albums.iter().find(|a| a.id == what.key && !a.raw.is_empty()).map(Target::Album),
        "song" => lib.tracks.iter().find(|t| t.id == what.key).map(|t| {
            let shown = t.copy_of.as_deref().unwrap_or(&t.id);
            let files = lib.tracks.iter().filter(|x| x.id == shown || x.copy_of.as_deref() == Some(shown)).filter_map(|x| x.id.strip_prefix('t')?.parse().ok()).collect();
            Target::Song(t, lib.albums.iter().find(|a| a.track_ids.iter().any(|id| id == shown)), files)
        }),
        "artist" if !what.key.trim().is_empty() => Some(Target::Artist(what.key.trim().to_string())),
        _ => None,
    }
    .ok_or_else(|| "this is not in the library".to_string())
}

fn shown(was: Option<&Was>, field: &str, value: String) -> FieldState {
    match was.and_then(|w| w.get(field)) {
        Some(before) => FieldState { automatic: before.clone().unwrap_or_default(), value, own: true },
        None => FieldState { automatic: value.clone(), value, own: false },
    }
}

fn text(n: Option<u32>) -> String {
    n.map(|n| n.to_string()).unwrap_or_default()
}

/// What Edit details shows. `found` is what is known of an album's genres and label by itself.
fn state(conn: &Connection, lib: &Library, what: &What, found: Option<crate::music_lookup::AlbumInfo>) -> Result<EditState, String> {
    let mut out = EditState::default();
    let mut put = |field: &str, state: FieldState| out.fields.insert(field.to_string(), state);
    match target(lib, what)? {
        Target::Album(a) => {
            let was = Some(&a.was);
            put("title", shown(was, "title", a.title.clone()));
            put("artist", shown(was, "artist", a.artist.clone()));
            put("year", shown(was, "year", text(a.year)));
            let found = found.unwrap_or_default();
            let mut told = |field: &str, automatic: String| {
                let own = a.own.get(field);
                put(field, FieldState { value: own.cloned().unwrap_or_else(|| automatic.clone()), automatic, own: own.is_some() })
            };
            told("genre", found.genres.join(", "));
            told("label", found.label.unwrap_or_default());
            // Which disc this is: only of an album that is one, to put a set together by hand.
            let mut discs: Vec<Option<u32>> = lib.tracks.iter().filter(|t| a.track_ids.contains(&t.id)).map(|t| t.disc).collect();
            discs.sort();
            discs.dedup();
            if discs.len() == 1 {
                put("disc", shown(was, "disc", text(discs[0])));
            }
        }
        Target::Song(t, album, _) => {
            let was = lib.songs_were.get(&t.id);
            put("title", shown(was, "title", t.title.clone()));
            put("artist", shown(was, "artist", t.artist.clone()));
            let (title, by) = album.map(|a| (a.title.clone(), a.artist.clone())).unwrap_or_default();
            // The song's own word is what it was given, the album's title as it shows otherwise.
            put("album", shown(was, "album", title));
            put("album_artist", shown(was, "album_artist", by));
            put("number", shown(was, "number", text(t.number)));
            put("disc", shown(was, "disc", text(t.disc)));
            put("year", shown(was, "year", text(t.year)));
        }
        Target::Artist(name) => {
            let key = name_key(&name);
            let mut were: Vec<String> = load(conn).map_err(|e| e.to_string())?.artists.into_values().filter(|a| name_key(&a.name) == key).map(|a| a.was).collect();
            were.sort();
            were.dedup();
            put("name", FieldState { own: !were.is_empty(), automatic: if were.is_empty() { name.clone() } else { were.join(", ") }, value: name });
        }
    }
    Ok(out)
}

/// A change as it is kept: nothing for "Use automatic". Only an album's genre and label, and a song's album, may be
/// left empty on purpose.
fn kept(field: &str, value: &Option<serde_json::Value>, words: &[&str]) -> Result<Option<String>, String> {
    use serde_json::Value;
    let text = match value {
        _ if !words.contains(&field) => return Err(format!("no such field: {field}")),
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(text)) => text.trim(),
        Some(_) => return Err(format!("{field}: words")),
    };
    let number = |max: u32| text.parse::<u32>().ok().filter(|n| (1..=max).contains(n)).map(|n| Some(n.to_string())).ok_or_else(|| format!("{field}: a number up to {max}"));
    match field {
        "genre" | "label" | "album" => Ok(Some(text.to_string())),
        _ if text.is_empty() => Ok(None),
        "year" => Ok(Some(crate::edits::year_of(text).ok_or("a year is four digits")?.to_string())),
        "number" => number(999),
        "disc" => number(99),
        _ => Ok(Some(text.to_string())),
    }
}

fn rename(conn: &Connection, shown: &str, name: Option<&str>) -> rusqlite::Result<()> {
    let key = name_key(shown);
    let known = load(conn)?.artists;
    let theirs: Vec<(&String, &Renamed)> = known.iter().filter(|(_, a)| name_key(&a.name) == key).collect();
    for (from, a) in &theirs {
        match name {
            Some(name) if name != a.was => conn.execute("UPDATE artist_edits SET name = ?2, edited_at = ?3 WHERE key = ?1", params![from, name, db::now()])?,
            _ => conn.execute("DELETE FROM artist_edits WHERE key = ?1", [from])?,
        };
    }
    let Some(name) = name else { return Ok(()) };
    // The name they are given now is a name of its own: it does not stand for yet another.
    if name_key(name) != key {
        conn.execute("DELETE FROM artist_edits WHERE key = ?1", [name_key(name)])?;
        crate::artist_lookup::follow(conn, shown, name)?;
    }
    if name != shown && !theirs.iter().any(|(from, _)| **from == key) {
        conn.execute("INSERT OR REPLACE INTO artist_edits(key, name, was, edited_at) VALUES (?1, ?2, ?3, ?4)", params![key, name, shown, db::now()])?;
    }
    Ok(())
}

/// A name the person gave an artist, as it is kept.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct NameRow {
    pub key: String,
    pub name: String,
    pub was: String,
    pub edited_at: i64,
}

/// What `join` changed: the names it wrote over or put down, and how they were before it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Joined {
    pub keys: Vec<String>,
    pub rows: Vec<NameRow>,
}

fn name_rows(conn: &Connection) -> rusqlite::Result<Vec<NameRow>> {
    conn.prepare("SELECT key, name, was, edited_at FROM artist_edits")?.query_map([], |r| Ok(NameRow { key: r.get(0)?, name: r.get(1)?, was: r.get(2)?, edited_at: r.get(3)? }))?.collect()
}

/// Two artists are made one: `from` is called `to`, as in Edit details. What it changed, to take it back with `part`.
pub fn join(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Joined> {
    let before = name_rows(conn)?;
    rename(conn, from, Some(to))?;
    let after = name_rows(conn)?;
    let rows: Vec<NameRow> = before.iter().filter(|r| !after.contains(r)).cloned().collect();
    let mut keys: Vec<String> = after.iter().filter(|r| !before.contains(r)).chain(&rows).map(|r| r.key.clone()).collect();
    keys.sort();
    keys.dedup();
    Ok(Joined { keys, rows })
}

/// Undo of `join`.
pub fn part(conn: &Connection, joined: &Joined) -> rusqlite::Result<()> {
    for key in &joined.keys {
        conn.execute("DELETE FROM artist_edits WHERE key = ?1", [key])?;
    }
    for r in &joined.rows {
        conn.execute("INSERT OR REPLACE INTO artist_edits(key, name, was, edited_at) VALUES (?1, ?2, ?3, ?4)", params![r.key, r.name, r.was, r.edited_at])?;
    }
    Ok(())
}

/// Keeps the cover the person chose for an album, or lets go of it ("Use automatic").
pub fn set_cover(conn: &Connection, album: &LibAlbum, hash: Option<&str>) -> rusqlite::Result<()> {
    for key in &album.raw {
        match hash {
            Some(hash) => conn.execute("INSERT OR REPLACE INTO album_edits(key, field, value, edited_at) VALUES (?1, ?2, ?3, ?4)", params![key, COVER, hash, db::now()])?,
            None => conn.execute("DELETE FROM album_edits WHERE key = ?1 AND field = ?2", params![key, COVER])?,
        };
    }
    Ok(())
}

/// Writes what Edit details changed. Each field is its own: one that is not named stays as it is.
fn save(conn: &Connection, lib: &Library, what: &What, changes: &[Change]) -> Result<(), String> {
    let failed = |e: rusqlite::Error| e.to_string();
    let target = target(lib, what)?;
    for c in changes {
        let field = c.field.as_str();
        match &target {
            Target::Album(a) => {
                let value = kept(field, &c.value, &ALBUM)?;
                for key in &a.raw {
                    match &value {
                        Some(v) => conn.execute("INSERT OR REPLACE INTO album_edits(key, field, value, edited_at) VALUES (?1, ?2, ?3, ?4)", params![key, field, v, db::now()]),
                        None => conn.execute("DELETE FROM album_edits WHERE key = ?1 AND field = ?2", params![key, field]),
                    }
                    .map_err(failed)?;
                }
            }
            Target::Song(_, _, files) => {
                let value = kept(field, &c.value, &SONG)?;
                let field = format!("song_{field}");
                match value {
                    Some(v) => crate::edits::set_files(conn, files, &field, &crate::edits::Edit { value: Some(v), ..Default::default() }),
                    None => crate::edits::clear_files(conn, files, &field),
                }
                .map_err(failed)?;
            }
            Target::Artist(shown) => rename(conn, shown, kept(field, &c.value, &["name"])?.as_deref()).map_err(failed)?,
        }
    }
    Ok(())
}

/// What Edit details shows of an album (by its id), a song (by its id) or an artist (by their name).
#[tauri::command]
pub async fn music_edit_get(app: AppHandle, what: What) -> Result<EditState, String> {
    let lib = library::library_get(app.clone()).await?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    let found = lib.albums.iter().find(|a| what.kind == "album" && a.id == what.key).and_then(|a| crate::music_work::known(&conn, &lib, &a.key));
    state(&conn, &lib, &what, found)
}

/// Saves Edit details: the fields that changed, each with its words or with nothing ("Use automatic").
#[tauri::command]
pub async fn music_edit_save(app: AppHandle, what: What, changes: Vec<Change>) -> Result<(), String> {
    let lib = library::library_get(app.clone()).await?;
    {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        save(&tx, &lib, &what, &changes)?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    // An album that was not found by the name it had is asked about again by the one it was given.
    if what.kind == "album" && changes.iter().any(|c| matches!(c.field.as_str(), "title" | "artist")) {
        if let Some(a) = lib.albums.iter().find(|a| a.id == what.key) {
            crate::music_work::ask_again(&app, &a.key)?;
        }
    }
    crate::online_work::announce(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::from_db;

    /// Two discs whose albums share no name, an album whose artist is spelled another way, and a song in two copies.
    fn library() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            r"INSERT INTO places(id, path, created_at) VALUES (1, 'D:\M', 1);
              INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
                (1, 1, 'D:\M\One\01.mp3', 1, 1, 'audio', 1, 1), (2, 1, 'D:\M\Two\01.mp3', 1, 1, 'audio', 1, 1),
                (3, 1, 'D:\M\Blue\01.mp3', 1, 1, 'audio', 1, 1), (4, 1, 'D:\M\Blue flac\01.flac', 9, 1, 'audio', 1, 1), (5, 1, 'D:\M\Loose\x.mp3', 1, 1, 'audio', 1, 1);
              INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, disc_no, year, duration_ms, genre, label) VALUES
                (1, 'A', 'Ella', 'Ella', 'The Box, first part', 1, 1, 1990, 200000, 'Jazz', 'Verve'), (2, 'B', 'Ella', 'Ella', 'The Box, the rest', 1, 1, 1990, 200000, NULL, NULL),
                (3, 'Carey', 'Joni Mitchel', 'Joni Mitchel', 'Blue', 4, NULL, 1971, 180000, NULL, NULL), (4, 'Carey', 'Joni Mitchel', 'Joni Mitchel', 'Blue', 4, NULL, 1971, 180000, NULL, NULL),
                (5, 'My Old Man', 'Joni Mitchell', 'Joni Mitchell', '', 2, NULL, NULL, 150000, NULL, NULL);",
        )
        .unwrap();
        conn
    }
    fn what(kind: &str, key: &str) -> What {
        What { kind: kind.into(), key: key.into() }
    }
    fn change(conn: &Connection, what: &What, changes: &[(&str, Option<&str>)]) -> Result<(), String> {
        let lib = from_db(conn).unwrap().0;
        save(conn, &lib, what, &changes.iter().map(|(f, v)| Change { field: f.to_string(), value: v.map(|v| v.into()) }).collect::<Vec<_>>())
    }
    fn albums(conn: &Connection) -> Vec<(String, String, Option<u32>, Vec<String>)> {
        let lib = from_db(conn).unwrap().0;
        let of = |id: &String| lib.tracks.iter().find(|t| &t.id == id).unwrap();
        lib.albums.iter().map(|a| (a.title.clone(), a.artist.clone(), a.year, a.track_ids.iter().map(of).map(|t| format!("{}-{} {}", t.disc.unwrap_or(0), t.number.unwrap_or(0), t.title)).collect())).collect()
    }
    fn album(conn: &Connection, title: &str) -> LibAlbum {
        from_db(conn).unwrap().0.albums.into_iter().find(|a| a.title == title).unwrap_or_else(|| panic!("no album {title}"))
    }
    fn field(conn: &Connection, what: &What, name: &str) -> (String, String, bool) {
        let f = state(conn, &from_db(conn).unwrap().0, what, None).unwrap().fields[name].clone();
        (f.value, f.automatic, f.own)
    }

    #[test]
    fn an_albums_edits_are_over_its_files_and_use_automatic_brings_them_back() {
        let conn = library();
        let was = album(&conn, "Blue");
        let blue = what("album", &was.id);
        change(&conn, &blue, &[("title", Some("Azul")), ("year", Some("1972")), ("artist", Some("Joni")), ("genre", Some("Folk; Pop")), ("label", Some(""))]).unwrap();
        let now = album(&conn, "Azul");
        // The same album still, by what it is kept under; its songs by its artist go by the name it was given
        assert_eq!((&now.id, &now.key), (&was.id, &was.key));
        assert_eq!((now.artist.as_str(), now.year, now.said.as_ref().map(|s| (s.title.as_str(), s.artist.as_str()))), ("Joni", Some(1972), Some(("Blue", "Joni Mitchel"))));
        let song = from_db(&conn).unwrap().0.tracks.into_iter().find(|t| t.id == "t4").unwrap();
        assert_eq!((song.artist.as_str(), song.album.as_str(), song.year), ("Joni", "Azul", Some(1972)));
        assert_eq!(field(&conn, &blue, "title"), ("Azul".into(), "Blue".into(), true));
        assert_eq!(field(&conn, &blue, "year"), ("1972".into(), "1971".into(), true));
        let mut info = crate::music_lookup::AlbumInfo { genres: vec!["Rock".into()], genres_online: true, label: Some("Reprise".into()), catalog: Some("MS".into()), ..Default::default() };
        over(&mut info, &now.own);
        assert_eq!((info.genres, info.genres_online, info.label, info.catalog), (vec!["Folk".to_string(), "Pop".to_string()], false, None, None));
        // A file that comes later with the same tags is in it
        conn.execute_batch(r"INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (9, 1, 'D:\M\Blue\02.mp3', 1, 1, 'audio', 9, 1);
                             INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms) VALUES (9, 'River', 'Joni Mitchel', 'Joni Mitchel', 'Blue', 8, 240000);").unwrap();
        assert_eq!(album(&conn, "Azul").track_ids.len(), 2);
        change(&conn, &blue, &[("title", None), ("year", None), ("artist", None)]).unwrap();
        let back = album(&conn, "Blue");
        assert_eq!((back.artist.as_str(), back.year, back.said.is_none()), ("Joni Mitchel", Some(1971), true));
        // What can't be kept is refused, and nothing of it is written
        for bad in [("year", "71"), ("disc", "0"), ("disc", "two"), ("poster", "x")] {
            assert!(change(&conn, &blue, &[(bad.0, Some(bad.1))]).is_err(), "{bad:?}");
        }
        change(&conn, &blue, &[("title", Some("  "))]).unwrap();
        assert_eq!(album(&conn, "Blue").own.contains_key("title"), false);
    }

    #[test]
    fn two_discs_given_one_name_are_one_album_and_come_apart_again() {
        let conn = library();
        let (one, two) = (album(&conn, "The Box, first part").id, album(&conn, "The Box, the rest").id);
        change(&conn, &what("album", &one), &[("title", Some("The Box"))]).unwrap();
        change(&conn, &what("album", &two), &[("title", Some("the box")), ("disc", Some("2"))]).unwrap();
        let whole = albums(&conn).into_iter().find(|a| a.0.eq_ignore_ascii_case("The Box")).unwrap();
        assert_eq!((whole.1.as_str(), whole.3), ("Ella", vec!["1-1 A".to_string(), "2-1 B".to_string()]));
        // An album of two discs has no "Disc" of its own
        let joined = from_db(&conn).unwrap().0.albums.into_iter().find(|a| a.title.eq_ignore_ascii_case("The Box")).unwrap();
        assert!(!state(&conn, &from_db(&conn).unwrap().0, &what("album", &joined.id), None).unwrap().fields.contains_key("disc"));
        change(&conn, &what("album", &joined.id), &[("title", None)]).unwrap();
        assert_eq!(albums(&conn).iter().filter(|a| a.1 == "Ella").count(), 2);
        assert_eq!(field(&conn, &what("album", &two), "disc"), ("2".into(), "1".into(), true));
    }

    #[test]
    fn a_songs_edits_are_on_all_its_copies_and_can_move_it_to_another_album() {
        let conn = library();
        let song = what("song", "t4");
        change(&conn, &song, &[("title", Some("Carey, live")), ("number", Some("7")), ("disc", Some("2"))]).unwrap();
        let blue = albums(&conn).into_iter().find(|a| a.0 == "Blue").unwrap();
        assert_eq!(blue.3, ["2-7 Carey, live"], "both copies have it: they are still one song");
        assert_eq!(field(&conn, &song, "number"), ("7".into(), "4".into(), true));
        assert_eq!(field(&conn, &song, "disc"), ("2".into(), "".into(), true));
        assert_eq!(field(&conn, &song, "album"), ("Blue".into(), "Blue".into(), false));
        // A song without an album is put in one, by the name that album shows
        change(&conn, &what("album", &album(&conn, "Blue").id), &[("title", Some("Azul"))]).unwrap();
        change(&conn, &what("song", "t5"), &[("album", Some("Azul")), ("album_artist", Some("Joni Mitchel"))]).unwrap();
        let azul = album(&conn, "Azul");
        assert_eq!(azul.track_ids, ["t5", "t4"]);
        assert_eq!(field(&conn, &what("song", "t5"), "album"), ("Azul".into(), "".into(), true));
        // And out of it again
        change(&conn, &what("song", "t5"), &[("album", None), ("album_artist", None)]).unwrap();
        assert_eq!(album(&conn, "Azul").track_ids, ["t4"]);
    }

    #[test]
    fn an_artist_is_renamed_everywhere_and_two_spellings_become_one() {
        let conn = library();
        change(&conn, &what("artist", "Joni Mitchel"), &[("name", Some("Joni Mitchell"))]).unwrap();
        let lib = from_db(&conn).unwrap().0;
        assert!(lib.tracks.iter().filter(|t| t.title == "Carey" || t.title == "My Old Man").all(|t| t.artist == "Joni Mitchell"));
        let blue = album(&conn, "Blue");
        // What the album is kept under does not follow the name
        assert_eq!((blue.artist.as_str(), blue.key.as_str()), ("Joni Mitchell", "joni mitchel|blue"));
        assert_eq!(field(&conn, &what("artist", "Joni Mitchell"), "name"), ("Joni Mitchell".into(), "Joni Mitchel".into(), true));
        // Renamed once more, both spellings go along; and back
        change(&conn, &what("artist", "Joni Mitchell"), &[("name", Some("Joni"))]).unwrap();
        assert_eq!(from_db(&conn).unwrap().0.tracks.iter().filter(|t| t.artist == "Joni").count(), 3);
        change(&conn, &what("artist", "Joni"), &[("name", None)]).unwrap();
        let mut names: Vec<String> = from_db(&conn).unwrap().0.tracks.into_iter().map(|t| t.artist).collect();
        names.sort();
        assert_eq!(names, ["Ella", "Ella", "Joni Mitchel", "Joni Mitchel", "Joni Mitchell"]);
    }

    #[test]
    fn two_artists_are_joined_and_parted_again_with_every_name_as_it_was() {
        let conn = library();
        let artists = |conn: &Connection| {
            let mut names: Vec<String> = from_db(conn).unwrap().0.tracks.into_iter().map(|t| t.artist).collect();
            names.sort();
            names.dedup();
            names
        };
        let joined = join(&conn, "Joni Mitchel", "Joni Mitchell").unwrap();
        assert_eq!(artists(&conn), ["Ella", "Joni Mitchell"]);
        part(&conn, &joined).unwrap();
        assert_eq!(artists(&conn), ["Ella", "Joni Mitchel", "Joni Mitchell"]);
        // One who had another name already goes back to that one
        change(&conn, &what("artist", "Joni Mitchel"), &[("name", Some("J. Mitchell"))]).unwrap();
        let joined = join(&conn, "J. Mitchell", "Joni Mitchell").unwrap();
        assert_eq!(artists(&conn), ["Ella", "Joni Mitchell"]);
        part(&conn, &joined).unwrap();
        assert_eq!(artists(&conn), ["Ella", "J. Mitchell", "Joni Mitchell"]);
    }

    #[test]
    fn a_match_and_a_heart_a_person_gave_follow_a_set_that_became_one_album() {
        let conn = library();
        conn.execute_batch(
            r"UPDATE tracks SET album = 'The Box (Disc 1)' WHERE file_id = 1; UPDATE tracks SET album = 'The Box (Disc 2)' WHERE file_id = 2;
              INSERT INTO music_lookups(kind, key, state, external_id, tried_at) VALUES ('album', 'ella|the box disc 1', 'matched', 'g0', 1), ('album', 'ella|the box disc 2', 'chosen', 'g1', 1);",
        )
        .unwrap();
        conn.execute("INSERT INTO saved(kind, key, added_at) VALUES ('album', ?1, 5)", ["ella\nthe box (disc 1)"]).unwrap();
        let set = album(&conn, "The Box");
        assert_eq!((set.track_ids.len(), set.key.as_str()), (2, "ella|the box"));
        assert_eq!(crate::music_lookup::group_of(&conn, "ella|the box").as_deref(), Some("g1"));
        let hearts: Vec<String> = conn.prepare("SELECT key FROM saved WHERE kind = 'album'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(hearts, ["ella\nthe box"]);
    }
}
