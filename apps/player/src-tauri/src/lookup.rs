//! Which title a file is, and what is kept of TMDB's answer (plan D13; the asking itself is `tmdb.rs`).
//!
//! A film is found by an id beside it (`.nfo`, sidecar), or else by its name, year and length (`score.rs`): a sure match
//! is taken, one that is less so is taken and shown to the person (`look`). What is kept: TMDB's whole answer by its
//! number (`tmdb_docs`), and for the pages: a `metadata` row with source `tmdb` (and `omdb` for an IMDb rating), a poster and
//! a backdrop in the image cache. A series is found the same way and kept in `shows`; its episodes get their names,
//! words and pictures from its seasons. A person's own art and `.nfo` always come first; a frame taken from the
//! video gives way to TMDB's picture. `lookups` remembers what was asked, and what a person chose themselves.

use crate::db;
use crate::online::{Failure, Http};
use crate::numbering::{self, File, How, Placed};
use crate::score::{self, Local, Other, Score};
use crate::tmdb::{self, Episode, Kind, Omdb, Title, Tmdb};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

/// Everything one lookup needs.
pub struct Ctx<'a> {
    pub conn: &'a Connection,
    pub cache: &'a Path,
    pub http: &'a Http,
    pub tmdb: &'a Tmdb<'a>,
    /// OMDb, when the person gave a key for it: IMDb ratings.
    pub omdb: Option<&'a Omdb>,
}

/// What a lookup kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// No title was plain enough, or the person said there is none.
    Nothing,
    /// The title is known, but a picture or a rating could not be fetched: asked again another time.
    Partly,
    Whole,
}

/// Keeps a fetched picture in the image cache as it came (a JPEG), marked `tmdb`; its hash.
pub fn keep_picture(conn: &Connection, cache: &Path, bytes: &[u8], kind: &str, remote: &str) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let jpeg = if image::guess_format(bytes).ok() == Some(image::ImageFormat::Jpeg) { bytes.to_vec() } else { crate::art::jpeg(&img, 86)? };
    let mut h = blake3::Hasher::new();
    h.update(kind.as_bytes());
    h.update(&jpeg);
    let hash = h.finalize().to_hex()[..32].to_string();
    let file = cache.join(format!("{hash}.jpg"));
    let size = crate::art::write(cache, &hash, kind, &jpeg, &img, "jpg")?;
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin, remote, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'tmdb', ?8, ?7)
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at, remote = excluded.remote, fetched_at = excluded.fetched_at",
        params![hash, kind, file.to_string_lossy(), img.width(), img.height(), size as i64, db::now(), remote],
    )
    .ok()?;
    Some(hash)
}

/// Fetches what goes with a title, and remembers whether all of it came.
struct Extras<'a, 'b> {
    ctx: &'a Ctx<'b>,
    whole: bool,
    /// There is no connection: the rest is not even tried.
    offline: bool,
}

impl<'a, 'b> Extras<'a, 'b> {
    fn new(ctx: &'a Ctx<'b>) -> Self {
        Extras { ctx, whole: true, offline: false }
    }

    /// Whether the rest was cut short, with the failure noted.
    fn failed(&mut self, why: &Failure) {
        self.whole = false;
        self.offline |= *why == Failure::Offline;
    }

    /// A picture, kept; nothing when the title has none, or when it could not be fetched (`whole` says which).
    fn picture(&mut self, path: Option<&str>, size: &str, kind: &str) -> Option<String> {
        let path = path?;
        if self.offline {
            return None;
        }
        // A refresh finds most pictures here already; one near its six months is fetched again (`REFETCH_DAYS`).
        let remote = format!("{size}{path}");
        let fresh = db::now() - REFETCH_DAYS * DAY;
        let here: Option<String> =
            self.ctx.conn.query_row("SELECT hash FROM images WHERE remote = ?1 AND kind = ?2 AND fetched_at >= ?3", params![remote, kind, fresh], |r| r.get(0)).optional().ok().flatten();
        if let Some(hash) = here.filter(|h| self.ctx.cache.join(format!("{h}.jpg")).is_file()) {
            let _ = self.ctx.conn.execute("UPDATE images SET last_used_at = ?2 WHERE hash = ?1", params![hash, db::now()]);
            return Some(hash);
        }
        // TMDB lists fewer sizes for an episode's picture than it has: the sharper one first, then the one it lists.
        let mut answer = self.ctx.tmdb.picture(path, size);
        if size == tmdb::STILL && matches!(answer, Err(Failure::NotFound | Failure::Unauthorized | Failure::Other(_))) {
            answer = self.ctx.tmdb.picture(path, tmdb::STILL_LISTED);
        }
        match answer {
            Ok(bytes) => {
                let kept = keep_picture(self.ctx.conn, self.ctx.cache, &bytes, kind, &remote);
                self.whole &= kept.is_some();
                kept
            }
            // TMDB names a picture it doesn't have: there is nothing to ask again.
            Err(Failure::NotFound | Failure::Unauthorized) => None,
            Err(why) => {
                self.failed(&why);
                None
            }
        }
    }

    /// The IMDb rating: `None` when it was not answered (what is known stays), `Some(None)` when there is none. One asked
    /// for lately (`known_at`) is not asked again: OMDb answers a thousand a day.
    fn rating(&mut self, imdb_id: Option<&str>, known_at: Option<i64>) -> Option<Option<(String, f64)>> {
        let Some((omdb, id)) = self.ctx.omdb.zip(imdb_id) else { return Some(None) };
        if self.offline || known_at.is_some_and(|at| at > db::now() - 25 * DAY) {
            return None;
        }
        match omdb.rating(self.ctx.http, id) {
            Ok(rating) => Some(rating.map(|r| (format!("imdb:{id}"), r))),
            // A refused key is the person's to mend: nothing to ask again by itself.
            Err(Failure::Unauthorized) => None,
            Err(why) => {
                self.failed(&why);
                None
            }
        }
    }
}

/// Whether a video's picture may be replaced by TMDB's: there is none, or it is a frame or an older fetched one.
/// A person's own art stays.
fn replaceable(conn: &Connection, file_id: i64, column: &str) -> bool {
    let sql = format!("SELECT i.origin FROM videos v LEFT JOIN images i ON i.hash = v.{column} WHERE v.file_id = ?1");
    conn.query_row(&sql, [file_id], |r| r.get::<_, Option<String>>(0)).ok().flatten().is_none_or(|origin| origin != "own")
}

pub const DAY: i64 = 86_400;
/// How long TMDB's words are good for, and at most kept (their terms: six months).
const REFRESH_DAYS: i64 = 30;
const RUNNING_DAYS: i64 = 7;
pub const KEEP_DAYS: i64 = 180;
/// A picture of TMDB's is fetched again on a refresh once it is this old, so it is renewed well before it must go.
pub const REFETCH_DAYS: i64 = 150;

/// What a lookup came to, as it is written down.
#[derive(Default)]
struct Note<'a> {
    state: &'a str,
    external: Option<&'a str>,
    /// When the asking began (what was added since is asked about again), 0 to ask again another time.
    asked_at: i64,
    score: Option<Score>,
    /// More that does not fit, besides the score's reasons.
    also: Option<&'static str>,
    refresh_at: Option<i64>,
}

fn note(conn: &Connection, kind: &str, key: &str, n: Note) {
    let mut reasons = n.score.as_ref().map(|s| s.reasons.clone()).unwrap_or_default();
    reasons.extend(n.also);
    let look = n.also.is_some() || n.score.as_ref().is_some_and(|s| s.points < score::AUTO);
    // A person's own choice is never written over by what was found by itself, and what they found fine stays fine.
    let _ = conn.execute(
        "INSERT INTO lookups(kind, key, state, external_id, tried_at, score, reasons, look, refresh_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(kind, key) DO UPDATE SET state = CASE WHEN lookups.state IN ('chosen', 'removed') THEN lookups.state ELSE excluded.state END,
           external_id = CASE WHEN lookups.state IN ('chosen', 'removed') THEN lookups.external_id ELSE excluded.external_id END, tried_at = excluded.tried_at,
           seen_ok = CASE WHEN lookups.external_id IS excluded.external_id AND lookups.state = excluded.state THEN lookups.seen_ok ELSE 0 END,
           score = excluded.score, reasons = excluded.reasons, look = excluded.look, refresh_at = excluded.refresh_at",
        params![
            kind,
            key,
            n.state,
            n.external,
            n.asked_at,
            n.score.as_ref().map(|s| s.points),
            (!reasons.is_empty()).then(|| serde_json::to_string(&reasons).unwrap_or_default()),
            look,
            n.refresh_at
        ],
    );
}

/// When a title is asked again: spread out, so a library that came in one day is not refreshed in one day.
fn refresh_at(t: &Title, now: i64) -> i64 {
    let days = if matches!(t.status.as_deref(), Some("Returning Series" | "In Production" | "Post Production" | "Planned")) { RUNNING_DAYS } else { REFRESH_DAYS };
    now + days * DAY * (85 + (t.id % 31) as i64) / 100
}

fn doc_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => "movie",
        Kind::Show => "tv",
    }
}

/// Keeps an answer under its TMDB number.
fn keep_doc<T: serde::Serialize>(ctx: &Ctx, kind: Kind, id: u64, sub: &str, what: &T) {
    if let Ok(json) = serde_json::to_string(what) {
        let _ = ctx.conn.execute(
            "INSERT OR REPLACE INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![doc_kind(kind), id as i64, sub, ctx.tmdb.language, json, db::now()],
        );
    }
}

