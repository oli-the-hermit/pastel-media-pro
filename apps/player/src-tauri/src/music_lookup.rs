//! Which album of MusicBrainz's an album here is, and what is kept of it (Plan 9, Round S). The films' shape
//! (`lookup.rs`): ids in the files' tags are taken as they are; otherwise a search by name, scored
//! (`music_score.rs`); a person's own pick, or their "this has no match", is never undone by what is found by
//! itself. What is kept is the app's own trimmed form of MusicBrainz's answers (`music_docs`), never a tag: the
//! songs' own names, numbers and years stay as their files say.
//!
//! Nothing here decides whether to ask at all: `music_work.rs` does (the switch in Settings, the folder's own).

use crate::db;
use crate::music_score::{self, Mine, MySong, AUTO, LEAST};
use crate::names;
use crate::musicbrainz::{Album, Credit, Credits, Edition, Mb, Release};
use crate::online::{self, Failure};
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

const KIND: &str = "album";
/// MusicBrainz's facts are free to keep; they are asked again after about half a year, slowly.
const REFRESH_DAYS: i64 = 180;

/// What an album here is kept under: its artist and its title, each folded, as the library shows them. Unlike
/// `musicbrainz::album_key` it keeps a title's number and year ("Led Zeppelin II" is not "Led Zeppelin").
pub fn key(artist: &str, title: &str) -> String {
    format!("{}|{}", music_score::folded(artist), music_score::folded(title))
}

/// The ids most of an album's files carry in their tags (MusicBrainz Picard writes them).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TagIds {
    /// One edition of the album.
    pub release: Option<String>,
    /// The album itself.
    pub group: Option<String>,
}

/// What an album here says of itself, as it is asked about; nothing for one that is never asked about. `title` is
/// the album's, `album_artists` what each of its songs names as the album's artist (the song's own when its tags
/// name none).
///
/// - One artist: asked by that name. "Various Artists", or several artists: an album by many.
/// - No artist at all (files without tags, their album named after their folder): asked only when the folder reads
///   "Artist - Album", with a year anywhere (`names::from_folder`), and whatever is found is a guess.
pub fn said(title: &str, album_artists: &[&str], year: Option<u32>, songs: Vec<MySong>) -> Option<Mine> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = vec![];
    for a in album_artists.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        if !names.iter().any(|n| music_score::same(n, a)) {
            names.push(a);
        }
    }
    match names.as_slice() {
        [] => {
            let f = names::from_folder(title, None).filter(|f| !f.artist.is_empty())?;
            Some(Mine { artist: f.artist, title: f.album, year: year.or(f.year), songs, guessed: true, folder: None })
        }
        [one] if !music_score::same(one, "Various Artists") && !music_score::same(one, "Various") => Some(Mine { artist: one.to_string(), title: title.into(), year, songs, guessed: false, folder: None }),
        _ => Some(Mine { artist: String::new(), title: title.into(), year, songs, guessed: false, folder: None }),
    }
}

/// Everything one lookup needs.
pub struct Ctx<'a> {
    pub conn: &'a Connection,
    pub mb: &'a Mb<'a>,
}

/// What a lookup kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The album is known now (or still).
    Whole,
    /// No album was plain enough, or the person said there is none.
    Nothing,
}

/// What is written down of an album that was asked about.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Row {
    pub state: String,
    pub external: Option<String>,
    pub edition: Option<String>,
    pub edition_own: bool,
    pub score: Option<i32>,
    pub reasons: Vec<String>,
    pub look: bool,
    pub seen_ok: bool,
}

pub(crate) fn reasons_of(json: Option<String>) -> Vec<String> {
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

fn row(conn: &Connection, key: &str) -> Option<Row> {
    row_of(conn, KIND, key)
}

/// What is written down of an album or an artist (`artist_lookup.rs`).
pub(crate) fn row_of(conn: &Connection, kind: &str, key: &str) -> Option<Row> {
    conn.query_row("SELECT state, external_id, edition, edition_own, score, reasons, look, seen_ok FROM music_lookups WHERE kind = ?1 AND key = ?2", params![kind, key], |r| {
        Ok(Row { state: r.get(0)?, external: r.get(1)?, edition: r.get(2)?, edition_own: r.get(3)?, score: r.get(4)?, reasons: reasons_of(r.get(5)?), look: r.get(6)?, seen_ok: r.get(7)? })
    })
    .optional()
    .ok()
    .flatten()
}

/// What a lookup came to.
pub(crate) struct Note<'a> {
    pub state: &'a str,
    pub external: Option<&'a str>,
    pub edition: Option<&'a str>,
    pub score: Option<i32>,
    pub reasons: Vec<String>,
    pub look: bool,
}

/// Spread out, so a library that came in one day is not asked again in one day.
fn refresh_at(key: &str, now: i64) -> i64 {
    let spread = key.bytes().fold(0u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b as u32)) % 31;
    now + REFRESH_DAYS * 86_400 * (85 + spread as i64) / 100
}

fn note(conn: &Connection, key: &str, n: Note) {
    note_of(conn, KIND, key, n);
}

pub(crate) fn note_of(conn: &Connection, kind: &str, key: &str, n: Note) {
    let now = db::now();
    // A person's own choice is never written over by what was found by itself, the edition they picked stays while
    // the album is the same one, and what they found fine stays fine.
    let _ = conn.execute(
        "INSERT INTO music_lookups(kind, key, state, external_id, edition, tried_at, score, reasons, look, refresh_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(kind, key) DO UPDATE SET state = CASE WHEN music_lookups.state IN ('chosen', 'removed') THEN music_lookups.state ELSE excluded.state END,
           external_id = CASE WHEN music_lookups.state IN ('chosen', 'removed') THEN music_lookups.external_id ELSE excluded.external_id END,
           edition = CASE WHEN music_lookups.edition_own = 1 AND (music_lookups.state IN ('chosen', 'removed') OR music_lookups.external_id IS excluded.external_id) THEN music_lookups.edition ELSE excluded.edition END,
           edition_own = CASE WHEN music_lookups.edition_own = 1 AND (music_lookups.state IN ('chosen', 'removed') OR music_lookups.external_id IS excluded.external_id) THEN 1 ELSE 0 END,
           tried_at = excluded.tried_at,
           seen_ok = CASE WHEN music_lookups.external_id IS excluded.external_id AND music_lookups.state = excluded.state THEN music_lookups.seen_ok ELSE 0 END,
           score = excluded.score, reasons = excluded.reasons, look = excluded.look, refresh_at = excluded.refresh_at",
        params![kind, key, n.state, n.external, n.edition, now, n.score, (!n.reasons.is_empty()).then(|| serde_json::to_string(&n.reasons).unwrap_or_default()), n.look, n.external.map(|_| refresh_at(key, now))],
    );
}

/// No answer this time (no connection, a fault at the service): asked again another time. An album that was matched
/// before keeps what it has.
pub fn failed(conn: &Connection, kind: &str, key: &str) {
    let _ = conn.execute(
        "INSERT INTO music_lookups(kind, key, state, tried_at) VALUES (?1, ?2, 'failed', ?3)
         ON CONFLICT(kind, key) DO UPDATE SET tried_at = excluded.tried_at WHERE music_lookups.state = 'failed'",
        params![kind, key, db::now()],
    );
}

pub(crate) fn keep_doc<T: Serialize>(conn: &Connection, kind: &str, id: &str, what: &T) {
    if let Ok(json) = serde_json::to_string(what) {
        let _ = conn.execute("INSERT OR REPLACE INTO music_docs(kind, id, lang, json, fetched_at) VALUES (?1, ?2, '', ?3, ?4)", params![kind, id, json, db::now()]);
    }
}

pub(crate) fn doc<T: DeserializeOwned>(conn: &Connection, kind: &str, id: &str) -> Option<T> {
    let json: String = conn.query_row("SELECT json FROM music_docs WHERE kind = ?1 AND id = ?2 AND lang = ''", params![kind, id], |r| r.get(0)).ok()?;
    serde_json::from_str(&json).ok()
}

/// An album's editions as MusicBrainz lists them, kept for "Which edition?".
fn editions_of(ctx: &Ctx, group: &str) -> Result<Vec<Edition>, Failure> {
    let editions = match ctx.mb.editions(group) {
        Ok(e) => e,
        Err(Failure::NotFound) => vec![],
        Err(e) => return Err(e),
    };
    keep_doc(ctx.conn, "editions", group, &editions);
    Ok(editions)
}

