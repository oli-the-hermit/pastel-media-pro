//! Which title a file is, and what is kept of TMDB's answer (plan D13; the asking itself is `tmdb.rs`).
//!
//! A film is found by an id beside it (`.nfo`, sidecar), or else by its name and year, and only when that is plain
//! (`tmdb::pick`). What is kept: a `metadata` row with source `tmdb` (and `omdb` for an IMDb rating), a poster and
//! a backdrop in the image cache. A series is found the same way and kept in `shows`; its episodes get their names,
//! words and pictures from its seasons. A person's own art and `.nfo` always come first; a frame taken from the
//! video gives way to TMDB's picture. `lookups` remembers what was asked, and what a person chose themselves.

use crate::db;
use crate::online::{Failure, Http};
use crate::tmdb::{self, Episode, Kind, Omdb, Title, Tmdb};
use rusqlite::{params, Connection, OptionalExtension};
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
pub fn keep_picture(conn: &Connection, cache: &Path, bytes: &[u8], kind: &str) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let jpeg = if image::guess_format(bytes).ok() == Some(image::ImageFormat::Jpeg) {
        bytes.to_vec()
    } else {
        let mut out = vec![];
        image::DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)).ok()?;
        out
    };
    let mut h = blake3::Hasher::new();
    h.update(kind.as_bytes());
    h.update(&jpeg);
    let hash = h.finalize().to_hex()[..32].to_string();
    let file = cache.join(format!("{hash}.jpg"));
    std::fs::write(&file, &jpeg).ok()?;
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'tmdb')
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at",
        params![hash, kind, file.to_string_lossy(), img.width(), img.height(), jpeg.len() as i64, db::now()],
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
        match self.ctx.tmdb.picture(path, size) {
            Ok(bytes) => {
                let kept = keep_picture(self.ctx.conn, self.ctx.cache, &bytes, kind);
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

    /// The IMDb rating: `None` when it was not answered (what is known stays), `Some(None)` when there is none.
    fn rating(&mut self, imdb_id: Option<&str>) -> Option<Option<(String, f64)>> {
        let Some((omdb, id)) = self.ctx.omdb.zip(imdb_id) else { return Some(None) };
        if self.offline {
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

/// `asked_at`: when the asking began (what was added since is asked about again), 0 to ask again another time.
fn note(conn: &Connection, kind: &str, key: &str, state: &str, external_id: Option<&str>, asked_at: i64) {
    // A person's own choice is never written over by what was found by itself.
    let _ = conn.execute(
        "INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(kind, key) DO UPDATE SET state = CASE WHEN lookups.state IN ('chosen', 'removed') THEN lookups.state ELSE excluded.state END,
           external_id = CASE WHEN lookups.state IN ('chosen', 'removed') THEN lookups.external_id ELSE excluded.external_id END, tried_at = excluded.tried_at",
        params![kind, key, state, external_id, asked_at],
    );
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

/// The title a file or series is: by the first id TMDB still has, else by its name and year (`named`).
fn resolve(ctx: &Ctx, kind: Kind, ids: &[String], named: Option<(&str, Option<u16>)>) -> Result<Option<Title>, Failure> {
    let title = |n: u64| match ctx.tmdb.title(kind, n) {
        // TMDB took it away
        Err(Failure::NotFound) => Ok(None),
        other => other.map(Some),
    };
    for id in ids {
        if let Some(n) = tmdb_number(ctx, kind, id)? {
            if let Some(t) = title(n)? {
                return Ok(Some(t));
            }
        }
    }
    let Some((name, year)) = named else { return Ok(None) };
    // With its year first; a file's year is often one off TMDB's, which a search by year never shows.
    for searched in if year.is_some() { vec![year, None] } else { vec![None] } {
        if let Some(c) = tmdb::pick(kind, &ctx.tmdb.search(kind, name, searched)?, name, year) {
            return title(c.id);
        }
    }
    Ok(None)
}

/// How a title is asked for: the ids it is known by, best first, and whether its name may be searched. `None` when
/// the person said it has no match. Their own pick is used alone: it is never replaced by a search.
fn known(ctx: &Ctx, kind: &str, key: &str, beside: Option<String>) -> Option<(Vec<String>, bool)> {
    match chosen(ctx.conn, kind, key) {
        Some((state, _)) if state == "removed" => None,
        Some((_, id)) => Some((id.into_iter().collect(), false)),
        None => Some((beside.into_iter().chain(matched_before(ctx.conn, kind, key)).collect(), true)),
    }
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
    match resolve(ctx, Kind::Movie, &ids, search.then_some((name, year)))? {
        Some(t) => keep_movie(ctx, file_id, &t, asked_at),
        None => {
            note(ctx.conn, "movie", &key, "none", None, asked_at);
            Ok(Kept::Nothing)
        }
    }
}

fn stored(e: rusqlite::Error) -> Failure {
    Failure::Other(e.to_string())
}

/// Ends a lookup: matched, and whether all of it came.
fn matched(ctx: &Ctx, kind: &str, key: &str, external: &str, asked_at: i64, whole: bool) -> Kept {
    note(ctx.conn, kind, key, "matched", Some(external), if whole { asked_at } else { 0 });
    if whole {
        Kept::Whole
    } else {
        Kept::Partly
    }
}

fn keep_movie(ctx: &Ctx, file_id: i64, t: &Title, asked_at: i64) -> Result<Kept, Failure> {
    let external = format!("tmdb:{}", t.id);
    let genres = (!t.genres.is_empty()).then(|| t.genres.join(", "));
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
    if let Some(rating) = extras.rating(t.imdb_id.as_deref()) {
        let _ = ctx.conn.execute("DELETE FROM metadata WHERE file_id = ?1 AND source = 'omdb'", [file_id]);
        if let Some((imdb, rating)) = rating {
            let _ = ctx.conn.execute("INSERT INTO metadata(file_id, source, external_id, rating, fetched_at) VALUES (?1, 'omdb', ?2, ?3, ?4)", params![file_id, imdb, rating, db::now()]);
        }
    }
    Ok(matched(ctx, "movie", &file_id.to_string(), &external, asked_at, extras.whole))
}

/// An episode of a series being looked up: its file, season and number.
pub type EpisodeFile = (i64, u32, u32);

/// A season's number and what TMDB lists in it.
type Season = (u32, Vec<Episode>);

/// The seasons the episodes are in, as TMDB lists them.
fn seasons(ctx: &Ctx, show: u64, episodes: &[EpisodeFile]) -> Result<Vec<Season>, Failure> {
    let mut numbers: Vec<u32> = episodes.iter().map(|e| e.1).collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers.into_iter().map(|n| Ok((n, ctx.tmdb.season(show, n)?))).collect()
}

/// Looks one series up and keeps what was found, for the series and for each of its episodes.
pub fn show(ctx: &Ctx, key: &str, name: &str, year: Option<u16>, episodes: &[EpisodeFile]) -> Result<Kept, Failure> {
    let asked_at = db::now();
    let beside: Option<String> = ctx.conn.query_row("SELECT external_id FROM shows WHERE key = ?1 AND source = 'nfo' AND external_id IS NOT NULL", [key], |r| r.get(0)).optional().ok().flatten();
    let Some((ids, search)) = known(ctx, "show", key, beside) else { return Ok(Kept::Nothing) };
    match resolve(ctx, Kind::Show, &ids, search.then_some((name, year)))? {
        Some(t) => {
            let listed = seasons(ctx, t.id, episodes)?;
            keep_show(ctx, key, &t, &listed, episodes, asked_at)
        }
        None => {
            note(ctx.conn, "show", key, "none", None, asked_at);
            Ok(Kept::Nothing)
        }
    }
}

fn keep_show(ctx: &Ctx, key: &str, t: &Title, listed: &[Season], episodes: &[EpisodeFile], asked_at: i64) -> Result<Kept, Failure> {
    let external = format!("tmdb:{}", t.id);
    let mut extras = Extras::new(ctx);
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
    if let Some(rating) = extras.rating(t.imdb_id.as_deref()) {
        let _ = ctx.conn.execute("DELETE FROM shows WHERE key = ?1 AND source = 'omdb'", [key]);
        if let Some((imdb, rating)) = rating {
            let _ = ctx.conn.execute("INSERT INTO shows(key, source, external_id, rating, fetched_at) VALUES (?1, 'omdb', ?2, ?3, ?4)", params![key, imdb, rating, db::now()]);
        }
    }
    for (season, listed) in listed {
        for (file_id, _, number) in episodes.iter().filter(|e| e.1 == *season) {
            let Some(e) = listed.iter().find(|l| l.number == *number) else { continue };
            let _ = ctx.conn.execute(
                "INSERT OR REPLACE INTO metadata(file_id, source, external_id, title, overview, runtime_min, language, fetched_at) VALUES (?1, 'tmdb', ?2, ?3, ?4, ?5, ?6, ?7)",
                params![file_id, external, e.name, e.overview, e.runtime_min, ctx.tmdb.language, db::now()],
            );
            if replaceable(ctx.conn, *file_id, "still") {
                if let Some(hash) = extras.picture(e.still_path.as_deref(), tmdb::STILL, "still") {
                    let _ = ctx.conn.execute("UPDATE videos SET still = ?2 WHERE file_id = ?1", params![file_id, hash]);
                }
            }
        }
    }
    Ok(matched(ctx, "show", key, &external, asked_at, extras.whole))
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

/// What a person picked a title for: a film's file, or a series with its episodes.
pub enum Target<'a> {
    Movie(i64),
    Show(&'a str, &'a [EpisodeFile]),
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
            Target::Show(key, episodes) => unmatch_show(conn, key, &episodes.iter().map(|e| e.0).collect::<Vec<_>>()),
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
    let listed = match target {
        Target::Show(_, episodes) => seasons(ctx, id, episodes)?,
        Target::Movie(_) => vec![],
    };
    target.unmatch(ctx.conn);
    target.choose(ctx.conn, Some(&format!("tmdb:{id}")))?;
    match target {
        Target::Movie(file_id) => keep_movie(ctx, *file_id, &t, asked_at),
        Target::Show(key, episodes) => keep_show(ctx, key, &t, &listed, episodes, asked_at),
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
            ("/img/w342/m.jpg", 200, jpeg(10)),
            ("/img/w1280/b.jpg", 200, jpeg(20)),
            ("/img/w342/d.jpg", 200, jpeg(30)),
            ("/img/w1280/db.jpg", 200, jpeg(40)),
            ("/img/w300/s1.jpg", 200, jpeg(50)),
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
        assert_eq!(show(&ctx, "dark", "Dark", None, &[(3, 1, 1), (4, 1, 2)]), Ok(Kept::Whole));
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

        fake.set("/img/w342/m.jpg", 502, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Partly));
        assert_eq!(state_of(&conn, "movie", "1"), ("matched".into(), Some("tmdb:603".into()), 0));
        assert!(art(1).0.is_none() && art(1).1.is_some(), "the backdrop came");
        // It is asked again by its id: the search is not repeated, so a wrong name now changes nothing.
        fake.set("/img/w342/m.jpg", 200, jpeg(10));
        let asked = fake.asked().len();
        assert_eq!(movie(&ctx, 1, "Anything else", None), Ok(Kept::Whole));
        assert!(!fake.asked()[asked..].iter().any(|a| a.contains("/search/")));
        assert!(art(1).0.is_some() && state_of(&conn, "movie", "1").2 > 0);

        // A picture TMDB doesn't have is not asked for again and again.
        fake.set("/img/w1280/b.jpg", 404, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", None), Ok(Kept::Whole));
        // A rating that isn't answered leaves the one that is known.
        fake.set("/omdb/?i=tt0133093&apikey=o", 500, vec![]);
        assert_eq!(movie(&ctx, 1, "The Matrix", None), Ok(Kept::Partly));
        let imdb: f64 = conn.query_row("SELECT rating FROM metadata WHERE file_id = 1 AND source = 'omdb'", [], |r| r.get(0)).unwrap();
        assert_eq!(imdb, 8.7);

        // A series keeps the poster it has when it can't be fetched again.
        assert_eq!(show(&ctx, "dark", "Dark", None, &[(3, 1, 1)]), Ok(Kept::Whole));
        let poster = |conn: &Connection| -> Option<String> { conn.query_row("SELECT poster FROM shows WHERE key = 'dark' AND source = 'tmdb'", [], |r| r.get(0)).unwrap() };
        let before = poster(&conn);
        fake.set("/img/w342/d.jpg", 500, vec![]);
        assert_eq!(show(&ctx, "dark", "Dark", None, &[(3, 1, 1), (4, 1, 2)]), Ok(Kept::Partly));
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
        assert_eq!(rematch(&ctx, &Target::Show("dark", &[(3, 1, 1)]), 70523), Err(Failure::Server(500)));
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
}