/// What is kept of a title, by its TMDB number.
pub fn doc(conn: &Connection, kind: Kind, id: u64) -> Option<Title> {
    let json: String = conn.query_row("SELECT json FROM tmdb_docs WHERE kind = ?1 AND id = ?2 AND sub = ''", params![doc_kind(kind), id as i64], |r| r.get(0)).ok()?;
    serde_json::from_str(&json).ok()
}

/// TMDB's pictures, and the person's picks of them, that are as old as TMDB's terms allow (or not dated yet).
const STALE_PICTURES: &str = "SELECT hash FROM images WHERE (origin = 'tmdb' OR (origin = 'pick' AND remote LIKE 'tmdb:%'))
       AND (fetched_at IS NULL OR fetched_at < ?1)";

/// Dates TMDB's pictures kept before `images.fetched_at` was: by their file's own time (it was written when the
/// picture came), else as old as can be. Once for each; how many.
pub fn date_pictures(conn: &Connection, cache: &Path) -> usize {
    let undated: Vec<(String, String)> = conn
        .prepare("SELECT hash, path FROM images WHERE fetched_at IS NULL AND (origin = 'tmdb' OR (origin = 'pick' AND remote LIKE 'tmdb:%'))")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    for (hash, path) in &undated {
        let file = [Path::new(path).to_path_buf(), cache.join(format!("{hash}.jpg")), cache.join(format!("{hash}.png"))].into_iter().find(|f| f.is_file());
        let at = file
            .and_then(|f| std::fs::metadata(f).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let _ = conn.execute("UPDATE images SET fetched_at = ?2 WHERE hash = ?1", params![hash, at]);
    }
    undated.len()
}

/// Nothing of TMDB's is kept longer than its terms allow (six months): words that could not be asked again in time
/// go, and so does any picture of theirs fetched that long ago (a title's, a logo, a face, a person's pick of one),
/// file and all. Which title it is (the number) stays, and which picture a pick was, so they come back when TMDB can
/// be asked. How many rows went or changed.
pub fn purge(conn: &Connection, cache: &Path, now: i64) -> usize {
    let before = now - KEEP_DAYS * DAY;
    let mut gone = purge_pictures(conn, cache, before);
    for sql in [
        "DELETE FROM credits WHERE EXISTS (SELECT 1 FROM tmdb_docs d WHERE d.kind = credits.kind AND d.id = credits.title AND d.sub = '' AND d.fetched_at < ?1)",
        "DELETE FROM tmdb_docs WHERE fetched_at < ?1",
        "UPDATE videos SET poster = NULL WHERE poster IN (SELECT hash FROM images WHERE origin = 'tmdb') AND file_id IN (SELECT file_id FROM metadata WHERE source = 'tmdb' AND fetched_at < ?1)",
        "UPDATE videos SET backdrop = NULL WHERE backdrop IN (SELECT hash FROM images WHERE origin = 'tmdb') AND file_id IN (SELECT file_id FROM metadata WHERE source = 'tmdb' AND fetched_at < ?1)",
        "UPDATE videos SET still = NULL WHERE still IN (SELECT hash FROM images WHERE origin = 'tmdb') AND file_id IN (SELECT file_id FROM metadata WHERE source = 'tmdb' AND fetched_at < ?1)",
        // A picture of TMDB's that the person picked goes too; which one it was stays, and it is fetched again (`picks::restore`).
        "UPDATE file_edits SET value = NULL WHERE source LIKE 'tmdb:%' AND field IN ('poster', 'backdrop', 'logo') AND file_id IN (SELECT file_id FROM metadata WHERE source = 'tmdb' AND fetched_at < ?1)",
        "UPDATE series_edits SET value = NULL WHERE source LIKE 'tmdb:%' AND field IN ('poster', 'backdrop', 'logo') AND key IN (SELECT key FROM shows WHERE source = 'tmdb' AND fetched_at < ?1)",
        "UPDATE lookups SET tried_at = 0 WHERE kind = 'movie' AND state IN ('matched', 'chosen') AND key IN (SELECT CAST(file_id AS TEXT) FROM metadata WHERE source = 'tmdb' AND fetched_at < ?1)",
        "UPDATE lookups SET tried_at = 0 WHERE kind = 'show' AND state IN ('matched', 'chosen') AND key IN (SELECT key FROM shows WHERE source = 'tmdb' AND fetched_at < ?1)",
        "DELETE FROM metadata WHERE source IN ('tmdb', 'omdb') AND fetched_at < ?1",
        "DELETE FROM shows WHERE source IN ('tmdb', 'omdb') AND fetched_at < ?1",
    ] {
        gone += conn.execute(sql, [before]).unwrap_or(0);
    }
    let _ = conn.execute("DELETE FROM people WHERE id NOT IN (SELECT person FROM credits)", []);
    gone
}

/// The pictures part of `purge`: whatever shows a stale picture lets go of it, and its title is asked again (TMDB's
/// answer brings it back, fetched anew); a pick keeps its source for `picks::restore`; the art of a page comes back
/// when the page is opened.
fn purge_pictures(conn: &Connection, cache: &Path, before: i64) -> usize {
    let stale: Vec<String> = conn
        .prepare(STALE_PICTURES)
        .and_then(|mut st| st.query_map([before], |r| r.get::<_, String>(0)).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    if stale.is_empty() {
        return 0;
    }
    let ok = conn
        .execute_batch(&format!(
            "CREATE TEMP TABLE IF NOT EXISTS stale_pictures(hash TEXT PRIMARY KEY); DELETE FROM temp.stale_pictures;
             INSERT INTO temp.stale_pictures(hash) {};",
            STALE_PICTURES.replace("?1", &before.to_string())
        ))
        .is_ok();
    if !ok {
        return 0;
    }
    const S: &str = "SELECT hash FROM temp.stale_pictures";
    let _ = conn.execute_batch(&format!(
        "UPDATE lookups SET tried_at = 0 WHERE kind = 'movie' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT CAST(file_id AS TEXT) FROM videos WHERE poster IN ({S}) OR backdrop IN ({S}) OR still IN ({S}));
         UPDATE lookups SET tried_at = 0 WHERE kind = 'show' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT key FROM shows WHERE poster IN ({S}) OR backdrop IN ({S}));
         UPDATE lookups SET tried_at = 0 WHERE kind = 'movie' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT CAST(file_id AS TEXT) FROM file_edits WHERE field IN ('poster', 'backdrop', 'logo', 'still') AND value IN ({S}));
         UPDATE lookups SET tried_at = 0 WHERE kind = 'show' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT key FROM series_edits WHERE field IN ('poster', 'backdrop', 'logo', 'still') AND value IN ({S}));
         UPDATE videos SET poster = NULL WHERE poster IN ({S});
         UPDATE videos SET backdrop = NULL WHERE backdrop IN ({S});
         UPDATE videos SET still = NULL WHERE still IN ({S});
         UPDATE shows SET poster = NULL WHERE poster IN ({S});
         UPDATE shows SET backdrop = NULL WHERE backdrop IN ({S});
         UPDATE file_edits SET value = NULL WHERE field IN ('poster', 'backdrop', 'logo', 'still') AND value IN ({S});
         UPDATE series_edits SET value = NULL WHERE field IN ('poster', 'backdrop', 'logo', 'still') AND value IN ({S});
         DELETE FROM art WHERE hash IN ({S});
         DELETE FROM images WHERE hash IN ({S});
         DELETE FROM temp.stale_pictures;"
    ));
    for hash in &stale {
        crate::art::remove(cache, hash);
    }
    stale.len()
}

/// A matched title is asked again, by the id it was matched with: its pictures were lost, or a language changed.
/// `tried_at` 0 says so (`online_work::pending`), and a version of the app that doesn't know it loses nothing.
pub fn ask_again(conn: &Connection, kind: &str, key: &str) {
    let _ = conn.execute("UPDATE lookups SET tried_at = 0 WHERE kind = ?1 AND key = ?2 AND state IN ('matched', 'chosen') AND external_id IS NOT NULL", params![kind, key]);
}

/// The same for every matched title.
pub fn ask_all_again(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE lookups SET tried_at = 0 WHERE state IN ('matched', 'chosen') AND external_id IS NOT NULL", []).map(|_| ())
}

/// Matched titles with no poster any more are asked again, once ever: until 2026-11-30 Clear cache, and reading a
/// changed file again, lost TMDB's pictures for good.
pub fn ask_lost_again(conn: &Connection) {
    const DONE: &str = "lost_pictures_asked";
    if crate::online::setting(conn, DONE).is_some() {
        return;
    }
    let _ = conn.execute_batch(
        "UPDATE lookups SET tried_at = 0 WHERE kind = 'movie' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT CAST(file_id AS TEXT) FROM videos WHERE poster IS NULL);
         UPDATE lookups SET tried_at = 0 WHERE kind = 'show' AND state IN ('matched', 'chosen') AND external_id IS NOT NULL
           AND key IN (SELECT key FROM shows WHERE source = 'tmdb' AND poster IS NULL);",
    );
    let _ = crate::online::set_setting(conn, DONE, "1");
}