/// One edition of an album with its songs: the one asked for when it is this album's, else the one the files fit
/// best. Nothing when MusicBrainz has no such album, or no edition of it with songs.
fn edition_of(ctx: &Ctx, group: &str, wanted: Option<&str>, mine: &Mine) -> Result<Option<Release>, Failure> {
    if let Some(id) = wanted {
        match ctx.mb.release(id) {
            Ok(r) if r.album.id == group => return Ok(Some(r)),
            Ok(_) | Err(Failure::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let editions = editions_of(ctx, group)?;
    let Some(e) = music_score::pick(mine, &editions) else { return Ok(None) };
    match ctx.mb.release(&e.id) {
        Ok(r) => Ok(Some(r)),
        Err(Failure::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The album with what people call it at MusicBrainz, asked only for an album whose files name no genre.
fn with_genres(ctx: &Ctx, mut album: Album, want_genres: bool) -> Result<Album, Failure> {
    if want_genres {
        album.genres = match ctx.mb.genres(&album.id) {
            Ok(g) => g,
            Err(Failure::NotFound) => vec![],
            Err(e) => return Err(e),
        };
    }
    Ok(album)
}

/// Keeps an album and the edition taken for it, and writes down how it was found. A person's own pick is kept even
/// when its genres could not be asked for: they waited for it, and the genres come when it is brought up to date.
fn keep(ctx: &Ctx, key: &str, release: &Release, want_genres: bool, n: Note) -> Result<Kept, Failure> {
    let album = match with_genres(ctx, release.album.clone(), want_genres) {
        Ok(album) => album,
        Err(_) if n.state == "chosen" => Album { genres: doc::<Album>(ctx.conn, "group", &release.album.id).map(|a| a.genres).unwrap_or_default(), ..release.album.clone() },
        Err(e) => return Err(e),
    };
    keep_doc(ctx.conn, "group", &album.id, &album);
    keep_doc(ctx.conn, "release", &release.edition.id, release);
    note(ctx.conn, key, Note { external: Some(&album.id), edition: Some(&release.edition.id), ..n });
    Ok(Kept::Whole)
}

const TAG_ID: &str = "tag-id";

/// Looks one album up and keeps what was found.
pub fn album(ctx: &Ctx, key: &str, mine: &Mine, ids: &TagIds, want_genres: bool) -> Result<Kept, Failure> {
    let before = row(ctx.conn, key);
    let own_edition = |r: &Row| r.edition.clone().filter(|_| r.edition_own);
    match before.as_ref() {
        // "This has no match": never asked again.
        Some(r) if r.state == "removed" => return Ok(Kept::Nothing),
        // The person's own pick: brought up to date by its id, and nothing else is looked at.
        Some(r) if r.state == "chosen" => {
            let Some(group) = r.external.as_deref() else { return Ok(Kept::Nothing) };
            let Some(release) = edition_of(ctx, group, own_edition(r).as_deref(), mine)? else { return Ok(Kept::Nothing) };
            return keep(ctx, key, &release, want_genres, Note { state: "chosen", external: None, edition: None, score: None, reasons: vec![], look: false });
        }
        _ => {}
    }
    let by_tags = || Note { state: "matched", external: None, edition: None, score: Some(100), reasons: vec![TAG_ID.into()], look: false };
    // The edition the files name: one call, and sure.
    if let Some(id) = &ids.release {
        match ctx.mb.release(id) {
            Ok(release) => return keep(ctx, key, &release, want_genres, by_tags()),
            Err(Failure::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    // The album the files name: its edition is the one their songs fit.
    if let Some(group) = &ids.group {
        if let Some(release) = edition_of(ctx, group, before.as_ref().and_then(own_edition).as_deref(), mine)? {
            return keep(ctx, key, &release, want_genres, by_tags());
        }
    }
    // Matched before: asked again by the id it has, and as sure as it was.
    if let Some(r) = before.as_ref().filter(|r| r.state == "matched") {
        if let Some(group) = r.external.as_deref() {
            if let Some(release) = edition_of(ctx, group, own_edition(r).as_deref(), mine)? {
                return keep(ctx, key, &release, want_genres, Note { state: "matched", external: None, edition: None, score: r.score, reasons: r.reasons.clone(), look: r.look });
            }
        }
    }
    by_name(ctx, key, mine, want_genres)
}

/// What an album is called when it is asked for: one by many is filed under MusicBrainz's "Various Artists".
fn artist_of(mine: &Mine) -> &str {
    if mine.artist.trim().is_empty() {
        "Various Artists"
    } else {
        &mine.artist
    }
}

/// An answer of a search, by how good it is, and whether it was the folder's name that fits it.
struct Found {
    score: music_score::Score,
    album: Album,
    folder: bool,
}

/// MusicBrainz's answers for an album, the best first. Its names are asked for as they are; only when no answer is
/// plain enough are they asked for without what was added to them, then by the artist's `other` name, by their words
/// in any order, and last by what the folder is called. So an album with good tags costs one search.
fn search_for(mb: &Mb, mine: &Mine, other: Option<&Mine>) -> Result<Vec<Found>, Failure> {
    let folder = mine.by_folder();
    let mut found: Vec<Found> = vec![];
    let add = |albums: Vec<Album>, found: &mut Vec<Found>| {
        for album in albums {
            if found.iter().any(|f| f.album.id == album.id) {
                continue;
            }
            let named = music_score::first(mine, &album);
            let score = other.map(|o| music_score::first(o, &album)).filter(|s| s.points > named.points).unwrap_or(named);
            let by_folder = folder.as_ref().map(|f| music_score::first(f, &album)).filter(|s| s.points > score.points);
            found.push(Found { folder: by_folder.is_some(), score: by_folder.unwrap_or(score), album });
        }
        // MusicBrainz's own order between those that are as good
        found.sort_by(|a, b| b.score.points.cmp(&a.score.points));
        found.first().is_some_and(|f| music_score::plain_enough(&f.score))
    };
    let (artist, title) = (names::clean(artist_of(mine)).name, names::clean(&mine.title).name);
    if add(mb.search(artist_of(mine), &mine.title, 8)?, &mut found) {
        return Ok(found);
    }
    let shorter = !music_score::same(&artist, artist_of(mine)) || !music_score::same(&title, &mine.title);
    if shorter && add(mb.search(&artist, &title, 8)?, &mut found) {
        return Ok(found);
    }
    if let Some(o) = other {
        if add(mb.search(&o.artist, &title, 8)?, &mut found) {
            return Ok(found);
        }
    }
    let sure_name = |found: &[Found]| found.first().is_some_and(|f| f.score.points >= 60);
    if !sure_name(&found) {
        add(mb.search_words(&artist, &title, 25)?, &mut found);
    }
    if let Some(f) = folder.as_ref().filter(|_| !sure_name(&found)) {
        add(mb.search_words(&f.artist, &f.title, 25)?, &mut found);
    }
    Ok(found)
}

/// The most a search's answer can still gain from its edition's songs, their lengths and having no rival.
const STILL_TO_GAIN: i32 = 25;

fn by_name(ctx: &Ctx, key: &str, mine: &Mine, want_genres: bool) -> Result<Kept, Failure> {
    let nothing = || {
        note(ctx.conn, key, Note { state: "none", external: None, edition: None, score: None, reasons: vec![], look: false });
        Ok(Kept::Nothing)
    };
    // The name MusicBrainz knows the artist by, when it is another one (`artist_lookup.rs`)
    let other = crate::artist_lookup::other_name(ctx.conn, &mine.artist).map(|artist| Mine { artist, folder: None, ..mine.clone() });
    let found = search_for(ctx.mb, mine, other.as_ref())?;
    let Some(best) = found.first().map(|f| f.score.points).filter(|p| p + STILL_TO_GAIN >= LEAST) else { return nothing() };
    // The best answer, and the next when it is nearly as good, are looked at with their editions; one more when no name
    // is plainly the album's, as then it is the songs that decide.
    let look_at = if music_score::plain_enough(&found[0].score) { 2 } else { 3 };
    let mut tried = vec![];
    for f in found.iter().take(look_at).filter(|f| best - f.score.points <= 10) {
        let editions = editions_of(ctx, &f.album.id)?;
        let edition = music_score::pick(mine, &editions).cloned();
        tried.push((music_score::with_edition(&f.score, mine, edition.as_ref()), &f.album, edition, f.folder));
    }
    tried.sort_by(|a, b| b.0.points.cmp(&a.0.points));
    let rival = tried.get(1).map(|t| t.0.points).or_else(|| found.get(1).map(|f| f.score.points));
    let (score, album, edition, folder) = tried.remove(0);
    let guess = if folder { mine.by_folder() } else { None };
    let mine = guess.as_ref().unwrap_or(mine);
    if score.points + 10 < LEAST {
        return nothing();
    }
    let release = match &edition {
        Some(e) => match ctx.mb.release(&e.id) {
            Ok(r) => Some(r),
            Err(Failure::NotFound) => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    let score = music_score::settle(score, mine, release.as_ref(), rival);
    if score.points < LEAST {
        return nothing();
    }
    let n = Note { state: "matched", external: None, edition: None, score: Some(score.points), reasons: score.reasons.iter().map(|r| r.to_string()).collect(), look: score.points < AUTO };
    match release {
        Some(r) => keep(ctx, key, &r, want_genres, n),
        // An album with no edition that can be read: known by its name, its kind and its date alone.
        None => {
            let album = with_genres(ctx, album.clone(), want_genres)?;
            keep_doc(ctx.conn, "group", &album.id, &album);
            note(ctx.conn, key, Note { external: Some(&album.id), ..n });
            Ok(Kept::Whole)
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The person's own answers

pub(crate) fn stored(e: rusqlite::Error) -> Failure {
    Failure::Other(e.to_string())
}

fn choose(conn: &Connection, key: &str, external: Option<&str>) -> rusqlite::Result<()> {
    choose_of(conn, KIND, key, external)
}

pub(crate) fn choose_of(conn: &Connection, kind: &str, key: &str, external: Option<&str>) -> rusqlite::Result<()> {
    // `tried_at` 0: should the album's details not be fetched now, they are asked for again by themselves.
    conn.execute("INSERT OR REPLACE INTO music_lookups(kind, key, state, external_id, tried_at) VALUES (?1, ?2, ?3, ?4, 0)", params![kind, key, if external.is_some() { "chosen" } else { "removed" }, external]).map(|_| ())
}

/// The albums whose kept edition was asked for before songs had credits (Round T): each is asked for once more,
/// behind everything else.
pub fn without_credits(conn: &Connection) -> HashSet<String> {
    conn.prepare(
        "SELECT l.key FROM music_lookups l JOIN music_docs d ON d.kind = 'release' AND d.id = l.edition AND d.lang = ''
         WHERE l.kind = 'album' AND l.state IN ('matched', 'chosen') AND IFNULL(json_extract(d.json, '$.credits'), 0) = 0",
    )
    .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
    .unwrap_or_default()
}

/// Asks once more for the edition an album was taken for, with its songs' credits; nothing else changes. One that
/// MusicBrainz has no more is marked as asked, and keeps what it had.
pub fn credits_again(ctx: &Ctx, key: &str) -> Result<Kept, Failure> {
    let Some((group, id)) = row(ctx.conn, key).filter(|r| matches!(r.state.as_str(), "matched" | "chosen")).and_then(|r| Some((r.external?, r.edition?))) else { return Ok(Kept::Nothing) };
    match ctx.mb.release(&id) {
        Ok(release) if release.album.id == group => {
            keep_doc(ctx.conn, "release", &id, &release);
            Ok(Kept::Whole)
        }
        Ok(_) | Err(Failure::NotFound) => {
            if let Some(old) = doc::<Release>(ctx.conn, "release", &id) {
                keep_doc(ctx.conn, "release", &id, &Release { credits: true, ..old });
            }
            Ok(Kept::Nothing)
        }
        Err(e) => Err(e),
    }
}

/// "Find it…": the person picked this album of MusicBrainz's. It is fetched before anything is changed.
pub fn rematch(ctx: &Ctx, key: &str, mine: &Mine, group: &str, want_genres: bool) -> Result<Kept, Failure> {
    // Its editions, when a try a moment ago got as far as them, are not asked for again.
    let kept = doc::<Vec<Edition>>(ctx.conn, "editions", group).filter(|e| !e.is_empty());
    let release = match kept.as_deref().and_then(|editions| music_score::pick(mine, editions)) {
        Some(e) => match ctx.mb.release(&e.id) {
            Ok(r) => Some(r),
            Err(Failure::NotFound) => edition_of(ctx, group, None, mine)?,
            Err(e) => return Err(e),
        },
        None => edition_of(ctx, group, None, mine)?,
    }
    .ok_or(Failure::NotFound)?;
    choose(ctx.conn, key, Some(group)).map_err(stored)?;
    keep(ctx, key, &release, want_genres, Note { state: "chosen", external: None, edition: None, score: None, reasons: vec![], look: false })
}

/// "This has no match": what was taken for it is let go, and it is never asked about again.
pub fn remove_match(conn: &Connection, key: &str) -> Result<(), Failure> {
    choose(conn, key, None).map_err(stored)
}

/// "Which edition?": the editions of the album this one was taken for.
pub fn editions(ctx: &Ctx, key: &str, ask: bool) -> Result<Vec<Edition>, Failure> {
    let Some(group) = row(ctx.conn, key).filter(|r| matches!(r.state.as_str(), "matched" | "chosen")).and_then(|r| r.external) else { return Ok(vec![]) };
    match doc::<Vec<Edition>>(ctx.conn, "editions", &group) {
        Some(kept) if !kept.is_empty() => Ok(kept),
        _ if ask => editions_of(ctx, &group),
        // Nothing is asked while "Look up my music" is off: only what is here already.
        _ => Ok(vec![]),
    }
}

/// The person picked an edition (`release`), or gave the choice back (`None`: the one the files fit best).
pub fn set_edition(ctx: &Ctx, key: &str, mine: &Mine, release: Option<&str>) -> Result<(), Failure> {
    let Some(group) = row(ctx.conn, key).filter(|r| matches!(r.state.as_str(), "matched" | "chosen")).and_then(|r| r.external) else { return Err(Failure::NotFound) };
    let taken = match release {
        Some(id) => {
            let r = ctx.mb.release(id)?;
            if r.album.id != group {
                return Err(Failure::Other("that edition is of another album".into()));
            }
            r
        }
        None => edition_of(ctx, &group, None, mine)?.ok_or(Failure::NotFound)?,
    };
    keep_doc(ctx.conn, "release", &taken.edition.id, &taken);
    ctx.conn.execute("UPDATE music_lookups SET edition = ?3, edition_own = ?4 WHERE kind = ?1 AND key = ?2", params![KIND, key, taken.edition.id, release.is_some()]).map(|_| ()).map_err(stored)
}

/// An answer of "Find it…".
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub artist: String,
    /// "Album", "EP", "Single"…, and what else it is ("Live", "Compilation"…).
    pub primary: Option<String>,
    pub secondary: Vec<String>,
    pub year: Option<u32>,
}

/// MusicBrainz's albums of that name, by that artist when one is given, the closest first ("Find it online…"). Names
/// that are only close come after the ones that fit.
pub fn search(mb: &Mb, artist: &str, title: &str) -> Result<Vec<Candidate>, Failure> {
    if title.trim().is_empty() {
        return Ok(vec![]);
    }
    let (artist, title) = (artist.trim(), title.trim());
    let mut found = mb.search(artist, title, 12)?;
    if found.len() < 6 {
        for a in mb.search_words(artist, title, 25)? {
            if !found.iter().any(|f| f.id == a.id) {
                found.push(a);
            }
        }
    }
    let typed = Mine { artist: artist.into(), title: title.into(), ..Default::default() };
    let points = |a: &Album| if artist.is_empty() { music_score::name_points(title, &a.title).0 } else { music_score::first(&typed, a).points };
    // Between those that are as good, the one that shares the most words
    let alike = |a: &Album| (names::closeness(&names::clean(title).name, &names::clean(&a.title).name) * 100.0) as i32;
    found.sort_by_key(|a| std::cmp::Reverse((points(a), alike(a))));
    Ok(found
        .into_iter()
        .take(12)
        .map(|a| Candidate { year: a.year(), artist: a.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "), id: a.id, title: a.title, primary: a.primary, secondary: a.secondary })
        .collect())
}

// ---------------------------------------------------------------------------------------------------------------
// What the pages show

/// What an album's own files say, beside which MusicBrainz's facts are shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Own {
    pub genres: Vec<String>,
    pub label: Option<String>,
    pub songs: usize,
    /// Its songs, by their ids in the library, as their files say.
    pub tracks: Vec<(String, MySong)>,
}

/// A song here as the edition's track list has it (Round T).
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    /// Its id in the library.
    pub track: String,
    /// Its artists as the track list credits them, by their ids at MusicBrainz: on a compilation, each song's own.
    pub artists: Vec<Credit>,
    pub credits: Credits,
}

/// A song of the edition's track list that is not here.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Absent {
    pub disc: u32,
    /// Its place on its disc, counted from 1.
    pub number: u32,
    pub title: String,
    /// Seconds, when the track list says.
    pub secs: Option<u32>,
    /// Its artists as the track list credits them: "Joni Mitchell, James Taylor".
    pub artist: String,
}

/// What is known of one album beyond its songs.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlbumInfo {
    /// "matched", "chosen" (the person's pick), "none", "removed" (the person said it has no match) or "failed";
    /// nothing for an album that was not asked about.
    pub state: Option<String>,
    /// Its match wants a person's look, and why.
    pub look: bool,
    pub reasons: Vec<String>,
    /// What it was taken for, as MusicBrainz names it.
    pub found: Option<String>,
    pub found_artist: Option<String>,
    /// MusicBrainz's id of the album.
    pub group: Option<String>,
    /// "Album", "EP", "Single", "Broadcast", "Other"; and "Compilation", "Live", "Soundtrack"…
    pub primary: Option<String>,
    pub secondary: Vec<String>,
    /// When it first came out: "1971-06-22", "1971-06" or "1971".
    pub first: Option<String>,
    /// The files' own label, else the edition's.
    pub label: Option<String>,
    pub catalog: Option<String>,
    /// The files' own genres; MusicBrainz's only when the files name none (`genres_online`).
    pub genres: Vec<String>,
    pub genres_online: bool,
    /// The edition its songs are taken for, whether the person picked it, and how many songs it holds.
    pub edition: Option<String>,
    pub edition_own: bool,
    pub edition_songs: Option<u32>,
    /// How many of its songs are here.
    pub songs: u32,
    /// Its songs here that are on the edition's track list, with what the list says of them.
    pub listed: Vec<Listed>,
    /// The songs of the edition's track list that are not here, in its order: the album's page shows them greyed
    /// out. None for a match that still wants a look, or when fewer than half of the songs here are on that list
    /// (another edition, another language: the list would only repeat them under other names).
    pub absent: Vec<Absent>,
    /// Albums are looked up, and this one may be: "Look up my music" is on and its folder's switch too.
    pub on: bool,
}

pub fn info(conn: &Connection, key: &str, own: &Own) -> AlbumInfo {
    let mut info = AlbumInfo { genres: own.genres.clone(), label: own.label.clone(), songs: own.songs as u32, ..Default::default() };
    let Some(r) = row(conn, key) else { return info };
    info.state = Some(r.state.clone());
    if !matches!(r.state.as_str(), "matched" | "chosen") {
        return info;
    }
    info.look = r.state == "matched" && r.look && !r.seen_ok;
    info.reasons = r.reasons;
    info.group = r.external.clone();
    if let Some(album) = r.external.as_deref().and_then(|id| doc::<Album>(conn, "group", id)) {
        info.found = Some(album.title);
        info.found_artist = Some(album.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")).filter(|a| !a.is_empty());
        info.primary = album.primary;
        info.secondary = album.secondary;
        info.first = album.first;
        if info.genres.is_empty() && !album.genres.is_empty() {
            info.genres = album.genres;
            info.genres_online = true;
        }
    }
    if let Some(release) = r.edition.as_deref().and_then(|id| doc::<Release>(conn, "release", id)) {
        info.edition = Some(release.edition.id.clone());
        info.edition_own = r.edition_own;
        info.edition_songs = Some(release.edition.songs()).filter(|n| *n > 0);
        if info.label.is_none() {
            if let Some(l) = release.edition.labels.first() {
                info.label = Some(l.name.clone());
                info.catalog = l.catalog.clone();
            }
        }
        let mine: Vec<MySong> = own.tracks.iter().map(|t| t.1.clone()).collect();
        let fits = music_score::fit(&mine, &release);
        let here: HashSet<usize> = fits.iter().flatten().copied().collect();
        if !info.look && !here.is_empty() && here.len() * 2 >= own.tracks.len() {
            info.absent = release
                .songs
                .iter()
                .enumerate()
                .filter(|(at, _)| !here.contains(at))
                .map(|(_, s)| Absent {
                    disc: s.disc,
                    number: s.position,
                    title: s.title.clone(),
                    secs: s.length.map(|l| (l as f64 / 1000.0).round() as u32),
                    artist: s.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "),
                })
                .collect();
        }
        info.listed = fits
            .into_iter()
            .zip(&own.tracks)
            .filter_map(|(at, (track, _))| {
                let song = &release.songs[at?];
                Some(Listed { track: track.clone(), artists: song.artists.clone(), credits: song.credits.clone() })
            })
            .collect();
    }
    info
}

/// One of the two albums that are held side by side.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub songs: u32,
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SideSong {
    pub number: Option<u32>,
    pub title: String,
    /// Seconds, when they are known.
    pub secs: Option<f64>,
}

/// A song of both, or of one of them, and what does not agree: "number", "title", "duration".
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub disc: u32,
    pub mine: Option<SideSong>,
    pub theirs: Option<SideSong>,
    pub differs: Vec<&'static str>,
}

/// An album here beside the one it was taken for (Plan 13, step 2).
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub mine: Side,
    pub found: Side,
    /// In the edition's order, a song that is only here after the one it follows. None when no edition is known.
    pub rows: Vec<Pair>,
    pub reasons: Vec<String>,
}

/// An album here beside the one it was taken for, song by song. Which song is which is what the album's page goes by
/// too (`music_score::fit`). Nothing for an album that was taken for none.
pub fn compare(conn: &Connection, key: &str, mine: &Mine) -> Option<Compared> {
    let r = row(conn, key).filter(|r| matches!(r.state.as_str(), "matched" | "chosen"))?;
    let release = r.edition.as_deref().and_then(|id| doc::<Release>(conn, "release", id));
    let album = r.external.as_deref().and_then(|id| doc::<Album>(conn, "group", id)).or_else(|| release.as_ref().map(|r| r.album.clone()))?;
    let year = album.year();
    let found = Side {
        title: album.title,
        artist: album.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "),
        year,
        songs: release.as_ref().map_or(0, |r| r.songs.len() as u32),
    };
    let here = Side { title: mine.title.clone(), artist: mine.artist.clone(), year: mine.year, songs: mine.songs.len() as u32 };
    let mut rows: Vec<((u32, u32, bool), Pair)> = vec![];
    if let Some(release) = &release {
        let several = release.songs.iter().any(|s| s.disc != release.songs[0].disc);
        let fits = music_score::fit(&mine.songs, release);
        let ours = |s: &MySong| SideSong { number: s.number, title: s.title.clone(), secs: Some(s.secs).filter(|n| *n > 0.0) };
        for (at, t) in release.songs.iter().enumerate() {
            let s = fits.iter().position(|f| *f == Some(at)).map(|i| &mine.songs[i]);
            let theirs = SideSong { number: Some(t.position), title: t.title.clone(), secs: t.length.map(|l| l as f64 / 1000.0) };
            let mut differs = vec![];
            if let Some(s) = s {
                if s.number.is_some_and(|n| n != t.position) || (several && s.disc.is_some_and(|d| d != t.disc)) {
                    differs.push("number");
                }
                if !music_score::same(&music_score::plain(&s.title), &music_score::plain(&t.title)) {
                    differs.push("title");
                }
                if theirs.secs.is_some_and(|l| s.secs > 0.0 && (l - s.secs).abs() > music_score::APART) {
                    differs.push("duration");
                }
            }
            rows.push(((t.disc, t.position, false), Pair { disc: t.disc, mine: s.map(ours), theirs: Some(theirs), differs }));
        }
        for (s, _) in mine.songs.iter().zip(&fits).filter(|(_, f)| f.is_none()) {
            let disc = s.disc.filter(|_| several).unwrap_or(release.songs.first().map_or(1, |t| t.disc));
            rows.push(((disc, s.number.unwrap_or(u32::MAX), true), Pair { disc, mine: Some(ours(s)), theirs: None, differs: vec![] }));
        }
        rows.sort_by_key(|r| r.0);
    }
    Some(Compared { mine: here, found, rows: rows.into_iter().map(|r| r.1).collect(), reasons: r.reasons })
}

/// A song's number, and its disc, when its file names none (Round T).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub number: Option<u32>,
    pub disc: Option<u32>,
}

/// Where the songs of these albums (key, their songs by id) stand on the edition each was taken for: a number for
/// a song whose file names none, and a disc when the edition has several and the file names none. What a file
/// names is never replaced. Only the albums that were matched, and only the songs that fit their track list.
pub fn places(conn: &Connection, albums: &[(String, Vec<(String, MySong)>)]) -> HashMap<String, Place> {
    // Only the editions that can fill something are read: of an album with a song that has no number, or with one
    // that has no disc when the edition has several.
    let of = |missing: fn(&MySong) -> bool| serde_json::to_string(&albums.iter().filter(|a| a.1.iter().any(|s| missing(&s.1))).map(|a| a.0.as_str()).collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into());
    let (numbers, discs) = (of(|s| s.number.is_none()), of(|s| s.disc.is_none()));
    if numbers == "[]" && discs == "[]" {
        return HashMap::new();
    }
    let editions: HashMap<String, String> = conn
        .prepare(
            "SELECT l.key, d.json FROM music_lookups l JOIN music_docs d ON d.kind = 'release' AND d.id = l.edition AND d.lang = ''
             WHERE l.kind = 'album' AND l.state IN ('matched', 'chosen')
               AND (l.key IN (SELECT value FROM json_each(?1)) OR (l.key IN (SELECT value FROM json_each(?2)) AND json_array_length(d.json, '$.edition.discs') > 1))",
        )
        .and_then(|mut st| st.query_map([numbers, discs], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    let mut out = HashMap::new();
    for (key, songs) in albums {
        let Some(release) = editions.get(key).and_then(|j| serde_json::from_str::<Release>(j).ok()) else { continue };
        let discs = release.edition.discs.len().max(release.songs.iter().map(|s| s.disc).collect::<HashSet<_>>().len());
        let mine: Vec<MySong> = songs.iter().map(|s| s.1.clone()).collect();
        for ((id, s), at) in songs.iter().zip(music_score::fit(&mine, &release)) {
            let Some(theirs) = at.map(|at| &release.songs[at]) else { continue };
            let place = Place { number: s.number.is_none().then_some(theirs.position), disc: (s.disc.is_none() && discs > 1).then_some(theirs.disc) };
            if place != Place::default() {
                out.insert(id.clone(), place);
            }
        }
    }
    out
}

/// The matches that are sure: a person's own pick, or one found by itself that does not want a look (or was
/// looked at and said to be right).
pub(crate) const SURE: &str = "(l.state = 'chosen' OR (l.state = 'matched' AND (l.look = 0 OR l.seen_ok = 1)))";

/// The album of MusicBrainz's each album here was matched with, by key, for the matches that are sure: albums
/// that share one are one album (`library::merge_matched`).
pub fn sure_groups(conn: &Connection) -> HashMap<String, String> {
    conn.prepare(&format!("SELECT l.key, l.external_id FROM music_lookups l WHERE l.kind = 'album' AND l.external_id IS NOT NULL AND {SURE}"))
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default()
}

/// How many songs the edition each album was matched with holds, by key, for the matches that are sure.
pub fn edition_sizes(conn: &Connection) -> HashMap<String, u32> {
    conn.prepare(&format!(
        "SELECT l.key, (SELECT sum(value) FROM json_each(d.json, '$.edition.discs'))
         FROM music_lookups l JOIN music_docs d ON d.kind = 'release' AND d.id = l.edition AND d.lang = ''
         WHERE l.kind = 'album' AND {SURE}"
    ))
    .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<u32>>(1)?.unwrap_or(0))))?.collect())
    .unwrap_or_default()
}

/// What a person said of an album stays with it when it is kept under another name than before: the discs of a set
/// were albums of their own, and an album went by its first song's artist. Its match is theirs when they picked it,
/// said it was right or said there is none; what was only found is asked again. Its heart comes along too.
pub fn follow(conn: &Connection, albums: &[crate::library::LibAlbum]) -> rusqlite::Result<()> {
    if albums.iter().all(|a| a.former.is_empty()) {
        return Ok(());
    }
    let mut asked: HashSet<String> = conn.prepare("SELECT key FROM music_lookups WHERE kind = 'album'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let hearts: HashSet<String> = conn.prepare("SELECT key FROM saved WHERE kind = 'album'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let heart = |artist: &str, title: &str| format!("{artist}\n{title}").to_lowercase();
    let names = |a: &crate::library::LibAlbum| a.said.as_ref().map_or_else(|| heart(&a.artist, &a.title), |s| heart(&s.artist, &s.title));
    // A name another album still goes by is that album's.
    let taken: HashSet<&str> = albums.iter().map(|a| a.key.as_str()).collect();
    let taken_hearts: HashSet<String> = if hearts.is_empty() { HashSet::new() } else { albums.iter().map(names).collect() };
    for a in albums.iter().filter(|a| !a.former.is_empty()) {
        let keys: Vec<String> = a.former.iter().map(|(artist, title)| key(artist, title)).filter(|k| !taken.contains(k.as_str()) && asked.contains(k)).collect();
        if !keys.is_empty() && !asked.contains(&a.key) {
            let theirs: Option<String> = conn
                .query_row(
                    "SELECT key FROM music_lookups WHERE kind = 'album' AND key IN (SELECT value FROM json_each(?1)) AND (state IN ('chosen', 'removed') OR (state = 'matched' AND seen_ok = 1))
                     ORDER BY CASE state WHEN 'chosen' THEN 0 WHEN 'matched' THEN 1 ELSE 2 END, tried_at DESC LIMIT 1",
                    [serde_json::to_string(&keys).unwrap_or_default()],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(from) = theirs {
                conn.execute("UPDATE music_lookups SET key = ?2 WHERE kind = 'album' AND key = ?1", params![from, a.key])?;
                asked.insert(a.key.clone());
            }
        }
        for was in a.former.iter().map(|(artist, title)| heart(artist, title)).filter(|h| hearts.contains(h) && !taken_hearts.contains(h)) {
            conn.execute("UPDATE OR IGNORE saved SET key = ?2 WHERE kind = 'album' AND key = ?1", params![was, names(a)])?;
            conn.execute("DELETE FROM saved WHERE kind = 'album' AND key = ?1", [&was])?;
        }
    }
    Ok(())
}

/// The year an album first came out, for the albums that were matched: the library fills an album's year with it
/// when its files name none.
pub fn first_years(conn: &Connection) -> rusqlite::Result<Vec<(String, u32)>> {
    let rows: Vec<(String, Option<String>)> = conn
        .prepare(
            "SELECT l.key, json_extract(d.json, '$.first') FROM music_lookups l JOIN music_docs d ON d.kind = 'group' AND d.id = l.external_id AND d.lang = ''
             WHERE l.kind = 'album' AND l.state IN ('matched', 'chosen')",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(key, first)| Some((key, first?.get(..4)?.parse::<u32>().ok().filter(|y| *y > 1800)?))).collect())
}

/// MusicBrainz's id of the album an album here was taken for.
pub fn group_of(conn: &Connection, key: &str) -> Option<String> {
    row(conn, key).filter(|r| matches!(r.state.as_str(), "matched" | "chosen")).and_then(|r| r.external)
}

/// An album that wants a person's look: an unsure match, or one nothing was found for.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub key: String,
    pub found: Option<String>,
    pub found_artist: Option<String>,
    pub year: Option<u32>,
    pub reasons: Vec<String>,
}

const TO_LOOK: &str = "FROM music_lookups l WHERE l.kind = 'album' AND l.seen_ok = 0 AND (l.state = 'none' OR (l.state = 'matched' AND l.look = 1))";

pub fn to_look(conn: &Connection) -> Vec<Asked> {
    let rows: Vec<(String, String, Option<String>, Option<String>)> = conn
        .prepare(&format!("SELECT l.key, l.state, l.external_id, l.reasons {TO_LOOK} ORDER BY l.key"))
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect())
        .unwrap_or_default();
    rows.into_iter()
        .map(|(key, state, external, reasons)| {
            let album = external.filter(|_| state == "matched").and_then(|id| doc::<Album>(conn, "group", &id));
            Asked {
                key,
                year: album.as_ref().and_then(Album::year),
                found_artist: album.as_ref().map(|a| a.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")).filter(|a| !a.is_empty()),
                found: album.map(|a| a.title),
                reasons: reasons_of(reasons),
            }
        })
        .collect()
}

/// How many of them there are, without those that were made one with another album (`also`): they are not listed.
pub fn look_count(conn: &Connection, also: &HashSet<String>) -> u64 {
    let keys: Vec<String> = conn.prepare(&format!("SELECT l.key {TO_LOOK}")).and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    keys.iter().filter(|k| !also.contains(*k)).count() as u64
}

/// How many albums were found, and how many were asked about and not found.
pub fn counts(conn: &Connection) -> (u64, u64) {
    let of = |states: &str| conn.query_row(&format!("SELECT count(*) FROM music_lookups WHERE kind = 'album' AND state IN ({states})"), [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
    (of("'matched', 'chosen'"), of("'none'"))
}

/// The person looked: it is right as it is (or it has no match and needs none).
pub fn seen_ok(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE music_lookups SET seen_ok = 1 WHERE kind = ?1 AND key = ?2", params![KIND, key]).map(|_| ())
}

/// The search as it is now (Plan 13: by the best match). Raised when it changes so much that what found nothing is
/// worth asking again.
const SEARCH: &str = "2";

/// What an older search found nothing for is asked again, once: albums, and covers asked for by name. Whether it was.
pub fn search_is_new(conn: &Connection) -> rusqlite::Result<bool> {
    if online::setting(conn, "music_search").as_deref() == Some(SEARCH) {
        return Ok(false);
    }
    ask_unfound_again(conn)?;
    conn.execute("DELETE FROM album_art WHERE state = 'none' AND key NOT LIKE 'g:%'", [])?;
    online::set_setting(conn, "music_search", SEARCH)?;
    Ok(true)
}

/// "Look up now": what found nothing, or got no answer, is asked again, albums and artists.
pub fn ask_unfound_again(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM music_lookups WHERE kind IN ('album', 'artist') AND (state = 'failed' OR (state = 'none' AND seen_ok = 0))", []).map(|_| ())
}

/// What was asked about albums that are in the library no more is let go, with what was kept of MusicBrainz's
/// answers for them.
pub fn prune(conn: &Connection, here: &HashSet<String>) -> usize {
    let keys: Vec<String> = conn.prepare("SELECT key FROM music_lookups WHERE kind = 'album'").and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    let gone: Vec<&String> = keys.iter().filter(|k| !here.contains(*k)).collect();
    for key in &gone {
        let _ = conn.execute("DELETE FROM music_lookups WHERE kind = 'album' AND key = ?1", [key]);
    }
    if !gone.is_empty() {
        let _ = conn.execute_batch(
            "DELETE FROM music_docs WHERE kind IN ('group', 'editions') AND id NOT IN (SELECT external_id FROM music_lookups WHERE external_id IS NOT NULL);
             DELETE FROM music_docs WHERE kind = 'release' AND id NOT IN (SELECT edition FROM music_lookups WHERE edition IS NOT NULL);",
        );
    }
    gone.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;
    use crate::online::Http;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const JONI: &str = "a6de8ef9-b1a2-4e62-b0b7-8d7e5a1e0a11";
    const BLUE: &str = "11111111-1111-4111-8111-111111111111";
    const BLUE_LIVE: &str = "22222222-2222-4222-8222-222222222222";
    const FOLK: &str = "33333333-3333-4333-8333-333333333333";

    fn group(id: &str, title: &str, artist: (&str, &str), first: &str, primary: &str, secondary: &[&str]) -> Value {
        json!({ "id": id, "score": 100, "title": title, "primary-type": primary, "secondary-types": secondary, "first-release-date": first,
                "artist-credit": [{ "name": artist.1, "artist": { "id": artist.0, "name": artist.1 } }] })
    }

    fn listed(id: &str, songs: u32, date: &str) -> Value {
        json!({ "id": id, "title": "x", "status": "Official", "date": date, "country": "US", "label-info": [{ "catalog-number": "MS 2038", "label": { "name": "Reprise" } }],
                "media": [{ "position": 1, "format": "CD", "track-count": songs }] })
    }

    fn release(id: &str, of: Value, songs: u32, secs: u64) -> Value {
        let tracks: Vec<Value> = (1..=songs).map(|n| json!({ "position": n, "number": n.to_string(), "title": format!("Song {n}"), "length": secs * 1000, "recording": { "id": format!("r{n}"), "title": format!("Song {n}") } })).collect();
        let mut v = listed(id, songs, "1971-06-22");
        v["media"][0]["tracks"] = json!(tracks);
        v["release-group"] = of;
        v
    }

    fn body(v: Value) -> Vec<u8> {
        v.to_string().into_bytes()
    }

    fn browse(group: &str) -> String {
        format!("/release?release-group={group}&inc=media%2Blabels&limit=100&fmt=json")
    }

    fn mine(artist: &str, title: &str, songs: u32) -> Mine {
        Mine { artist: artist.into(), title: title.into(), year: None, songs: (1..=songs).map(|n| MySong { disc: None, number: Some(n), title: format!("Song {n}"), secs: 200.0 }).collect(), guessed: false, folder: None }
    }

    fn state(conn: &Connection, key: &str) -> (String, Option<String>, Option<i32>, bool) {
        let r = row(conn, key).unwrap();
        (r.state, r.external, r.score, r.look)
    }

    fn joni() -> (&'static str, &'static str) {
        (JONI, "Joni Mitchell")
    }

    #[test]
    fn an_albums_key_keeps_its_number_and_what_is_never_asked_about_is_left_out() {
        assert_eq!(key("Led Zeppelin", "Led Zeppelin II"), "led zeppelin|led zeppelin 2");
        assert_ne!(key("Led Zeppelin", "Led Zeppelin II"), key("Led Zeppelin", "Led Zeppelin"));
        assert_eq!(key("", "English Folk"), "|english folk");
        // One artist; "Various Artists" or several artists are an album by many
        assert_eq!(said("Blue", &["Joni Mitchell", "joni mitchell"], Some(1971), vec![]).map(|m| (m.artist, m.guessed)), Some(("Joni Mitchell".into(), false)));
        assert_eq!(said("English Folk", &["Various Artists"], None, vec![]).map(|m| m.artist), Some(String::new()));
        assert_eq!(said("English Folk", &["Bella Hardy", "Jim Moray"], None, vec![]).map(|m| m.artist), Some(String::new()));
        // Files without tags: only a folder that reads "Artist - Album", and that is a guess
        let guess = said("Joni Mitchell - Blue", &["", ""], None, vec![]).unwrap();
        assert_eq!((guess.artist.as_str(), guess.title.as_str(), guess.guessed), ("Joni Mitchell", "Blue", true));
        assert_eq!(said("Recordings", &[""], None, vec![]), None);
        assert_eq!(said("", &["Joni Mitchell"], None, vec![]), None, "the songs without an album");
    }

    #[test]
    fn ids_in_the_tags_need_one_call_and_are_sure() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let fake = Fake::start(vec![("/release/e1", 200, body(release("e1", blue(), 10, 200))), ("/release/e2", 200, body(release("e2", blue(), 10, 200))), ("/release", 200, body(json!({ "releases": [listed("e2", 10, "1971")] })))]);
        let (http, conn) = (Http::new(), db::memory());
        let calls = AtomicUsize::new(0);
        let pause = || {
            calls.fetch_add(1, Ordering::SeqCst);
        };
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &pause };
        let ctx = Ctx { conn: &conn, mb: &mb };
        // The edition's id: one call, whatever the files call the album
        let named = mine("J. Mitchell", "Blue (my copy)", 10);
        assert_eq!(album(&ctx, "k1", &named, &TagIds { release: Some("e1".into()), group: Some(BLUE.into()) }, false), Ok(Kept::Whole));
        assert_eq!(fake.asked().len(), 1);
        assert_eq!(state(&conn, "k1"), ("matched".into(), Some(BLUE.into()), Some(100), false));
        let of = info(&conn, "k1", &Own { genres: vec!["Folk".into()], label: None, songs: 10, ..Default::default() });
        assert_eq!((of.found.as_deref(), of.found_artist.as_deref(), of.primary.as_deref(), of.first.as_deref()), (Some("Blue"), Some("Joni Mitchell"), Some("Album"), Some("1971-06-22")));
        assert_eq!((of.label.as_deref(), of.catalog.as_deref(), of.edition.as_deref(), of.edition_songs, of.songs), (Some("Reprise"), Some("MS 2038"), Some("e1"), Some(10), 10));
        assert_eq!((of.genres.clone(), of.genres_online, of.reasons.clone(), of.look), (vec!["Folk".to_string()], false, vec!["tag-id".to_string()], false));
        // Only the album's id: its editions, then the one the songs fit
        assert_eq!(album(&ctx, "k2", &named, &TagIds { release: None, group: Some(BLUE.into()) }, false), Ok(Kept::Whole));
        assert_eq!(fake.asked().len(), 3);
        assert_eq!(row(&conn, "k2").unwrap().edition.as_deref(), Some("e2"));
        // The pause ran before every call
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        // An edition MusicBrainz has no more: on to the album's id
        assert_eq!(album(&ctx, "k3", &named, &TagIds { release: Some("gone".into()), group: Some(BLUE.into()) }, false), Ok(Kept::Whole));
        assert_eq!(row(&conn, "k3").unwrap().edition.as_deref(), Some("e2"));
    }

    #[test]
    fn an_album_is_found_by_name_and_a_part_of_it_loses_nothing() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let live = group(BLUE_LIVE, "Blue (Live)", joni(), "1999", "Album", &["Live"]);
        let fake = Fake::start(vec![
            ("/release-group/", 200, body(json!({ "release-groups": [live, blue()] }))),
            ("/release", 200, body(json!({ "releases": [listed("e-12", 12, "1971"), listed("e-10", 10, "1990")] }))),
            ("/release/e-12", 200, body(release("e-12", blue(), 12, 200))),
            ("/release/e-10", 200, body(release("e-10", blue(), 10, 200))),
            (&format!("/release-group/{BLUE}"), 200, body(json!({ "id": BLUE, "genres": [{ "name": "folk", "count": 9 }, { "name": "singer-songwriter", "count": 12 }, { "name": "pop", "count": 1 }] }))),
        ]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        // Nine of twelve songs: the edition that holds them all, and as sure as the whole album
        let part = Mine { songs: mine("", "", 12).songs.into_iter().filter(|s| s.number.is_some_and(|n| n <= 9)).collect(), ..mine("Joni Mitchell", "Blue", 0) };
        assert_eq!(album(&ctx, "part", &part, &TagIds::default(), true), Ok(Kept::Whole));
        let (st, external, score, look) = state(&conn, "part");
        assert_eq!((st.as_str(), external.as_deref(), look), ("matched", Some(BLUE), false));
        assert!(score.is_some_and(|s| s >= AUTO), "{score:?}");
        let asked = fake.asked();
        assert!(asked[0].contains("release-group/?query=") && asked[0].contains("Joni") && asked[0].contains("fmt=json"), "{}", asked[0]);
        // Search, the editions of the album and of the next best answer, one edition, and its genres since the
        // files name none
        assert_eq!(asked.len(), 5, "{asked:?}");
        let of = info(&conn, "part", &Own { genres: vec![], label: Some("My own label".into()), songs: 9, ..Default::default() });
        assert_eq!((of.songs, of.edition_songs, of.edition.as_deref()), (9, Some(10), Some("e-10")), "nine of ten: the edition nearest to what is here");
        assert_eq!((of.genres.clone(), of.genres_online), (vec!["singer-songwriter".to_string(), "folk".into(), "pop".into()], true));
        assert_eq!((of.label.as_deref(), of.catalog), (Some("My own label"), None), "the files' own label stays");
        // The whole album fits the edition of twelve
        assert_eq!(album(&ctx, "whole", &mine("Joni Mitchell", "Blue", 12), &TagIds::default(), false), Ok(Kept::Whole));
        assert_eq!(row(&conn, "whole").unwrap().edition.as_deref(), Some("e-12"));
        // Another artist's album of that name is no match, and that is written down
        assert_eq!(album(&ctx, "other", &mine("Somebody Else", "Blue", 10), &TagIds::default(), false), Ok(Kept::Nothing));
        assert_eq!(state(&conn, "other"), ("none".into(), None, None, false));
        assert_eq!(counts(&conn), (2, 1));
        // The year the album first came out, for a library whose files name none
        let mut years = first_years(&conn).unwrap();
        years.sort();
        assert_eq!(years, [("part".to_string(), 1971), ("whole".to_string(), 1971)]);
    }

    #[test]
    fn an_album_by_many_is_asked_as_various_artists_and_a_folders_name_is_never_sure() {
        let various = (crate::musicbrainz::VARIOUS, "Various Artists");
        let folk = || group(FOLK, "English Folk", various, "2001", "Album", &["Compilation"]);
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let fake = Fake::start(vec![("/release-group/", 200, body(json!({ "release-groups": [folk()] }))), ("/release", 200, body(json!({ "releases": [listed("f1", 12, "2001")] }))), ("/release/f1", 200, body(release("f1", folk(), 12, 200)))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let many = said("English Folk", &["Bella Hardy", "Jim Moray"], None, mine("", "", 12).songs).unwrap();
        assert_eq!(album(&ctx, "folk", &many, &TagIds::default(), false), Ok(Kept::Whole));
        assert!(fake.asked()[0].contains("Various"), "{}", fake.asked()[0]);
        let (_, _, score, look) = state(&conn, "folk");
        assert!(score.is_some_and(|s| s >= AUTO) && !look, "sure by its songs: {score:?}");
        assert_eq!(info(&conn, "folk", &Own::default()).secondary, ["Compilation"]);
        // Fewer songs than the edition holds: it may be this album, and it wants a look
        let some = Mine { songs: many.songs[..5].iter().map(|s| MySong { secs: 0.0, ..s.clone() }).collect(), ..many.clone() };
        assert_eq!(album(&ctx, "folk-part", &some, &TagIds::default(), false), Ok(Kept::Whole));
        let of = info(&conn, "folk-part", &Own { songs: 5, ..Default::default() });
        assert!(of.look && of.state.as_deref() == Some("matched"), "{of:?}");
        assert_eq!(to_look(&conn).iter().map(|a| (a.key.as_str(), a.found.as_deref(), a.year)).collect::<Vec<_>>(), [("folk-part", Some("English Folk"), Some(2001))]);
        // The person looked: it is right
        seen_ok(&conn, "folk-part").unwrap();
        assert_eq!((look_count(&conn, &HashSet::new()), info(&conn, "folk-part", &Own::default()).look), (0, false));

        // Files without tags in a folder "(1971) Joni Mitchell - Blue": a guess, until its songs agree
        fake.set("/release-group/", 200, body(json!({ "release-groups": [blue()] })));
        fake.set("/release", 200, body(json!({ "releases": [listed("e1", 10, "1971")] })));
        fake.set("/release/e1", 200, body(release("e1", blue(), 10, 200)));
        let guess = said("(1971) Joni Mitchell - Blue", &[""], None, mine("", "", 10).songs).unwrap();
        assert_eq!((guess.artist.as_str(), guess.title.as_str(), guess.year), ("Joni Mitchell", "Blue", Some(1971)));
        assert_eq!(album(&ctx, "guess", &guess, &TagIds::default(), false), Ok(Kept::Whole));
        let r = row(&conn, "guess").unwrap();
        assert!(r.score.is_some_and(|s| s >= AUTO) && !r.look && r.reasons.contains(&"guess".to_string()), "{r:?}");
        let part = Mine { songs: guess.songs[..6].to_vec(), ..guess };
        assert_eq!(album(&ctx, "guess-part", &part, &TagIds::default(), false), Ok(Kept::Whole));
        let r = row(&conn, "guess-part").unwrap();
        assert_eq!((r.score, r.look), (Some(AUTO - 1), true));
    }

    /// What was searched for, readable: each query of the addresses that were asked.
    fn queries(asked: &[String]) -> Vec<String> {
        let plain = |q: &str| q.replace("%22", "\"").replace("%3A", ":").replace("%28", "(").replace("%29", ")").replace("%7E", "~").replace("%27", "'").replace("%2C", ",").replace(['+'], " ").replace("%20", " ");
        asked.iter().filter_map(|a| a.split_once("query=")).map(|(_, q)| plain(q.split('&').next().unwrap())).collect()
    }

    #[test]
    fn a_name_that_fits_nothing_is_asked_shorter_then_by_its_words_then_as_its_folder_has_it() {
        let ljdlp = ("ljdlp", "Les Joyaux de la Princesse");
        let feu = || group(BLUE, "Croix de Bois - Croix de Feu", ljdlp, "2000", "EP", &[]);
        let fake = Fake::start(vec![("/release-group/", 200, body(json!({ "release-groups": [] }))), ("/release", 200, body(json!({ "releases": [listed("e1", 4, "2000")] }))), ("/release/e1", 200, body(release("e1", feu(), 4, 200)))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let folder = names::from_folder("(2000) Les Joyaux De La Princesse - Croix De Feu", None);
        let odd = Mine { folder, ..mine("(2000) L.J.D.L.P.", "Croix De Bois, Croix De Feu 10'' LP", 4) };
        assert_eq!(album(&ctx, "k", &odd, &TagIds::default(), false), Ok(Kept::Nothing));
        assert_eq!(
            queries(&fake.asked()),
            [
                "artist:\"(2000) L.J.D.L.P.\" AND releasegroup:\"Croix De Bois, Croix De Feu 10'' LP\"",
                "artist:\"L.J.D.L.P.\" AND releasegroup:\"Croix De Bois, Croix De Feu\"",
                "artist:(j OR p) AND releasegroup:(croix~1 OR bois OR feu)",
                "artist:(joyaux~1 OR princesse~1) AND releasegroup:(croix~1 OR feu)",
            ]
        );
        // The words find it among others: close, and sure since the four songs are as long
        let other = group(FOLK, "Croix de Guerre", ljdlp, "1999", "Album", &[]);
        fake.set("/release-group/", 200, body(json!({ "release-groups": [other, feu()] })));
        let near = mine("Les Joyeaux De La Princesse", "Croix De Bois, Croix De Feu 10'' LP", 4);
        assert_eq!(album(&ctx, "near", &near, &TagIds::default(), false), Ok(Kept::Whole));
        let r = row(&conn, "near").unwrap();
        assert_eq!((r.external.as_deref(), r.look, r.reasons.as_slice()), (Some(BLUE), false, &["cleaned".to_string(), "close-artist".into()][..]));
        // Not all of it is here: taken all the same, and shown to the person
        let part = Mine { songs: near.songs[..3].to_vec(), ..near.clone() };
        assert_eq!(album(&ctx, "part", &part, &TagIds::default(), false), Ok(Kept::Whole));
        assert!(row(&conn, "part").unwrap().look);
        // Found by the folder's name alone
        let lost = Mine { folder: names::from_folder("(2000) Les Joyaux De La Princesse - Croix De Bois - Croix De Feu", None), ..mine("Unknown", "Disc", 4) };
        assert_eq!(album(&ctx, "folder", &lost, &TagIds::default(), false), Ok(Kept::Whole));
        let r = row(&conn, "folder").unwrap();
        assert_eq!((r.external.as_deref(), r.look, r.reasons.as_slice()), (Some(BLUE), false, &["guess".to_string()][..]));
        // "Find it online…": the closest first
        let listed = search(&mb, "Les Joyeaux", "Croix De Feu").unwrap();
        assert_eq!(listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [BLUE, FOLK]);
    }

    #[test]
    fn a_question_the_service_does_not_take_is_no_answer_and_a_busy_one_waits() {
        let fake = Fake::start(vec![("/release-group/", 400, b"{}".to_vec())]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        assert_eq!(mb.search_words("Joni", "Blue", 25), Ok(vec![]));
        assert_eq!(mb.search_words("", "()", 25), Ok(vec![]));
        drop(conn);
    }

    #[test]
    fn what_an_older_search_did_not_find_is_asked_again_once() {
        let conn = db::memory();
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let fill = || {
            conn.execute_batch(
                "INSERT OR REPLACE INTO music_lookups(kind, key, state, external_id, tried_at, seen_ok) VALUES ('album', 'a', 'none', NULL, 5, 0), ('album', 'b', 'matched', 'x', 5, 0), ('album', 'c', 'removed', NULL, 5, 0), ('album', 'd', 'chosen', 'y', 5, 0);
                 INSERT OR REPLACE INTO album_art(key, state, tried_at) VALUES ('j|blue', 'none', 5), ('g:x', 'none', 5), ('j|hejira', 'found', 5);",
            )
            .unwrap()
        };
        fill();
        assert_eq!(search_is_new(&conn), Ok(true));
        assert_eq!((count("SELECT COUNT(*) FROM music_lookups"), count("SELECT COUNT(*) FROM music_lookups WHERE key = 'a'")), (3, 0));
        assert_eq!((count("SELECT COUNT(*) FROM album_art"), count("SELECT COUNT(*) FROM album_art WHERE key = 'j|blue'")), (2, 0));
        fill();
        assert_eq!(search_is_new(&conn), Ok(false));
        assert_eq!(count("SELECT COUNT(*) FROM music_lookups"), 4);
    }

    #[test]
    fn two_albums_that_are_as_good_want_a_look() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let again = || group(BLUE_LIVE, "Blue", joni(), "1971", "Album", &[]);
        let fake = Fake::start(vec![
            ("/release-group/", 200, body(json!({ "release-groups": [blue(), again()] }))),
            (&browse(BLUE), 200, body(json!({ "releases": [listed("e1", 12, "1971")] }))),
            (&browse(BLUE_LIVE), 200, body(json!({ "releases": [listed("e9", 12, "1971")] }))),
            ("/release/e1", 200, body(release("e1", blue(), 12, 200))),
        ]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        assert_eq!(album(&Ctx { conn: &conn, mb: &mb }, "k", &mine("Joni Mitchell", "Blue", 10), &TagIds::default(), false), Ok(Kept::Whole));
        let r = row(&conn, "k").unwrap();
        assert!(r.look && r.reasons.contains(&"several".to_string()), "{r:?}");
        // Search, both albums' editions, one edition
        assert_eq!(fake.asked().len(), 4, "{:?}", fake.asked());
    }

    #[test]
    fn a_persons_pick_and_their_no_are_never_undone() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let live = || group(BLUE_LIVE, "Blue (Live)", joni(), "1999", "Album", &["Live"]);
        let fake = Fake::start(vec![
            ("/release-group/", 200, body(json!({ "release-groups": [blue(), live()] }))),
            (&browse(BLUE), 200, body(json!({ "releases": [listed("e1", 10, "1971"), listed("e2", 10, "1990")] }))),
            (&browse(BLUE_LIVE), 200, body(json!({ "releases": [listed("l1", 10, "1999")] }))),
            ("/release/e1", 200, body(release("e1", blue(), 10, 200))),
            ("/release/e2", 200, body(release("e2", blue(), 10, 200))),
            ("/release/l1", 200, body(release("l1", live(), 10, 200))),
        ]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let me = mine("Joni Mitchell", "Blue", 10);
        assert_eq!(album(&ctx, "k", &me, &TagIds::default(), false), Ok(Kept::Whole));
        assert_eq!(group_of(&conn, "k").as_deref(), Some(BLUE));
        // "Find it…": the person says it is the live album
        assert_eq!(rematch(&ctx, "k", &me, BLUE_LIVE, false), Ok(Kept::Whole));
        assert_eq!(state(&conn, "k"), ("chosen".into(), Some(BLUE_LIVE.into()), None, false));
        // Asked again later (a refresh): by its id, and it stays their pick, whatever a search would say
        let before = fake.asked().len();
        assert_eq!(album(&ctx, "k", &me, &TagIds::default(), false), Ok(Kept::Whole));
        assert_eq!(state(&conn, "k").0, "chosen");
        assert_eq!(info(&conn, "k", &Own::default()).found.as_deref(), Some("Blue (Live)"));
        assert!(fake.asked()[before..].iter().all(|a| !a.contains("query=")), "no search for a pick");
        // An album MusicBrainz does not have is not taken, and nothing changes
        assert_eq!(rematch(&ctx, "k", &me, "nothing-there", false), Err(Failure::NotFound));
        assert_eq!(group_of(&conn, "k").as_deref(), Some(BLUE_LIVE));

        // "Which edition?": the person's edition stays over a refresh; given back, it is the one that fits
        assert_eq!(rematch(&ctx, "k", &me, BLUE, false), Ok(Kept::Whole));
        assert_eq!(editions(&ctx, "k", false).unwrap().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["e1", "e2"]);
        set_edition(&ctx, "k", &me, Some("e2")).unwrap();
        assert_eq!(album(&ctx, "k", &me, &TagIds::default(), false), Ok(Kept::Whole));
        let of = info(&conn, "k", &Own::default());
        assert_eq!((of.edition.as_deref(), of.edition_own), (Some("e2"), true));
        assert_eq!(set_edition(&ctx, "k", &me, Some("l1")), Err(Failure::Other("that edition is of another album".into())));
        set_edition(&ctx, "k", &me, None).unwrap();
        let of = info(&conn, "k", &Own::default());
        assert_eq!((of.edition.as_deref(), of.edition_own), (Some("e1"), false));

        // "This has no match": nothing is asked, now or ever
        remove_match(&conn, "k").unwrap();
        let before = fake.asked().len();
        assert_eq!(album(&ctx, "k", &me, &TagIds { release: Some("e1".into()), group: None }, true), Ok(Kept::Nothing));
        assert_eq!(fake.asked().len(), before);
        let of = info(&conn, "k", &Own { genres: vec!["Folk".into()], ..Default::default() });
        assert_eq!((of.state.as_deref(), of.found, of.genres), (Some("removed"), None, vec!["Folk".to_string()]));
        ask_unfound_again(&conn).unwrap();
        assert_eq!(state(&conn, "k").0, "removed");
    }

    #[test]
    fn a_refused_request_is_made_again_and_a_pick_is_kept_without_its_genres() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let genres = format!("/release-group/{BLUE}");
        let fake = Fake::start(vec![("/release/e1", 503, b"{}".to_vec()), (browse(BLUE).as_str(), 200, body(json!({ "releases": [listed("e1", 10, "1971-06-22")] }))), (genres.as_str(), 503, b"{}".to_vec())]);
        let (http, conn) = (Http::new(), db::memory());
        let calls = AtomicUsize::new(0);
        let pause = || {
            calls.fetch_add(1, Ordering::SeqCst);
        };
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &pause };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let me = mine("Joni Mitchell", "Blue", 10);
        // Refused for coming too fast: asked three times in all, each after its turn, and only then given up
        assert_eq!(rematch(&ctx, "k", &me, BLUE, true), Err(Failure::Busy(None)));
        assert_eq!(fake.asked().iter().filter(|a| a.starts_with("/release/e1")).count(), 3);
        assert_eq!(calls.load(Ordering::SeqCst), 4, "the editions once, the edition three times");
        assert!(row(&conn, "k").is_none(), "nothing is changed by a pick that could not be fetched");
        // The next try does not ask for the editions again, and the pick is kept though its genres are refused
        fake.set("/release/e1", 200, body(release("e1", blue(), 10, 200)));
        let before = fake.asked().len();
        assert_eq!(rematch(&ctx, "k", &me, BLUE, true), Ok(Kept::Whole));
        assert!(fake.asked()[before..].iter().all(|a| !a.starts_with("/release?")), "{:?}", &fake.asked()[before..]);
        assert_eq!(state(&conn, "k").0, "chosen");
        assert_eq!(info(&conn, "k", &Own::default()).found.as_deref(), Some("Blue"));
        // A lookup in the background still waits for its genres
        assert_eq!(album(&ctx, "other", &me, &TagIds { release: Some("e1".into()), group: None }, true), Err(Failure::Busy(None)));
    }

    #[test]
    fn the_songs_of_the_track_list_that_are_not_here_are_told() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let fake = Fake::start(vec![("/release/e1", 200, body(release("e1", blue(), 10, 200)))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let me = mine("Joni Mitchell", "Blue", 3);
        assert_eq!(album(&ctx, "k", &me, &TagIds { release: Some("e1".into()), group: None }, false), Ok(Kept::Whole));
        let own = |songs: &[MySong]| Own { songs: songs.len(), tracks: songs.iter().enumerate().map(|(i, s)| (format!("t{i}"), s.clone())).collect(), ..Default::default() };
        let of = info(&conn, "k", &own(&me.songs));
        assert_eq!(of.absent.len(), 7);
        assert_eq!(of.absent[0], Absent { disc: 1, number: 4, title: "Song 4".into(), secs: Some(200), artist: String::new() });
        // Songs that are mostly not on that list (another edition, another language): the list would only repeat them
        let others: Vec<MySong> = (1..=3).map(|n| MySong { title: format!("Chanson {n}"), secs: 100.0, ..Default::default() }).collect();
        assert_eq!(info(&conn, "k", &own(&others)).absent, vec![]);
        // What the library asks: which album it is, and how many songs it has. Not of a match that wants a look
        assert_eq!((sure_groups(&conn).get("k").map(String::as_str), edition_sizes(&conn).get("k").copied()), (Some(BLUE), Some(10)));
        conn.execute("UPDATE music_lookups SET look = 1 WHERE key = 'k'", []).unwrap();
        assert!(sure_groups(&conn).is_empty() && edition_sizes(&conn).is_empty() && info(&conn, "k", &own(&me.songs)).absent.is_empty());
    }

    #[test]
    fn an_album_stands_beside_the_one_it_was_taken_for_song_by_song() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let fake = Fake::start(vec![("/release/e1", 200, body(release("e1", blue(), 3, 200)))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let me = mine("Joni Mitchell", "Blue", 3);
        assert_eq!(compare(&conn, "k", &me), None);
        assert_eq!(album(&Ctx { conn: &conn, mb: &mb }, "k", &me, &TagIds { release: Some("e1".into()), group: None }, false), Ok(Kept::Whole));
        let song = |number: Option<u32>, title: &str, secs: f64| MySong { disc: None, number, title: title.into(), secs };
        // The second at another place, the third under another name but as long, one the edition does not have
        let ours = Mine { songs: vec![song(Some(1), "song 1", 204.0), song(Some(5), "Song 2", 90.0), song(Some(3), "Track 03", 200.0), song(Some(4), "Hidden", 61.0)], ..me };
        let c = compare(&conn, "k", &ours).unwrap();
        assert_eq!((c.found.title.as_str(), c.found.artist.as_str(), c.found.year, c.found.songs, c.mine.songs), ("Blue", "Joni Mitchell", Some(1971), 3, 4));
        let rows: Vec<_> = c.rows.iter().map(|r| (r.mine.as_ref().map(|s| s.title.as_str()), r.theirs.as_ref().map(|s| s.title.as_str()), r.differs.clone())).collect();
        assert_eq!(rows, [(Some("song 1"), Some("Song 1"), vec![]), (Some("Song 2"), Some("Song 2"), vec!["number", "duration"]), (Some("Track 03"), Some("Song 3"), vec!["title"]), (Some("Hidden"), None, vec![])]);
        // A song of the edition that is not here stands alone
        let c = compare(&conn, "k", &Mine { songs: ours.songs[..1].to_vec(), ..ours }).unwrap();
        assert_eq!(c.rows.iter().filter(|r| r.mine.is_none() && r.differs.is_empty()).count(), 2);
    }

    #[test]
    fn songs_take_their_place_and_credits_from_the_track_list_and_an_old_edition_is_asked_once_more() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let someone = |id: &str, name: &str| json!({ "id": id, "name": name });
        let by = |kind: &str, attributes: &[&str], who: Value| json!({ "type": kind, "target-type": "artist", "attributes": attributes, "artist": who });
        let mut full = release("e1", blue(), 2, 200);
        full["media"][0]["tracks"][0]["recording"]["relations"] = json!([
            by("vocal", &["lead vocals"], someone(JONI, "Joni Mitchell")),
            by("instrument", &["piano"], someone(JONI, "Joni Mitchell")),
            by("instrument", &["additional", "guitar"], someone("ss", "Stephen Stills")),
            by("producer", &[], someone("hl", "Henry Lewy")),
            { "type": "performance", "target-type": "work", "work": { "id": "w1", "relations": [
                by("composer", &[], someone(JONI, "Joni Mitchell")), by("lyricist", &[], someone(JONI, "Joni Mitchell")) ] } },
        ]);
        let encore = json!({ "position": 1, "number": "1", "title": "Encore", "length": 300_000,
                             "artist-credit": [{ "name": "A Guest", "artist": someone("g", "A Guest") }], "recording": { "id": "r3", "title": "Encore" } });
        full["media"] = json!([full["media"][0].clone(), { "position": 2, "format": "CD", "track-count": 1, "tracks": [encore] }]);
        full["relations"] = json!([by("producer", &[], someone(JONI, "Joni Mitchell"))]);
        let fake = Fake::start(vec![("/release/e1", 200, body(full))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        assert_eq!(album(&ctx, "k", &mine("Joni Mitchell", "Blue", 3), &TagIds { release: Some("e1".into()), group: None }, false), Ok(Kept::Whole));
        assert!(fake.asked()[0].contains("recording-level-rels%2Bwork-level-rels"), "{:?}", fake.asked());
        let song = |number: Option<u32>, title: &str, secs: f64| MySong { disc: None, number, title: title.into(), secs };
        let tracks = vec![("t1".to_string(), song(Some(1), "Song 1", 200.0)), ("t2".to_string(), song(None, "song 2", 0.0)), ("t3".to_string(), song(None, "Encore", 299.0))];

        // A song's place: a number where its file has none, a disc since the edition has two; never over the file's
        let found = places(&conn, &[("k".into(), tracks.clone())]);
        let place = |number, disc| Place { number, disc };
        assert_eq!((found["t1"], found["t2"], found["t3"]), (place(None, Some(1)), place(Some(2), Some(1)), place(Some(1), Some(2))));
        assert!(places(&conn, &[("not-matched".into(), tracks.clone())]).is_empty());

        // Its credits: the same person once with all they did; "additional" says how, not what; the edition's
        // producer for a song that names none; a compilation's artist by id
        let of = info(&conn, "k", &Own { tracks: tracks.clone(), ..Default::default() });
        assert_eq!(of.listed.iter().map(|l| l.track.as_str()).collect::<Vec<_>>(), ["t1", "t2", "t3"]);
        let first = &of.listed[0].credits;
        let role = |id: &str, name: &str, what: &[&str]| crate::musicbrainz::Role { id: id.into(), name: name.into(), what: what.iter().map(|w| w.to_string()).collect() };
        assert_eq!(first.written, [role(JONI, "Joni Mitchell", &["composer", "lyricist"])]);
        assert_eq!(first.produced, [role("hl", "Henry Lewy", &[])]);
        assert_eq!(first.performers, [role(JONI, "Joni Mitchell", &["lead vocals", "piano"]), role("ss", "Stephen Stills", &["guitar"])]);
        assert_eq!((of.listed[1].credits.produced.clone(), of.listed[1].credits.written.is_empty()), (vec![role(JONI, "Joni Mitchell", &[])], true));
        assert_eq!(of.listed[2].artists, [Credit { id: "g".into(), name: "A Guest".into() }]);
        assert!(without_credits(&conn).is_empty());

        // An edition kept before songs had credits: asked for once more, alone
        let kept: Release = doc(&conn, "release", "e1").unwrap();
        keep_doc(&conn, "release", "e1", &Release { credits: false, songs: kept.songs.iter().map(|s| crate::musicbrainz::Song { credits: Default::default(), ..s.clone() }).collect(), ..kept.clone() });
        assert_eq!(without_credits(&conn), HashSet::from(["k".to_string()]));
        let before = fake.asked().len();
        assert_eq!(credits_again(&ctx, "k"), Ok(Kept::Whole));
        assert_eq!((fake.asked().len(), without_credits(&conn).is_empty()), (before + 1, true));
        assert_eq!(info(&conn, "k", &Own { tracks: tracks.clone(), ..Default::default() }).listed[0].credits, *first);
        // One MusicBrainz has no more keeps what it had, and is not asked again
        keep_doc(&conn, "release", "e1", &Release { credits: false, ..kept });
        fake.set("/release/e1", 404, b"{}".to_vec());
        assert_eq!(credits_again(&ctx, "k"), Ok(Kept::Nothing));
        assert!(without_credits(&conn).is_empty());
        assert_eq!(info(&conn, "k", &Own { tracks, ..Default::default() }).listed.len(), 3);
    }

    #[test]
    fn a_busy_service_is_waited_for_and_nothing_is_written_down_meanwhile() {
        let blue = || group(BLUE, "Blue", joni(), "1971-06-22", "Album", &[]);
        let fake = Fake::start(vec![("/release-group/", 503, b"{}".to_vec()), ("/release", 200, body(json!({ "releases": [listed("e1", 10, "1971")] }))), ("/release/e1", 200, body(release("e1", blue(), 10, 200)))]);
        let (http, conn) = (Http::new(), db::memory());
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        let me = mine("Joni Mitchell", "Blue", 10);
        // 503 is what MusicBrainz answers when it is asked too fast; 429 says how long to wait
        let busy = album(&ctx, "k", &me, &TagIds::default(), false);
        assert_eq!(busy, Err(Failure::Busy(None)));
        assert_eq!(row(&conn, "k"), None);
        let mut misses = 0;
        assert_eq!(crate::online_work::then(&busy, &mut misses), crate::online_work::Then::Again(std::time::Duration::from_secs(3)));
        fake.set("/release-group/", 429, b"{}".to_vec());
        let slow = album(&ctx, "k", &me, &TagIds::default(), false);
        assert_eq!(crate::online_work::then(&slow, &mut misses), crate::online_work::Then::Again(std::time::Duration::from_secs(7)));
        // A fault half way: the album is asked again as a whole, and what it was matched with before stays
        fake.set("/release-group/", 200, body(json!({ "release-groups": [blue()] })));
        assert_eq!(album(&ctx, "k", &me, &TagIds::default(), false), Ok(Kept::Whole));
        fake.set("/release", 500, b"{}".to_vec());
        conn.execute("UPDATE music_lookups SET tried_at = 0", []).unwrap();
        let fault = album(&ctx, "k", &me, &TagIds::default(), false);
        assert_eq!(fault, Err(Failure::Server(500)));
        assert_eq!(crate::online_work::then(&fault, &mut misses), crate::online_work::Then::Leave(std::time::Duration::from_secs(60)));
        failed(&conn, KIND, "k");
        assert_eq!(state(&conn, "k").0, "matched");
        // One that was never matched is written down as tried, and "Look up now" asks it again
        failed(&conn, KIND, "new");
        assert_eq!(state(&conn, "new").0, "failed");
        ask_unfound_again(&conn).unwrap();
        assert_eq!(row(&conn, "new"), None);
        // What was asked about an album that left the library goes with it
        assert_eq!(prune(&conn, &HashSet::new()), 1);
        assert_eq!(conn.query_row("SELECT count(*) FROM music_docs", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