/// What found nothing is asked again, once ever: until 2026-12-06 a name was read one way only, so one with
/// something added to it ("The_Third_Man_12345"), or a film named only by its folder, found nothing. What the person
/// found fine as it is stays so.
pub fn ask_unfound_again(conn: &Connection) {
    const DONE: &str = "unfound_asked_again";
    if crate::online::setting(conn, DONE).is_some() {
        return;
    }
    let _ = conn.execute("DELETE FROM lookups WHERE state = 'none' AND seen_ok = 0", []);
    let _ = crate::online::set_setting(conn, DONE, "1");
}

/// The person's own answer, when they gave one: its state and id.
fn chosen(conn: &Connection, kind: &str, key: &str) -> Option<(String, Option<String>)> {
    conn.query_row("SELECT state, external_id FROM lookups WHERE kind = ?1 AND key = ?2 AND state IN ('chosen', 'removed')", params![kind, key], |r| Ok((r.get(0)?, r.get(1)?))).ok()
}

/// The id a title was matched with before.
fn matched_before(conn: &Connection, kind: &str, key: &str) -> Option<String> {
    conn.query_row("SELECT external_id FROM lookups WHERE kind = ?1 AND key = ?2 AND state = 'matched'", params![kind, key], |r| r.get(0)).ok().flatten()
}

/// The TMDB number of an id ("tmdb:603", "imdb:tt0133093").
fn tmdb_number(ctx: &Ctx, kind: Kind, id: &str) -> Result<Option<u64>, Failure> {
    if let Some(n) = id.strip_prefix("tmdb:") {
        return Ok(n.parse().ok());
    }
    let Some(imdb) = id.strip_prefix("imdb:") else { return Ok(None) };
    match ctx.tmdb.find_imdb(imdb, kind) {
        Err(Failure::NotFound) => Ok(None),
        found => Ok(found?.map(|c| c.id)),
    }
}

/// Where a title's id comes from.
#[derive(Clone, Copy, PartialEq)]
enum From {
    /// The person picked it.
    Chosen,
    /// It stands beside the file.
    Beside,
    /// It was matched with it before.
    Before,
}

/// How a title is asked for: the ids it is known by, best first, and whether its name may be searched. `None` when
/// the person said it has no match. Their own pick is used alone: it is never replaced by a search.
fn known(ctx: &Ctx, kind: &str, key: &str, beside: Option<String>) -> Option<(Vec<(String, From)>, bool)> {
    match chosen(ctx.conn, kind, key) {
        Some((state, _)) if state == "removed" => None,
        Some((_, id)) => Some((id.map(|id| (id, From::Chosen)).into_iter().collect(), false)),
        None => Some((beside.map(|id| (id, From::Beside)).into_iter().chain(matched_before(ctx.conn, kind, key).map(|id| (id, From::Before))).collect(), true)),
    }
}

/// The title a file or series is, and how sure that is (nothing for the person's own pick): by the first id TMDB still
/// has, else by what the files say (`local`).
fn resolve(ctx: &Ctx, kind: Kind, ids: &[(String, From)], local: &Local, search: bool) -> Result<Option<(Title, Option<Score>)>, Failure> {
    let title = |n: u64| match ctx.tmdb.title(kind, n) {
        // TMDB took it away
        Err(Failure::NotFound) => Ok(None),
        other => other.map(Some),
    };
    for (id, from) in ids {
        if let Some(n) = tmdb_number(ctx, kind, id)? {
            if let Some(t) = title(n)? {
                let score = match from {
                    From::Chosen => None,
                    From::Beside => Some(Score { points: 100, reasons: vec![] }),
                    From::Before => Some(score::again(kind, local, &t)),
                };
                return Ok(Some((t, score)));
            }
        }
    }
    if !search {
        return Ok(None);
    }
    // By the name as it reads. When that finds no sure title, the name is read another way (`score::Other`), each in
    // turn: a guess only when nothing was found at all.
    let mut best = by_name(ctx, kind, local, &title)?;
    for other in &local.others {
        if best.as_ref().is_some_and(|(_, s)| s.points >= score::AUTO || !other.sure) {
            continue;
        }
        if let Some((t, found)) = by_name(ctx, kind, &local.read_as(other), &title)? {
            // A guess is shown to the person, unless the title is close to the whole name anyway.
            let found = if other.sure {
                found
            } else {
                let (whole, guess) = (score::full(kind, local, &t), score::guessed(found));
                if whole.points > guess.points {
                    whole
                } else {
                    guess
                }
            };
            if best.as_ref().is_none_or(|(_, b)| found.points > b.points) {
                best = Some((t, found));
            }
        }
    }
    Ok(best.map(|(t, s)| (t, Some(s))))
}

/// The title a name finds, and how sure that is; nothing when no title is close enough.
fn by_name(ctx: &Ctx, kind: Kind, local: &Local, title: &dyn Fn(u64) -> Result<Option<Title>, Failure>) -> Result<Option<(Title, Score)>, Failure> {
    if local.name.trim().is_empty() {
        return Ok(None);
    }
    let mut found: Vec<tmdb::Candidate> = vec![];
    let best = |found: &[tmdb::Candidate]| found.iter().map(|c| score::first(kind, local, c)).max().unwrap_or(0);
    let add = |more: Vec<tmdb::Candidate>, found: &mut Vec<tmdb::Candidate>| {
        for c in more {
            if !found.iter().any(|f| f.id == c.id) {
                found.push(c);
            }
        }
    };
    // With its year first; a file's year is often one off TMDB's, which a search by year never shows. Then its parts.
    if local.year.is_some() {
        add(ctx.tmdb.search(kind, &local.name, local.year)?, &mut found);
    }
    if best(&found) < score::AUTO {
        add(ctx.tmdb.search(kind, &local.name, None)?, &mut found);
    }
    for part in &local.parts {
        if best(&found) < score::LEAST {
            add(ctx.tmdb.search(kind, part, local.year)?, &mut found);
        }
    }
    let mut ranked: Vec<(i32, &tmdb::Candidate)> = found.iter().map(|c| (score::first(kind, local, c), c)).filter(|(points, _)| *points > 0).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.popularity.total_cmp(&a.1.popularity)));
    let Some(top) = ranked.first().map(|r| r.0) else { return Ok(None) };
    // Details decide between those that are nearly as good (a film's length, a series' seasons).
    let mut titles = vec![];
    for (_, c) in ranked.into_iter().take_while(|(points, _)| points + 10 >= top).take(3) {
        titles.extend(title(c.id)?);
    }
    Ok(score::best(kind, local, titles))
}

/// Where a file is: its path, and inside its library folder (as `parse` reads it), with that folder's own name.
fn where_is(conn: &Connection, file_id: i64) -> Option<(String, String, Option<String>)> {
    let (path, place): (String, Option<String>) = conn.query_row("SELECT f.path, p.path FROM files f LEFT JOIN places p ON p.id = f.place_id WHERE f.id = ?1", [file_id], |r| Ok((r.get(0)?, r.get(1)?))).ok()?;
    let rel = crate::import::rel_of(place.as_deref().map(Path::new), Path::new(&path));
    let library = place.as_deref().and_then(|p| Path::new(p).file_name()).map(|n| n.to_string_lossy().to_string());
    Some((path, rel, library))
}

/// The folder a film's file is in, read as a title, when it says something the file's name doesn't and the folder is
/// the film's own: every other video in it is this film again (a part, another copy) or an extra. A folder of many
/// films ("Thrillers") names none of them.
fn own_folder(conn: &Connection, file_id: i64, name: &str) -> Option<(String, Option<u16>)> {
    let (path, rel, _) = where_is(conn, file_id)?;
    let (folder, year) = crate::parse::film_folder(&rel)?;
    let key = crate::parse::name_key(name);
    if crate::parse::name_key(&folder) == key {
        return None;
    }
    let prefix = format!("{}{}", Path::new(&path).parent()?.to_string_lossy(), std::path::MAIN_SEPARATOR);
    let mut beside = conn.prepare("SELECT f.path FROM files f JOIN videos v ON v.file_id = f.id WHERE f.id != ?1 AND substr(f.path, 1, ?2) = ?3").ok()?;
    let beside: Vec<String> = beside.query_map(params![file_id, prefix.chars().count() as i64, prefix], |r| r.get(0)).ok()?.flatten().collect();
    let own = beside.iter().filter_map(|p| p.get(prefix.len()..)).filter(|file| !file.contains(['\\', '/'])).all(|file| {
        let read = crate::parse::parse(file).title;
        crate::filters::is_extra(file) || crate::parse::is_generic(&read) || crate::parse::name_key(&read) == key
    });
    own.then_some((folder, year))
}

/// The other ways to read a film's name, best first: without the ids added to it, as its own folder is named (as good
/// as the file's name when the folder has a year, "The Third Man (1949)"; a guess without one), then without its
/// last words.
fn film_readings(conn: &Connection, file_id: i64, name: &str) -> Vec<Other> {
    let mut out = score::cuts(name);
    if let Some((folder, year)) = own_folder(conn, file_id, name) {
        let sure = year.is_some();
        let without_ids = score::cuts(&folder).into_iter().filter(|o| o.sure).map(|o| Other { year, sure, ..o });
        let of_folder: Vec<Other> = std::iter::once(Other { name: folder.clone(), year, sure }).chain(without_ids).collect();
        let at = out.iter().position(|o| !o.sure).unwrap_or(out.len());
        out.splice(at..at, of_folder);
    }
    out.truncate(5);
    out
}

/// The same for a series: without the ids added to its name, as the folder above its seasons is named, then without
/// its last words.
fn show_readings(conn: &Connection, name: &str, episodes: &[File]) -> Vec<Other> {
    let mut out = score::cuts(name);
    let folder = episodes.first().and_then(|e| where_is(conn, e.id)).and_then(|(_, rel, library)| crate::parse::show_folder_in(&rel, library.as_deref()));
    if let Some(folder) = folder.filter(|f| crate::parse::series_key(f) != crate::parse::series_key(name)) {
        let at = out.iter().position(|o| !o.sure).unwrap_or(out.len());
        out.insert(at, Other { name: folder, year: None, sure: true });
    }
    out.truncate(5);
    out
}

/// What a film's file says of itself: the name and year the person gave it, its `.nfo`'s, or its file's, never TMDB's.
fn own_name(conn: &Connection, file_id: i64) -> Option<(String, Option<u16>)> {
    type Row = (String, Option<String>, Option<String>, Option<u16>, Option<String>, Option<u16>);
    let (path, place, own, own_year, beside, beside_year): Row = conn
        .query_row(
            "SELECT f.path, p.path, o.title, o.year, m.title, m.year FROM files f LEFT JOIN places p ON p.id = f.place_id LEFT JOIN overrides o ON o.file_id = f.id
             LEFT JOIN metadata m ON m.file_id = f.id AND m.source IN ('nfo', 'sidecar') WHERE f.id = ?1",
            [file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .ok()?;
    let parsed = crate::parse::parse(&crate::import::rel_of(place.as_deref().map(Path::new), Path::new(&path)));
    Some((own.or(beside).unwrap_or(parsed.title), own_year.or(beside_year).or(parsed.year)))
}

/// Looks one film up and keeps what was found.
pub fn movie(ctx: &Ctx, file_id: i64, name: &str, year: Option<u16>) -> Result<Kept, Failure> {
    let asked_at = db::now();
    let key = file_id.to_string();
    let beside: Option<String> = ctx
        .conn
        .query_row("SELECT external_id FROM metadata WHERE file_id = ?1 AND source IN ('nfo', 'sidecar') AND external_id IS NOT NULL LIMIT 1", [file_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    let Some((ids, search)) = known(ctx, "movie", &key, beside) else { return Ok(Kept::Nothing) };
    // A film that has a match is called by TMDB's name in the library: what its own file says is compared.
    let (name, year) = if ids.iter().any(|(_, from)| *from == From::Before) { own_name(ctx.conn, file_id).unwrap_or((name.to_string(), year)) } else { (name.to_string(), year) };
    let minutes: Option<f64> = ctx.conn.query_row("SELECT duration_ms FROM videos WHERE file_id = ?1", [file_id], |r| r.get::<_, Option<f64>>(0)).ok().flatten().map(|ms| ms / 60_000.0);
    let others = if search { film_readings(ctx.conn, file_id, &name) } else { vec![] };
    let local = Local { parts: score::parts(&name), name, year, minutes, seasons: vec![], others };
    match resolve(ctx, Kind::Movie, &ids, &local, search)? {
        Some((t, score)) => keep_movie(ctx, file_id, &t, score, asked_at),
        None => {
            note(ctx.conn, "movie", &key, Note { state: "none", asked_at, ..Default::default() });
            Ok(Kept::Nothing)
        }
    }
}

fn stored(e: rusqlite::Error) -> Failure {
    Failure::Other(e.to_string())
}

/// Ends a lookup: matched, and whether all of it came.
fn matched(ctx: &Ctx, kind: &str, key: &str, t: &Title, score: Option<Score>, also: Option<&'static str>, asked_at: i64, whole: bool) -> Kept {
    let external = format!("tmdb:{}", t.id);
    let refresh_at = Some(refresh_at(t, db::now()));
    note(ctx.conn, kind, key, Note { state: "matched", external: Some(&external), asked_at: if whole { asked_at } else { 0 }, score, also, refresh_at });
    if whole {
        Kept::Whole
    } else {
        Kept::Partly
    }
}

fn keep_movie(ctx: &Ctx, file_id: i64, t: &Title, score: Option<Score>, asked_at: i64) -> Result<Kept, Failure> {
    let external = format!("tmdb:{}", t.id);
    let genres = (!t.genres.is_empty()).then(|| t.genres.join(", "));
    keep_doc(ctx, Kind::Movie, t.id, "", t);
    let _ = crate::people::keep(ctx.conn, "movie", t);
    ctx.conn
        .execute(
            "INSERT OR REPLACE INTO metadata(file_id, source, external_id, title, original_title, year, overview, runtime_min, genres, rating, language, fetched_at)
             VALUES (?1, 'tmdb', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![file_id, external, t.title, t.original_title, t.year, t.overview, t.runtime_min, genres, t.rating, ctx.tmdb.language, db::now()],
        )
        .map_err(stored)?;
    let mut extras = Extras::new(ctx);
    for (column, path, size) in [("poster", &t.poster_path, tmdb::POSTER), ("backdrop", &t.backdrop_path, tmdb::BACKDROP)] {
        if replaceable(ctx.conn, file_id, column) {
            if let Some(hash) = extras.picture(path.as_deref(), size, column) {
                let _ = ctx.conn.execute(&format!("UPDATE videos SET {column} = ?2 WHERE file_id = ?1"), params![file_id, hash]);
            }
        }
    }
    let known_at = ctx.conn.query_row("SELECT fetched_at FROM metadata WHERE file_id = ?1 AND source = 'omdb' AND external_id = ?2", params![file_id, t.imdb_id.as_ref().map(|i| format!("imdb:{i}"))], |r| r.get(0)).ok();
    if let Some(rating) = extras.rating(t.imdb_id.as_deref(), known_at) {
        let _ = ctx.conn.execute("DELETE FROM metadata WHERE file_id = ?1 AND source = 'omdb'", [file_id]);
        if let Some((imdb, rating)) = rating {
            let _ = ctx.conn.execute("INSERT INTO metadata(file_id, source, external_id, rating, fetched_at) VALUES (?1, 'omdb', ?2, ?3, ?4)", params![file_id, imdb, rating, db::now()]);
        }
    }
    // TMDB answers: a picture of its own that the person picked and that had to go meanwhile comes back.
    crate::picks::restore(ctx.conn, ctx.cache, ctx.tmdb, Some(file_id), None);
    Ok(matched(ctx, "movie", &file_id.to_string(), t, score, None, asked_at, extras.whole))
}

/// A show's seasons, each asked for once.
struct Seasons<'a, 'b> {
    ctx: &'a Ctx<'b>,
    show: u64,
    asked: HashMap<u32, Vec<Episode>>,
}

impl numbering::Source for Seasons<'_, '_> {
    fn season(&mut self, number: u32) -> Result<Vec<Episode>, Failure> {
        if let Some(known) = self.asked.get(&number) {
            return Ok(known.clone());
        }
        let episodes = self.ctx.tmdb.season(self.show, number)?;
        self.asked.insert(number, episodes.clone());
        Ok(episodes)
    }

    fn absolute(&mut self) -> Result<Vec<Episode>, Failure> {
        self.ctx.tmdb.absolute_order(self.show)
    }
}

/// Where each file belongs in a show, and the seasons they are in: all that has to be asked before anything is kept.
struct Places {
    placed: Vec<Placed>,
    unplaced: Vec<i64>,
    seasons: HashMap<u32, Vec<Episode>>,
}

fn places(ctx: &Ctx, t: &Title, episodes: &[File]) -> Result<Places, Failure> {
    let mut source = Seasons { ctx, show: t.id, asked: HashMap::new() };
    let (placed, unplaced) = numbering::place(episodes, t, &mut source)?;
    let mut wanted: Vec<u32> = placed.iter().map(|p| p.season).collect();
    wanted.sort_unstable();
    wanted.dedup();
    for season in wanted {
        numbering::Source::season(&mut source, season)?;
    }
    Ok(Places { placed, unplaced, seasons: source.asked })
}

/// What a series' files say of it: its seasons here, each with its last episode.
fn local_seasons(episodes: &[File]) -> Vec<(Option<u32>, u32)> {
    let mut out: Vec<(Option<u32>, u32)> = vec![];
    for e in episodes {
        match out.iter_mut().find(|s| s.0 == e.season) {
            Some(s) => s.1 = s.1.max(e.last.unwrap_or(e.number)),
            None => out.push((e.season, e.last.unwrap_or(e.number))),
        }
    }
    out
}

/// Looks one series up and keeps what was found, for the series and for each of its episodes.
pub fn show(ctx: &Ctx, key: &str, name: &str, year: Option<u16>, episodes: &[File]) -> Result<Kept, Failure> {
    let asked_at = db::now();
    let beside: Option<String> = ctx.conn.query_row("SELECT external_id FROM shows WHERE key = ?1 AND source = 'nfo' AND external_id IS NOT NULL", [key], |r| r.get(0)).optional().ok().flatten();
    let Some((ids, search)) = known(ctx, "show", key, beside) else { return Ok(Kept::Nothing) };
    // A series that has a match is called by TMDB's name in the library: its key is what its files say.
    let before = ids.iter().any(|(_, from)| *from == From::Before);
    let (name, year) = if before { (key.to_string(), None) } else { (name.to_string(), year) };
    let others = if search { show_readings(ctx.conn, &name, episodes) } else { vec![] };
    let local = Local { parts: score::parts(&name), name, year, minutes: None, seasons: local_seasons(episodes), others };
    match resolve(ctx, Kind::Show, &ids, &local, search)? {
        Some((t, score)) => {
            let places = places(ctx, &t, episodes)?;
            keep_show(ctx, key, &t, &places, episodes, score, asked_at)
        }
        None => {
            note(ctx.conn, "show", key, Note { state: "none", asked_at, ..Default::default() });
            Ok(Kept::Nothing)
        }
    }
}

fn keep_show(ctx: &Ctx, key: &str, t: &Title, places: &Places, episodes: &[File], score: Option<Score>, asked_at: i64) -> Result<Kept, Failure> {
    let external = format!("tmdb:{}", t.id);
    let mut extras = Extras::new(ctx);
    keep_doc(ctx, Kind::Show, t.id, "", t);
    let _ = crate::people::keep(ctx.conn, "tv", t);
    for (season, listed) in &places.seasons {
        keep_doc(ctx, Kind::Show, t.id, &format!("s{season}"), listed);
    }
    // The pictures it has stay when the same title's can't be fetched now.
    let (poster_before, backdrop_before): (Option<String>, Option<String>) = ctx
        .conn
        .query_row("SELECT poster, backdrop FROM shows WHERE key = ?1 AND source = 'tmdb' AND external_id = ?2", params![key, external], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap_or_default();
    let poster = extras.picture(t.poster_path.as_deref(), tmdb::POSTER, "poster").or(poster_before);
    let backdrop = extras.picture(t.backdrop_path.as_deref(), tmdb::BACKDROP, "backdrop").or(backdrop_before);
    ctx.conn
        .execute(
            "INSERT OR REPLACE INTO shows(key, source, external_id, title, year, overview, genres, rating, poster, backdrop, language, fetched_at)
             VALUES (?1, 'tmdb', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![key, external, t.title, t.year, t.overview, (!t.genres.is_empty()).then(|| t.genres.join(", ")), t.rating, poster, backdrop, ctx.tmdb.language, db::now()],
        )
        .map_err(stored)?;
    let known_at = ctx.conn.query_row("SELECT fetched_at FROM shows WHERE key = ?1 AND source = 'omdb' AND external_id = ?2", params![key, t.imdb_id.as_ref().map(|i| format!("imdb:{i}"))], |r| r.get(0)).ok();
    if let Some(rating) = extras.rating(t.imdb_id.as_deref(), known_at) {
        let _ = ctx.conn.execute("DELETE FROM shows WHERE key = ?1 AND source = 'omdb'", [key]);
        if let Some((imdb, rating)) = rating {
            let _ = ctx.conn.execute("INSERT INTO shows(key, source, external_id, rating, fetched_at) VALUES (?1, 'omdb', ?2, ?3, ?4)", params![key, imdb, rating, db::now()]);
        }
    }
    for p in &places.placed {
        let _ = match p.how {
            How::Same => ctx.conn.execute("DELETE FROM episode_map WHERE file_id = ?1", [p.file]),
            how => ctx.conn.execute("INSERT OR REPLACE INTO episode_map(file_id, season, number, how) VALUES (?1, ?2, ?3, ?4)", params![p.file, p.season, p.number, how.word()]),
        };
        let Some(listed) = places.seasons.get(&p.season) else { continue };
        let Some(e) = listed.iter().find(|l| l.number == p.number) else { continue };
        // A file of several episodes has all their names, and the first one's words and picture.
        let more = episodes.iter().find(|f| f.id == p.file).and_then(|f| f.last.map(|last| last.saturating_sub(f.number))).unwrap_or(0);
        let names: Vec<String> = (0..=more).filter_map(|n| listed.iter().find(|l| l.number == p.number + n)?.name.clone()).collect();
        let name = (!names.is_empty()).then(|| names.join(" / "));
        let _ = ctx.conn.execute(
            "INSERT OR REPLACE INTO metadata(file_id, source, external_id, title, overview, runtime_min, rating, language, fetched_at) VALUES (?1, 'tmdb', ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![p.file, external, name, e.overview, e.runtime_min, e.rating, ctx.tmdb.language, db::now()],
        );
        if replaceable(ctx.conn, p.file, "still") {
            if let Some(hash) = extras.picture(e.still_path.as_deref(), tmdb::STILL, "still") {
                let _ = ctx.conn.execute("UPDATE videos SET still = ?2 WHERE file_id = ?1", params![p.file, hash]);
            }
        }
    }
    let also = (!places.unplaced.is_empty()).then_some("episodes-off");
    let score = score.map(|mut s| {
        s.reasons.retain(|r| Some(*r) != also);
        s
    });
    crate::picks::restore(ctx.conn, ctx.cache, ctx.tmdb, None, Some(key));
    Ok(matched(ctx, "show", key, t, score, also, asked_at, extras.whole))
}

/// A file that was looked up as a film and is an episode: what was found for the film goes, and its series is asked
/// about again, for its name and picture.
pub fn now_an_episode(conn: &Connection, file_id: i64, series: &str) {
    unmatch_movie(conn, file_id);
    let _ = conn.execute("DELETE FROM lookups WHERE kind = 'movie' AND key = ?1", [file_id.to_string()]);
    ask_again(conn, "show", series);
}

/// A file that is a film or a clip after all: an episode's name and picture go, and it may be looked up by its name.
/// A film that was matched before keeps its match.
pub fn now_a_film(conn: &Connection, file_id: i64) {
    let key = file_id.to_string();
    let matched: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM lookups WHERE kind = 'movie' AND key = ?1 AND state IN ('matched', 'chosen'))", [&key], |r| r.get(0)).unwrap_or(false);
    if !matched {
        let _ = conn.execute("DELETE FROM metadata WHERE file_id = ?1 AND source IN ('tmdb', 'omdb')", [file_id]);
        let _ = conn.execute("UPDATE videos SET still = NULL, frames_tried = 0 WHERE file_id = ?1 AND still IN (SELECT hash FROM images WHERE origin = 'tmdb')", [file_id]);
        let _ = conn.execute("DELETE FROM lookups WHERE kind = 'movie' AND key = ?1 AND state IN ('none', 'failed')", [&key]);
    }
}

/// A file that is not the title it was taken for: TMDB's words and pictures go from it. It is asked again by its name,
/// or never again.
pub fn let_go(conn: &Connection, file_id: i64, ask: bool) {
    unmatch_movie(conn, file_id);
    if ask {
        let _ = conn.execute("DELETE FROM lookups WHERE kind = 'movie' AND key = ?1", [file_id.to_string()]);
    } else {
        let _ = choose(conn, "movie", &file_id.to_string(), None);
    }
}

/// A file that is the title with this number (`tmdb:7`): it is asked for by it.
pub fn same_as(conn: &Connection, file_id: i64, external: &str) -> rusqlite::Result<()> {
    choose(conn, "movie", &file_id.to_string(), Some(external))?;
    conn.execute("UPDATE lookups SET tried_at = 0 WHERE kind = 'movie' AND key = ?1", [file_id.to_string()]).map(|_| ())
}

/// What a person picked a title for: a film's file, or a series with its episodes.
pub enum Target<'a> {
    Movie(i64),
    Show(&'a str, &'a [File]),
}

impl Target<'_> {
    fn kind(&self) -> Kind {
        match self {
            Target::Movie(_) => Kind::Movie,
            Target::Show(..) => Kind::Show,
        }
    }

    fn unmatch(&self, conn: &Connection) {
        match self {
            Target::Movie(id) => unmatch_movie(conn, *id),
            Target::Show(key, episodes) => unmatch_show(conn, key, &episodes.iter().map(|e| e.id).collect::<Vec<_>>()),
        }
    }

    fn choose(&self, conn: &Connection, external: Option<&str>) -> Result<(), Failure> {
        match self {
            Target::Movie(id) => choose(conn, "movie", &id.to_string(), external),
            Target::Show(key, _) => choose(conn, "show", key, external),
        }
        .map_err(stored)
    }
}

/// The person picked this title (a TMDB number). It is fetched first: while it can't be, what is kept stays as it is.
pub fn rematch(ctx: &Ctx, target: &Target, id: u64) -> Result<Kept, Failure> {
    let asked_at = db::now();
    let t = ctx.tmdb.title(target.kind(), id)?;
    let found = match target {
        Target::Show(_, episodes) => Some(places(ctx, &t, episodes)?),
        Target::Movie(_) => None,
    };
    target.unmatch(ctx.conn);
    target.choose(ctx.conn, Some(&format!("tmdb:{id}")))?;
    match (target, &found) {
        (Target::Show(key, episodes), Some(places)) => keep_show(ctx, key, &t, places, episodes, None, asked_at),
        (Target::Movie(file_id), _) => keep_movie(ctx, *file_id, &t, None, asked_at),
        (Target::Show(..), None) => Ok(Kept::Nothing),
    }
}

/// The person said it has no match: TMDB's words and pictures go, and it is never asked again.
pub fn remove_match(conn: &Connection, target: &Target) -> Result<(), Failure> {
    target.unmatch(conn);
    target.choose(conn, None)
}

/// Takes TMDB's words and pictures away from a film again (the person said it is not that title, or no title).
fn unmatch_movie(conn: &Connection, file_id: i64) {
    let _ = conn.execute("DELETE FROM metadata WHERE file_id = ?1 AND source IN ('tmdb', 'omdb')", [file_id]);
    for column in ["poster", "backdrop"] {
        let _ = conn.execute(
            &format!("UPDATE videos SET {column} = NULL WHERE file_id = ?1 AND {column} IN (SELECT hash FROM images WHERE origin = 'tmdb')"),
            [file_id],
        );
    }
    let _ = conn.execute("UPDATE videos SET frames_tried = 0 WHERE file_id = ?1", [file_id]);
}

/// The same for a series and its episodes.
fn unmatch_show(conn: &Connection, key: &str, episodes: &[i64]) {
    let _ = conn.execute("DELETE FROM shows WHERE key = ?1 AND source IN ('tmdb', 'omdb')", [key]);
    for id in episodes {
        let _ = conn.execute("DELETE FROM metadata WHERE file_id = ?1 AND source = 'tmdb'", [id]);
        let _ = conn.execute("DELETE FROM episode_map WHERE file_id = ?1", [id]);
        let _ = conn.execute("UPDATE videos SET still = NULL, frames_tried = 0 WHERE file_id = ?1 AND still IN (SELECT hash FROM images WHERE origin = 'tmdb')", [id]);
    }
}

/// The person's own answer to "which title is this?": a TMDB id, or none at all (`external` = None).
fn choose(conn: &Connection, kind: &str, key: &str, external: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO lookups(kind, key, state, external_id, tried_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, key, if external.is_some() { "chosen" } else { "removed" }, external, db::now()],
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;

    /// A small real JPEG.
    fn jpeg(shade: u8) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(8, 12, image::Rgb([shade, 40, 90]));
        let mut out = vec![];
        image::DynamicImage::ImageRgb8(img).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)).unwrap();
        out
    }

    fn library(name: &str) -> (Connection, std::path::PathBuf) {
        let mut conn = Connection::open_in_memory().unwrap();
        db::migrate(&mut conn).unwrap();
        let cache = std::env::temp_dir().join(format!("pmp-lookup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 'D:\\F\\The.Matrix.1999.mkv', 1, 1, 'video', 1, 1), (2, 'D:\\F\\Home video.mkv', 1, 1, 'video', 1, 1),
               (3, 'D:\\S\\Dark\\S01E01.mkv', 1, 1, 'video', 1, 1), (4, 'D:\\S\\Dark\\S01E02.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title) VALUES (1, 'movie', 'The Matrix'), (2, 'movie', 'Home video'), (3, 'episode', 'Dark'), (4, 'episode', 'Dark');",
        )
        .unwrap();
        (conn, cache)
    }

    fn services() -> Fake {
        Fake::start(vec![
            ("/search/movie", 200, br#"{"results":[{"id":603,"title":"The Matrix","original_title":"The Matrix","release_date":"1999-03-31","popularity":90}]}"#.to_vec()),
            ("/movie/603", 200, br#"{"id":603,"title":"The Matrix","original_title":"The Matrix","release_date":"1999-03-31","overview":"A hacker.","runtime":136,
                "genres":[{"name":"Action"}],"vote_average":8.2,"vote_count":9,"imdb_id":"tt0133093","poster_path":"/m.jpg","backdrop_path":"/b.jpg"}"#.to_vec()),
            ("/search/tv", 200, br#"{"results":[{"id":70523,"name":"Dark","original_name":"Dark","first_air_date":"2017-12-01","popularity":50}]}"#.to_vec()),
            ("/tv/70523", 200, br#"{"id":70523,"name":"Dark","original_name":"Dark","first_air_date":"2017-12-01","overview":"A town.","episode_run_time":[60],
                "genres":[{"name":"Crime"},{"name":"Drama"}],"vote_average":8.4,"vote_count":5,"external_ids":{"imdb_id":"tt5753856"},"poster_path":"/d.jpg","backdrop_path":"/db.jpg"}"#.to_vec()),
            ("/tv/70523/season/1", 200, br#"{"episodes":[{"episode_number":1,"name":"Secrets","overview":"A boy.","still_path":"/s1.jpg","runtime":51},{"episode_number":2,"name":"Lies","overview":"","still_path":null}]}"#.to_vec()),
            ("/img/w780/m.jpg", 200, jpeg(10)),
            ("/img/w1280/b.jpg", 200, jpeg(20)),
            ("/img/w780/d.jpg", 200, jpeg(30)),
            ("/img/w1280/db.jpg", 200, jpeg(40)),
            ("/img/w780/s1.jpg", 200, jpeg(50)),
            ("/omdb/?i=tt0133093&apikey=o", 200, br#"{"imdbRating":"8.7","Response":"True"}"#.to_vec()),
            ("/omdb/?i=tt5753856&apikey=o", 200, br#"{"Response":"False","Error":"Incorrect IMDb ID."}"#.to_vec()),
        ])
    }

    fn origin(conn: &Connection, hash: &str) -> String {
        conn.query_row("SELECT origin FROM images WHERE hash = ?1", [hash], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_film_and_a_series_are_matched_and_kept() {
        let (conn, cache) = library("match");
        let fake = services();
        let omdb = Omdb::at(format!("{}/omdb", fake.url), "o".into());
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: Some(&omdb) };

        // The film has art of its own for a poster and a frame for a backdrop: only the frame gives way.
        conn.execute_batch(
            "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin) VALUES ('mine', 'poster', '', 1, 1, 1, 1, 'own'), ('frame', 'backdrop', '', 1, 1, 1, 1, 'frame');
             UPDATE videos SET poster = 'mine', backdrop = 'frame' WHERE file_id = 1;",
        )
        .unwrap();
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        let (title, overview, genres, rating): (String, String, String, f64) =
            conn.query_row("SELECT title, overview, genres, rating FROM metadata WHERE file_id = 1 AND source = 'tmdb'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!((title.as_str(), overview.as_str(), genres.as_str(), rating), ("The Matrix", "A hacker.", "Action", 8.2));
        let imdb: f64 = conn.query_row("SELECT rating FROM metadata WHERE file_id = 1 AND source = 'omdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(imdb, 8.7);
        let (poster, backdrop): (String, String) = conn.query_row("SELECT poster, backdrop FROM videos WHERE file_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(poster, "mine", "a person's own poster stays");
        assert_eq!(origin(&conn, &backdrop), "tmdb", "a frame gives way to TMDB's backdrop");
        assert!(cache.join(format!("{backdrop}.jpg")).is_file());

        // A name TMDB has nothing plain for is left as it is, and remembered as asked.
        assert_eq!(movie(&ctx, 2, "Home video", None), Ok(Kept::Nothing));
        let state: String = conn.query_row("SELECT state FROM lookups WHERE kind = 'movie' AND key = '2'", [], |r| r.get(0)).unwrap();
        assert_eq!(state, "none");

        // The series, and each episode from its season
        assert_eq!(show(&ctx, "dark", "Dark", None, &[File::new(3, 1, 1), File::new(4, 1, 2)]), Ok(Kept::Whole));
        let (year, genres, poster): (u16, String, String) = conn.query_row("SELECT year, genres, poster FROM shows WHERE key = 'dark' AND source = 'tmdb'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((year, genres.as_str(), origin(&conn, &poster).as_str()), (2017, "Crime, Drama", "tmdb"));
        let none: i64 = conn.query_row("SELECT count(*) FROM shows WHERE key = 'dark' AND source = 'omdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(none, 0, "OMDb has no rating for it");
        let names: Vec<String> = conn.prepare("SELECT title FROM metadata WHERE source = 'tmdb' AND file_id IN (3, 4) ORDER BY file_id").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
        assert_eq!(names, ["Secrets", "Lies"]);
        let stills: (Option<String>, Option<String>) = (
            conn.query_row("SELECT still FROM videos WHERE file_id = 3", [], |r| r.get(0)).unwrap(),
            conn.query_row("SELECT still FROM videos WHERE file_id = 4", [], |r| r.get(0)).unwrap(),
        );
        assert!(stills.0.is_some() && stills.1.is_none());

        // Not that title after all: TMDB's words and pictures go, the person's own stay, and it is never asked again.
        remove_match(&conn, &Target::Movie(1)).unwrap();
        let (poster, backdrop): (Option<String>, Option<String>) = conn.query_row("SELECT poster, backdrop FROM videos WHERE file_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((poster.as_deref(), backdrop), (Some("mine"), None));
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Nothing));
        assert_eq!(fake.asked().len(), asked, "nothing is asked for a title the person took the match from");
        // Their own pick is used without a search
        choose(&conn, "movie", "2", Some("tmdb:603")).unwrap();
        assert_eq!(movie(&ctx, 2, "Home video", None), Ok(Kept::Whole));
        assert!(!fake.asked()[asked..].iter().any(|a| a.contains("/search/")));
        let state: String = conn.query_row("SELECT state FROM lookups WHERE kind = 'movie' AND key = '2'", [], |r| r.get(0)).unwrap();
        assert_eq!(state, "chosen");

        std::fs::remove_dir_all(cache).ok();
    }

    /// The user's own cases (2026-12-06): "The_Third_Man_12345" was not found, and neither was a film named only by
    /// its folder.
    #[test]
    fn a_name_with_something_added_and_a_name_only_the_folder_has_are_found() {
        let (conn, cache) = library("readings");
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (10, 'D:\\F\\The_Third_Man_12345.mkv', 1, 1, 'video', 1, 1), (11, 'D:\\F\\The Third Man (1949)\\ttm-grp.mkv', 1, 1, 'video', 1, 1),
               (12, 'D:\\F\\The Third Man (1949)\\ttm-grp-trailer.mkv', 1, 1, 'video', 1, 1), (13, 'D:\\F\\The Third Man\\ttm-grp.mkv', 1, 1, 'video', 1, 1),
               (14, 'D:\\F\\Thrillers\\ttm-grp.mkv', 1, 1, 'video', 1, 1), (15, 'D:\\F\\Thrillers\\Another Film.mkv', 1, 1, 'video', 1, 1),
               (16, 'D:\\F\\The Third Man Restored Edition.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, duration_ms) VALUES (10, 'movie', 'x', 6240000), (11, 'movie', 'x', 6240000), (12, 'movie', 'x', 120000), (13, 'movie', 'x', 6240000),
               (14, 'movie', 'x', 6240000), (15, 'movie', 'x', 6000000), (16, 'movie', 'x', 6240000);",
        )
        .unwrap();
        let found = br#"{"results":[{"id":1092,"title":"The Third Man","original_title":"The Third Man","release_date":"1949-08-31","popularity":30}]}"#.to_vec();
        let fake = Fake::start(vec![
            ("/search/movie", 200, br#"{"results":[]}"#.to_vec()),
            ("/search/movie?query=The+Third+Man&language=en-US&include_adult=false&page=1&api_key=k", 200, found.clone()),
            ("/search/movie?query=The+Third+Man&language=en-US&include_adult=false&page=1&year=1949&api_key=k", 200, found),
            ("/movie/1092", 200, br#"{"id":1092,"title":"The Third Man","original_title":"The Third Man","release_date":"1949-08-31","overview":"Vienna.","runtime":104}"#.to_vec()),
        ]);
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        // What a lookup came to: its state, whether it is shown to the person, and whether a close name is why.
        let came_to = |file: i64| -> (String, bool, bool) {
            conn.query_row("SELECT state, look, coalesce(reasons, '') FROM lookups WHERE kind = 'movie' AND key = ?1", [file.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?.contains("close-name")))).unwrap()
        };
        let searches = |from: usize| fake.asked()[from..].iter().filter(|a| a.contains("/search/")).count();
        let (matched, sure, shown) = ("matched".to_string(), false, true);

        // An id at the end is no word of the title: without it the film is found, as surely as by its name.
        assert_eq!(movie(&ctx, 10, "The Third Man 12345", None), Ok(Kept::Whole), "{:?}", fake.asked());
        assert_eq!(came_to(10), (matched.clone(), sure, false));
        // The file's name says nothing TMDB knows; its own folder names the film and its year (the trailer beside it is no other film).
        assert_eq!(movie(&ctx, 11, "ttm grp", None), Ok(Kept::Whole));
        assert_eq!(came_to(11), (matched.clone(), sure, false));
        // A folder with no year is a guess: taken, and shown to the person.
        assert_eq!(movie(&ctx, 13, "ttm grp", None), Ok(Kept::Whole));
        assert_eq!(came_to(13), (matched.clone(), shown, true));
        // A folder of several films names none of them.
        let before = fake.asked().len();
        assert_eq!(movie(&ctx, 14, "ttm grp", None), Ok(Kept::Nothing));
        assert_eq!((came_to(14).0.as_str(), searches(before)), ("none", 1));
        // Words added to a name: without them the film is found, as a guess.
        assert_eq!(movie(&ctx, 16, "The Third Man Restored Edition", None), Ok(Kept::Whole));
        assert_eq!(came_to(16), (matched.clone(), shown, true));
        // A refresh asks by the title's number, and counts the film as it did: the one found without its id is still sure.
        ask_again(&conn, "movie", "10");
        let before = fake.asked().len();
        assert_eq!(movie(&ctx, 10, "The Third Man", Some(1949)), Ok(Kept::Whole));
        assert_eq!((came_to(10), searches(before)), ((matched, sure, false), 0));
        // A name with nothing to cut costs no more than it did: one search.
        let before = fake.asked().len();
        assert_eq!(movie(&ctx, 2, "Home video", None), Ok(Kept::Nothing));
        assert_eq!(searches(before), 1);

        // What found nothing before names were read these ways is asked again, once; what the person found fine is not.
        conn.execute("UPDATE lookups SET seen_ok = 1 WHERE kind = 'movie' AND key = '14'", []).unwrap();
        let unfound = || -> Vec<String> { conn.prepare("SELECT key FROM lookups WHERE state = 'none' ORDER BY key").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect() };
        assert_eq!(unfound(), ["14", "2"]);
        ask_unfound_again(&conn);
        assert_eq!(unfound(), ["14"]);
        assert_eq!(movie(&ctx, 2, "Home video", None), Ok(Kept::Nothing));
        ask_unfound_again(&conn);
        assert_eq!(unfound(), ["14", "2"], "only once");

        std::fs::remove_dir_all(cache).ok();
    }

    fn state_of(conn: &Connection, kind: &str, key: &str) -> (String, Option<String>, i64) {
        conn.query_row("SELECT state, external_id, tried_at FROM lookups WHERE kind = ?1 AND key = ?2", [kind, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
    }

    #[test]
    fn a_picture_or_a_rating_that_did_not_come_is_asked_again_by_the_same_id() {
        let (conn, cache) = library("partly");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let omdb = Omdb::at(format!("{}/omdb", fake.url), "o".into());
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: Some(&omdb) };
        let art = |id: i64| -> (Option<String>, Option<String>) { conn.query_row("SELECT poster, backdrop FROM videos WHERE file_id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap() };

        fake.set("/img/w780/m.jpg", 502, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Partly));
        assert_eq!(state_of(&conn, "movie", "1"), ("matched".into(), Some("tmdb:603".into()), 0));
        assert!(art(1).0.is_none() && art(1).1.is_some(), "the backdrop came");
        // It is asked again by its id: the search is not repeated, so a wrong name now changes nothing.
        fake.set("/img/w780/m.jpg", 200, jpeg(10));
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "Anything else", None), Ok(Kept::Whole));
        let score: i64 = conn.query_row("SELECT score FROM lookups WHERE kind = 'movie' AND key = '1'", [], |r| r.get(0)).unwrap();
        assert!(score >= 75, "its own file's name is compared, not what the library calls it");
        assert!(!fake.asked()[asked..].iter().any(|a| a.contains("/search/")));
        assert!(art(1).0.is_some() && state_of(&conn, "movie", "1").2 > 0);

        // A picture TMDB doesn't have is not asked for again and again.
        fake.set("/img/w1280/b.jpg", 404, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", None), Ok(Kept::Whole));
        // A rating that isn't answered leaves the one that is known.
        fake.set("/omdb/?i=tt0133093&apikey=o", 500, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", None), Ok(Kept::Whole), "one asked for lately is not asked again");
        conn.execute("UPDATE metadata SET fetched_at = 1 WHERE source = 'omdb'", []).unwrap();
        assert_eq!(movie(&ctx, 1, "The Matrix", None), Ok(Kept::Partly));
        let imdb: f64 = conn.query_row("SELECT rating FROM metadata WHERE file_id = 1 AND source = 'omdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(imdb, 8.7);

        // A series keeps the poster it has when it can't be fetched again.
        assert_eq!(show(&ctx, "dark", "Dark", None, &[File::new(3, 1, 1)]), Ok(Kept::Whole));
        let poster = |conn: &Connection| -> Option<String> { conn.query_row("SELECT poster FROM shows WHERE key = 'dark' AND source = 'tmdb'", [], |r| r.get(0)).unwrap() };
        let before = poster(&conn);
        fake.set("/img/w780/d.jpg", 500, vec![]);
        conn.execute("UPDATE images SET remote = NULL", []).unwrap();
        assert_eq!(show(&ctx, "dark", "Dark", None, &[File::new(3, 1, 1), File::new(4, 1, 2)]), Ok(Kept::Partly));
        assert!(before.is_some() && poster(&conn) == before);
        // The episode that came later has its name now
        let name: String = conn.query_row("SELECT title FROM metadata WHERE file_id = 4 AND source = 'tmdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(name, "Lies");
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_persons_pick_changes_nothing_until_it_has_been_fetched() {
        let (conn, cache) = library("rematch");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        let title = |id: i64| -> Option<String> { conn.query_row("SELECT title FROM metadata WHERE file_id = ?1 AND source = 'tmdb'", [id], |r| r.get(0)).ok() };

        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        let before = state_of(&conn, "movie", "1");
        // 604 can't be fetched: the film keeps its title, its pictures and its state.
        fake.set("/movie/604", 500, vec![]);
        assert_eq!(rematch(&ctx, &Target::Movie(1), 604), Err(Failure::Server(500)));
        assert_eq!((title(1).as_deref(), state_of(&conn, "movie", "1")), (Some("The Matrix"), before));
        // Now it can
        fake.set("/movie/604", 200, br#"{"id":604,"title":"The Matrix Reloaded","release_date":"2003-05-15"}"#.to_vec());
        assert_eq!(rematch(&ctx, &Target::Movie(1), 604), Ok(Kept::Whole));
        assert_eq!((title(1).as_deref(), state_of(&conn, "movie", "1").0.as_str()), (Some("The Matrix Reloaded"), "chosen"));
        // A season that can't be fetched leaves a series as it was, too.
        fake.set("/tv/70523/season/1", 500, vec![]);
        assert_eq!(rematch(&ctx, &Target::Show("dark", &[File::new(3, 1, 1)]), 70523), Err(Failure::Server(500)));
        assert_eq!(conn.query_row("SELECT count(*) FROM shows", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        // TMDB took the picked title away: the pick stays, and no other title is searched for in its place.
        fake.set("/movie/604", 404, vec![]);
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Nothing));
        assert!(!fake.asked()[asked..].iter().any(|a| a.contains("/search/")));
        assert_eq!((state_of(&conn, "movie", "1").0.as_str(), title(1).as_deref()), ("chosen", Some("The Matrix Reloaded")));
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn titles_that_lost_their_pictures_are_asked_again_once() {
        let (conn, cache) = library("lost");
        conn.execute_batch(
            "UPDATE videos SET poster = 'p' WHERE file_id = 2;
             INSERT INTO shows(key, source, external_id, poster, fetched_at) VALUES ('dark', 'tmdb', 'tmdb:70523', NULL, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:603', 9), ('movie', '2', 'chosen', 'tmdb:604', 9),
               ('movie', '3', 'removed', NULL, 9), ('show', 'dark', 'matched', 'tmdb:70523', 9);",
        )
        .unwrap();
        let tried = |conn: &Connection| -> Vec<i64> { conn.prepare("SELECT tried_at FROM lookups ORDER BY kind, key").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect() };
        ask_lost_again(&conn);
        assert_eq!(tried(&conn), [0, 9, 9, 0]);
        conn.execute("UPDATE lookups SET tried_at = 9", []).unwrap();
        ask_lost_again(&conn);
        assert_eq!(tried(&conn), [9, 9, 9, 9]);
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_refresh_asks_by_number_fetches_no_picture_twice_and_keeps_what_the_person_found_fine() {
        let (conn, cache) = library("refresh");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        assert_eq!(show(&ctx, "dark", "Dark", None, &[File::new(3, 1, 1)]), Ok(Kept::Whole));
        let row = |conn: &Connection| -> (i64, bool, bool, i64) { conn.query_row("SELECT score, look, seen_ok, refresh_at FROM lookups WHERE kind = 'show'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap() };
        let (score, look, _, refresh) = row(&conn);
        assert!(score < 75 && look, "a name alone, with no year and no seasons to compare, is worth a look: {score}");
        assert!(refresh > db::now() + 20 * DAY && refresh < db::now() + 35 * DAY);
        assert_eq!(doc(&conn, Kind::Show, 70523).map(|t| t.title), Some("Dark".into()));
        conn.execute("UPDATE lookups SET seen_ok = 1", []).unwrap();
        let asked = fake.asked().len();
        assert_eq!(show(&ctx, "dark", "Dark (as TMDB calls it)", None, &[File::new(3, 1, 1)]), Ok(Kept::Whole));
        let since = fake.asked()[asked..].to_vec();
        assert!(!since.iter().any(|a| a.contains("/search/") || a.contains("/img/")), "{since:?}");
        assert!(row(&conn).2, "the person said it is right");

        // Six months on, with no way to ask: TMDB's words and pictures go, the number stays, and it is asked again
        assert_eq!(purge(&conn, &cache, db::now() + 100 * DAY), 0);
        assert!(purge(&conn, &cache, db::now() + 190 * DAY) > 0);
        let left: i64 = conn.query_row("SELECT (SELECT count(*) FROM tmdb_docs) + (SELECT count(*) FROM metadata WHERE source = 'tmdb') + (SELECT count(*) FROM shows WHERE source = 'tmdb')", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        assert_eq!(state_of(&conn, "show", "dark"), ("matched".into(), Some("tmdb:70523".into()), 0));
        std::fs::remove_dir_all(cache).ok();
    }

    fn pictures(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT hash FROM images WHERE origin = 'tmdb' ORDER BY hash").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect()
    }

    #[test]
    fn a_picture_kept_through_refreshes_still_goes_after_six_months_and_is_fetched_anew_before() {
        let (conn, cache) = library("pictures-age");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        let kept = pictures(&conn);
        assert_eq!(kept.len(), 2);
        let fetched: i64 = conn.query_row("SELECT min(fetched_at) FROM images WHERE origin = 'tmdb'", [], |r| r.get(0)).unwrap();
        assert!(fetched >= db::now() - 5);

        // The words were refreshed a day ago, but the pictures came 190 days ago: they go, files and all
        conn.execute("UPDATE images SET fetched_at = ?1 WHERE origin = 'tmdb'", [db::now() - 190 * DAY]).unwrap();
        assert_eq!(purge(&conn, &cache, db::now()), 2);
        assert!(pictures(&conn).is_empty());
        assert!(kept.iter().all(|h| !cache.join(format!("{h}.jpg")).exists()));
        let (poster, backdrop): (Option<String>, Option<String>) = conn.query_row("SELECT poster, backdrop FROM videos WHERE file_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((poster, backdrop), (None, None));
        assert_eq!(state_of(&conn, "movie", "1"), ("matched".into(), Some("tmdb:603".into()), 0), "asked again, by its number");
        let words: i64 = conn.query_row("SELECT count(*) FROM metadata WHERE source = 'tmdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(words, 1, "words asked a day ago stay");

        // Asked again, they come back dated today
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        assert_eq!(pictures(&conn), kept);

        // A refresh reuses a picture fetched lately, and fetches one near its six months again
        conn.execute("UPDATE images SET fetched_at = ?1 WHERE origin = 'tmdb'", [db::now() - 100 * DAY]).unwrap();
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        assert!(!fake.asked()[asked..].iter().any(|a| a.contains("/img/")));
        conn.execute("UPDATE images SET fetched_at = ?1 WHERE origin = 'tmdb'", [db::now() - 160 * DAY]).unwrap();
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        assert_eq!(fake.asked()[asked..].iter().filter(|a| a.contains("/img/")).count(), 2);
        let oldest: i64 = conn.query_row("SELECT min(fetched_at) FROM images WHERE origin = 'tmdb'", [], |r| r.get(0)).unwrap();
        assert!(oldest >= db::now() - 5, "fetched anew, the clock starts again");
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_pages_art_goes_after_six_months_and_pictures_from_before_are_dated_by_their_files() {
        let (conn, cache) = library("art-age");
        std::fs::write(cache.join("old.png"), b"x").unwrap();
        std::fs::write(cache.join("new.jpg"), b"x").unwrap();
        std::fs::write(cache.join("mine.jpg"), b"x").unwrap();
        conn.execute_batch(
            "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin, remote, fetched_at) VALUES
               ('old', 'logo', '', 1, 1, 1, 1, 'tmdb', 'logo/l.png', NULL),
               ('new', 'face', '', 1, 1, 1, 1, 'tmdb', 'face/f.jpg', NULL),
               ('gone', 'full', '', 1, 1, 1, 1, 'tmdb', 'backdrop/g.jpg', NULL),
               ('mine', 'logo', '', 1, 1, 1, 1, 'pick', 'own', NULL);
             INSERT INTO art(kind, id, role, hash, tone) VALUES ('movie', 603, 'logo', 'old', 'light'), ('person', 6384, 'face', 'new', NULL), ('movie', 603, 'backdrop', 'gone', NULL);",
        )
        .unwrap();
        // Before they were dated: by the file's time; with no file, as old as can be. A person's own pick has no date to keep.
        assert_eq!(date_pictures(&conn, &cache), 3);
        let at = |hash: &str| -> Option<i64> { conn.query_row("SELECT fetched_at FROM images WHERE hash = ?1", [hash], |r| r.get(0)).unwrap() };
        assert!(at("new").unwrap() >= db::now() - 60);
        assert_eq!((at("gone"), at("mine")), (Some(0), None));
        conn.execute("UPDATE images SET fetched_at = ?1 WHERE hash = 'old'", [db::now() - 200 * DAY]).unwrap();

        assert_eq!(purge(&conn, &cache, db::now()), 2);
        let art: Vec<String> = conn.prepare("SELECT hash FROM art").unwrap().query_map([], |r| r.get(0)).unwrap().flatten().collect();
        assert_eq!(art, ["new"]);
        assert!(!cache.join("old.png").exists() && cache.join("new.jpg").exists() && cache.join("mine.jpg").exists());
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_running_number_and_a_double_episode_get_their_names() {
        let (conn, cache) = library("numbers");
        let fake = services();
        fake.set("/tv/70523", 200, br#"{"id":70523,"name":"Dark","first_air_date":"2017-12-01","seasons":[{"season_number":1,"episode_count":2},{"season_number":2,"episode_count":2}]}"#.to_vec());
        fake.set("/tv/70523/season/1", 200, br#"{"episodes":[{"episode_number":1,"name":"Secrets"},{"episode_number":2,"name":"Lies"}]}"#.to_vec());
        fake.set("/tv/70523/season/2", 200, br#"{"episodes":[{"episode_number":1,"name":"Beginnings"},{"episode_number":2,"name":"Dark matter"}]}"#.to_vec());
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: String::new(), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        let files = [File { last: Some(2), ..File::new(3, 1, 1) }, File { season: None, ..File::new(4, 1, 3) }];
        assert_eq!(show(&ctx, "dark", "Dark", Some(2017), &files), Ok(Kept::Whole));
        let name = |id: i64| -> String { conn.query_row("SELECT title FROM metadata WHERE file_id = ?1 AND source = 'tmdb'", [id], |r| r.get(0)).unwrap() };
        assert_eq!((name(3).as_str(), name(4).as_str()), ("Secrets / Lies", "Beginnings"));
        let map: (i64, u32, u32, String) = conn.query_row("SELECT file_id, season, number, how FROM episode_map", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(map, (4, 2, 1, "counted".into()));
        std::fs::remove_dir_all(cache).ok();
    }
}
