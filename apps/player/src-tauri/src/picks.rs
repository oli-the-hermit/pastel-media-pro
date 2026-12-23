//! Choose pictures: a title's poster, backdrop and logo, or an episode's picture, picked by the person among TMDB's
//! others, frames of the video, or an image of their own.
//!
//! A pick is an edit (`edits.rs`): a row that names a picture, laid over the automatic one when the library is read.
//! The automatic one keeps its slot and goes on being brought up to date behind it, so "Use automatic" shows it at
//! once. A picked picture is kept as its own kind (`images.origin` "pick", hashed apart from every other picture):
//! no lookup, rescan or frame ever takes its place, and Clear cache leaves it. What is offered and not chosen is
//! swept away like any picture nothing points at.

use crate::art;
use crate::db::{self, Db};
use crate::edits::{self, Edit, Target, What};
use crate::library::{self, Library};
use crate::online::{self, Failure, Http};
use crate::tmdb::{self, Art, Kind, Tmdb};
use image::DynamicImage;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// The largest image of a person's own that is read, in bytes.
const OWN_MAX: u64 = 40 * 1024 * 1024;
/// How wide a picked picture is kept, by what it is for.
const POSTER_WIDTH: u32 = 780;
const BACKDROP_WIDTH: u32 = 1920;
const STILL_WIDTH: u32 = 780;
const LOGO_WIDTH: u32 = 800;
const COVER_WIDTH: u32 = 1000;
/// Frames offered at a time.
const FRAMES_AT_ONCE: usize = 4;

/// One of TMDB's pictures of a title.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Offered {
    pub path: String,
    /// Two letters; nothing for a picture with no words on it.
    pub lang: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// One picture of a title in Choose pictures: what shows now, what would by itself, and what else TMDB has.
#[derive(Serialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    /// poster, backdrop, logo; an episode's: still.
    pub role: String,
    /// The picture shown now, and the one that would be by itself: hashes. The same while it is not the person's own.
    pub current: Option<String>,
    pub automatic: Option<String>,
    pub own: bool,
    /// Where the person's own came from: "tmdb:/x.jpg", "frame:35", "own".
    pub source: Option<String>,
    /// A logo's, light or dark: the surface it reads on is the other.
    pub tone: Option<String>,
    pub automatic_tone: Option<String>,
    /// TMDB's pictures of it. `chosen` is the path of the one that is the automatic picture, when that is TMDB's
    /// (and not art beside the file, or a frame): it is offered once, as the automatic one.
    pub tmdb: Vec<Offered>,
    pub chosen: Option<String>,
    /// Frames of the video can be offered (not for a logo, nor for a file that can't be found).
    pub frames: bool,
    /// The picture shown now is a frame the app took by itself, since no picture of the title was found. Choose
    /// pictures then makes other frames at once, to choose among.
    pub made: bool,
}

/// A picture that was made to be picked: a frame, or an image of the person's own.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub hash: String,
    pub width: u32,
    pub height: u32,
    /// A frame's place in the video, in hundredths.
    pub at: Option<u8>,
    pub tone: Option<String>,
}

/// Which picture the person picked.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "from", rename_all = "lowercase")]
pub enum Source {
    /// "Use automatic".
    Automatic,
    /// One of TMDB's, by its path.
    Tmdb { path: String },
    /// A frame or an image of their own that was made before (`picture_frames`, `picture_open`).
    Made { hash: String },
}

fn roles_of(kind: &str) -> &'static [&'static str] {
    if kind == "episode" {
        &["still"]
    } else {
        &["poster", "backdrop", "logo"]
    }
}

fn role_of<'a>(kind: &str, role: &'a str) -> Result<&'a str, String> {
    roles_of(kind).contains(&role).then_some(role).ok_or_else(|| format!("no such picture: {role}"))
}

fn offered(arts: &[Art]) -> Vec<Offered> {
    arts.iter().map(|a| Offered { path: a.path.clone(), lang: a.lang.clone(), width: a.width, height: a.height }).collect()
}

/// A logo's tone as it is kept with the picture TMDB chose by itself.
fn kept_tone(conn: &Connection, kind: &str, id: u64) -> Option<String> {
    conn.query_row("SELECT tone FROM art WHERE kind = ?1 AND id = ?2 AND role = 'logo'", params![kind, id as i64], |r| r.get(0)).optional().ok().flatten().flatten()
}

/// What Choose pictures shows of a title.
pub fn state(conn: &Connection, lib: &Library, what: &What) -> Result<Vec<Role>, String> {
    let failed = |e: rusqlite::Error| e.to_string();
    let target = edits::target(lib, what)?;
    // What the library shows now, what it was before the person's picks, the person's picks, and TMDB's answer.
    let (shown, was, own, doc, missing): ([Option<&String>; 3], Option<&edits::Was>, edits::Edits, Option<(Kind, tmdb::Title)>, bool) = match &target {
        Target::Film(m, ids) => {
            let doc = ids.iter().find_map(|id| lookup_doc(conn, "movie", &id.to_string()));
            ([m.poster.as_ref(), m.backdrop.as_ref(), None], lib.automatic.get(&edits::film_key(m)), edits::of_files(conn, ids).map_err(failed)?, doc.map(|t| (Kind::Movie, t)), m.missing)
        }
        Target::Series(s) => {
            let doc = lookup_doc(conn, "show", &s.key);
            let missing = s.episodes.iter().all(|e| e.missing);
            ([s.poster.as_ref(), s.backdrop.as_ref(), None], lib.automatic.get(&edits::series_key(s)), edits::of_series(conn, &s.key).map_err(failed)?, doc.map(|t| (Kind::Show, t)), missing)
        }
        Target::Episode(e, ids) => ([e.still.as_ref(), None, None], lib.automatic.get(&edits::episode_key(e)), edits::of_files(conn, ids).map_err(failed)?, None, e.missing),
    };
    let language = online::language(conn);
    let mut out = vec![];
    for (i, role) in roles_of(&what.kind).iter().enumerate() {
        let edit = own.get(*role);
        let mut r = Role { role: role.to_string(), own: edit.is_some(), source: edit.and_then(|e| e.source.clone()), frames: *role != "logo" && cfg!(windows) && !missing, ..Default::default() };
        if *role == "logo" {
            // A logo is not in the library's tiles: TMDB's is fetched for the page, the person's own is laid over it there.
            if let Some((kind, t)) = &doc {
                let word = art::kind_word(*kind);
                r.automatic = art::kept(conn, word, t.id, "logo");
                r.automatic_tone = kept_tone(conn, word, t.id);
                r.chosen = r.automatic.as_ref().and_then(|_| art::logo_of(t, &language));
                r.tmdb = offered(&t.logos);
            }
            let picked = edit.and_then(|e| Some((e.value.clone()?, e.tone.clone()))).filter(|(hash, _)| kept(conn, hash));
            (r.current, r.tone) = match picked {
                Some((hash, tone)) => (Some(hash), tone),
                None => (r.automatic.clone(), r.automatic_tone.clone()),
            };
        } else {
            r.current = shown[i].cloned();
            r.automatic = match was.and_then(|w| w.get(*role)) {
                Some(before) => before.clone(),
                None => r.current.clone(),
            };
            if let Some((_, t)) = &doc {
                let (all, usual) = if *role == "poster" { (&t.posters, &t.poster_path) } else { (&t.backdrops, &t.backdrop_path) };
                r.tmdb = offered(all);
                r.chosen = usual.clone().filter(|path| r.automatic.as_ref().is_some_and(|hash| fetched_from(conn, hash, path)));
            }
            r.made = !r.own && r.current.as_ref().is_some_and(|hash| a_frame(conn, hash));
        }
        out.push(r);
    }
    Ok(out)
}

/// TMDB's answer for a title, by its lookup's key.
fn lookup_doc(conn: &Connection, kind: &str, key: &str) -> Option<tmdb::Title> {
    let external: Option<String> = conn.query_row("SELECT external_id FROM lookups WHERE kind = ?1 AND key = ?2 AND state IN ('matched', 'chosen')", [kind, key], |r| r.get(0)).optional().ok().flatten().flatten();
    let id = external?.strip_prefix("tmdb:")?.parse().ok()?;
    crate::lookup::doc(conn, if kind == "movie" { Kind::Movie } else { Kind::Show }, id)
}

/// Whether a picture of the cache is this one of TMDB's (it is kept with the size and path it was fetched by).
fn fetched_from(conn: &Connection, hash: &str, path: &str) -> bool {
    conn.query_row("SELECT remote FROM images WHERE hash = ?1 AND origin = 'tmdb'", [hash], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten().is_some_and(|remote| remote.ends_with(path))
}

/// A picture the frame maker took by itself (`frames.rs`), and not one that was found or picked.
fn a_frame(conn: &Connection, hash: &str) -> bool {
    conn.query_row("SELECT 1 FROM images WHERE hash = ?1 AND origin = 'frame'", [hash], |_| Ok(())).is_ok()
}

fn kept(conn: &Connection, hash: &str) -> bool {
    conn.query_row("SELECT 1 FROM images WHERE hash = ?1", [hash], |_| Ok(())).is_ok()
}

/// A picture cut to a poster's shape around its middle: a frame of a film is wide.
fn as_poster(img: DynamicImage) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    let wide = h * 2 / 3;
    if w <= wide + wide / 8 {
        return img;
    }
    img.crop_imm((w - wide) / 2, 0, wide, h)
}

fn png(img: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Keeps a picture as one that can be picked, at the size its role is shown at. A logo stays see-through. Its hash
/// is of its own kind: a pick is never the same row as a picture some lookup or frame put in a title's slot.
pub fn keep(conn: &Connection, cache: &Path, role: &str, img: DynamicImage, from: &str, at: Option<u8>) -> Option<Made> {
    let (img, bytes, ext) = match role {
        "logo" => {
            let img = art::at_most(img, LOGO_WIDTH);
            let bytes = png(&img)?;
            (img, bytes, "png")
        }
        _ => {
            let img = match role {
                "poster" => art::at_most(if from.starts_with("frame:") { as_poster(img) } else { img }, POSTER_WIDTH),
                "backdrop" => art::at_most(img, BACKDROP_WIDTH),
                "cover" => art::at_most(img, COVER_WIDTH),
                _ => art::at_most(img, STILL_WIDTH),
            };
            let bytes = art::jpeg(&img, 86)?;
            (img, bytes, "jpg")
        }
    };
    let mut h = blake3::Hasher::new();
    h.update(b"pick");
    h.update(role.as_bytes());
    h.update(&bytes);
    let hash = h.finalize().to_hex()[..32].to_string();
    let size = art::write(cache, &hash, role, &bytes, &img, ext)?;
    conn.execute(
        "INSERT INTO images(hash, kind, path, w, h, bytes, last_used_at, origin, remote, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pick', ?8, ?7)
         ON CONFLICT(hash) DO UPDATE SET last_used_at = excluded.last_used_at, fetched_at = excluded.fetched_at",
        params![hash, role, cache.join(format!("{hash}.{ext}")).to_string_lossy(), img.width(), img.height(), size as i64, db::now(), from],
    )
    .ok()?;
    let tone = (role == "logo").then(|| art::tone(&img).to_string());
    Some(Made { hash, width: img.width(), height: img.height(), at, tone })
}

/// A path of TMDB's as its lists give it: "/abc123.jpg". Nothing else is ever asked of its picture server.
fn plain(path: &str) -> bool {
    let Some((stem, ext)) = path.strip_prefix('/').and_then(|p| p.rsplit_once('.')) else { return false };
    path.len() < 80 && !stem.is_empty() && ["jpg", "png", "svg"].contains(&ext) && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A logo drawn in SVG is there as PNG too, at any size.
fn as_png(path: &str) -> String {
    path.trim_end_matches(".svg").trim_end_matches(".png").to_string() + ".png"
}

/// One of TMDB's pictures at the size a pick is kept at.
fn fetch(tmdb: &Tmdb, role: &str, path: &str) -> Result<DynamicImage, Failure> {
    let bytes = match role {
        "logo" => tmdb.picture(&as_png(path), "w500"),
        "poster" => tmdb.picture(path, tmdb::POSTER),
        _ => tmdb.picture(path, "original"),
    }?;
    image::load_from_memory(&bytes).map_err(|_| Failure::Other("the picture could not be read".into()))
}

/// Fetches one of TMDB's pictures and keeps it as a pick.
pub fn take(conn: &Connection, cache: &Path, tmdb: &Tmdb, role: &str, path: &str) -> Result<Made, Failure> {
    let img = fetch(tmdb, role, path)?;
    keep(conn, cache, role, img, &format!("tmdb:{path}"), None).ok_or_else(|| Failure::Other("the picture could not be kept".into()))
}

/// A small copy of one of TMDB's pictures, to choose by, with a logo's tone. It is not kept.
pub fn preview(tmdb: &Tmdb, role: &str, path: &str) -> Option<(Vec<u8>, &'static str, Option<&'static str>)> {
    // The sizes TMDB lists for each; the larger one is there for every picture.
    let (path, sizes) = match role {
        "logo" => (as_png(path), ["w185", "w500"]),
        "poster" => (path.to_string(), ["w342", tmdb::POSTER]),
        _ => (path.to_string(), ["w300", "w780"]),
    };
    let bytes = sizes.iter().find_map(|size| tmdb.picture(&path, size).ok())?;
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
    let tone = (role == "logo").then(|| image::load_from_memory(&bytes).ok().map(|img| art::tone(&img))).flatten();
    Some((bytes, mime, tone))
}

/// Writes a pick: the picture is the person's own from now on. Nothing for "Use automatic".
fn write(conn: &Connection, target: &Target, role: &str, pick: Option<&Made>, source: Option<String>) -> rusqlite::Result<()> {
    edits::write(conn, target, role, pick.map(|m| Edit { value: Some(m.hash.clone()), source, tone: m.tone.clone(), at: 0 }).as_ref())
}

/// A picture made before, as it is kept: nothing when it was swept away since (it is made again then).
pub fn made(conn: &Connection, cache: &Path, role: &str, hash: &str) -> Option<(Made, String)> {
    let (w, h, from): (u32, u32, String) =
        conn.query_row("SELECT w, h, remote FROM images WHERE hash = ?1 AND origin = 'pick' AND kind = ?2", params![hash, role], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().ok().flatten()?;
    let tone = (role == "logo").then(|| art::read(cache, hash).and_then(|(bytes, _)| image::load_from_memory(&bytes).ok()).map(|img| art::tone(&img).to_string())).flatten();
    Some((Made { hash: hash.to_string(), width: w, height: h, at: None, tone }, from))
}

/// Picks a title's picture, or lets go of the pick.
pub fn pick(conn: &Connection, cache: &Path, tmdb: Option<&Tmdb>, lib: &Library, what: &What, role: &str, source: &Source) -> Result<(), String> {
    let role = role_of(&what.kind, role)?;
    let target = edits::target(lib, what)?;
    let failed = |e: rusqlite::Error| e.to_string();
    match source {
        Source::Automatic => write(conn, &target, role, None, None).map_err(failed),
        Source::Tmdb { path } => {
            if !plain(path) {
                return Err("not one of TMDB's pictures".into());
            }
            let got = take(conn, cache, tmdb.ok_or("no-key")?, role, path).map_err(|e| e.to_string())?;
            write(conn, &target, role, Some(&got), Some(format!("tmdb:{path}"))).map_err(failed)
        }
        Source::Made { hash } => {
            let (got, from) = made(conn, cache, role, hash).ok_or("picture-gone")?;
            write(conn, &target, role, Some(&got), Some(from)).map_err(failed)
        }
    }
}

/// A pick of TMDB's whose picture is gone (its six months were over, `lookup::purge`) is fetched again, now that
/// TMDB answers: for a film's file, or for a series.
pub fn restore(conn: &Connection, cache: &Path, tmdb: &Tmdb, file_id: Option<i64>, series: Option<&str>) {
    let (table, column, key): (&str, &str, String) = match (file_id, series) {
        (Some(id), _) => ("file_edits", "file_id", id.to_string()),
        (None, Some(key)) => ("series_edits", "key", key.to_string()),
        _ => return,
    };
    let lost: Vec<(String, String)> = conn
        .prepare(&format!(
            "SELECT field, source FROM {table} WHERE {column} = ?1 AND field IN ('poster', 'backdrop', 'logo') AND source LIKE 'tmdb:%'
               AND (value IS NULL OR value NOT IN (SELECT hash FROM images))"
        ))
        .and_then(|mut st| st.query_map([&key], |r| Ok((r.get(0)?, r.get(1)?))).map(|rows| rows.flatten().collect()))
        .unwrap_or_default();
    for (role, source) in lost {
        let path = source.trim_start_matches("tmdb:");
        if let Some(got) = plain(path).then(|| take(conn, cache, tmdb, &role, path).ok()).flatten() {
            let _ = conn.execute(&format!("UPDATE {table} SET value = ?3, tone = ?4 WHERE {column} = ?1 AND field = ?2"), params![key, role, got.hash, got.tone]);
        }
    }
}

fn images_dir(app: &AppHandle) -> PathBuf {
    art::images_dir(app)
}

/// What Choose pictures shows of a title: each of its pictures, the automatic one, and TMDB's others.
#[tauri::command]
pub async fn pictures_get(app: AppHandle, what: What) -> Result<Vec<Role>, String> {
    let lib = library::library_get(app.clone()).await?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    state(&conn, &lib, &what)
}

/// One of TMDB's pictures, small, as a data URL, and a logo's tone. It is not kept: most are never picked.
#[tauri::command]
pub async fn picture_preview(role: String, path: String) -> Result<Option<(String, Option<String>)>, String> {
    use base64::Engine;
    let Some(key) = online::key("tmdb").filter(|_| plain(&path)) else { return Ok(None) };
    tauri::async_runtime::spawn_blocking(move || {
        let http = Http::new();
        let found = preview(&Tmdb::new(&http, key, "en-US".into()), &role, &path);
        Ok(found.map(|(bytes, mime, tone)| (format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)), tone.map(String::from))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The file frames are taken from: a film's or an episode's own, or a series' first one that can be found.
fn frames_file(lib: &Library, what: &What) -> Result<String, String> {
    match edits::target(lib, what)? {
        Target::Film(m, _) => (!m.missing).then(|| m.path.clone()),
        Target::Series(s) => s.episodes.iter().find(|e| !e.missing).map(|e| e.path.clone()),
        Target::Episode(e, _) => (!e.missing).then(|| e.path.clone()),
    }
    .ok_or_else(|| "this file can't be found".to_string())
}

/// One batch of frames is made at a time: each has an engine of its own while it lasts.
#[cfg(windows)]
static FRAMES: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(windows)]
fn frames(app: &AppHandle, path: &str, role: &str, moments: &[u8]) -> Result<Vec<Made>, String> {
    let _one = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    // A folder of its own: the engine empties the one it writes to, and the library's frames have theirs.
    let tmp = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("pick-frames-tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let cache = images_dir(app);
    let mpv = crate::engine::frame_engine(app, &tmp)?;
    let mut out = vec![];
    for at in moments.iter().take(FRAMES_AT_ONCE) {
        // The engine works without the database held: a frame of a large film takes a moment.
        let Some(img) = mpv.frame(path, (*at).clamp(1, 98), &tmp).ok().and_then(|file| image::open(file).ok()) else { continue };
        let db = app.state::<Db>();
        let conn = db.conn()?;
        if let Some(made) = keep(&conn, &cache, role, img, &format!("frame:{at}"), Some(*at)) {
            out.push(made);
        }
    }
    mpv.close();
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(out)
}

#[cfg(not(windows))]
fn frames(_app: &AppHandle, _path: &str, _role: &str, _moments: &[u8]) -> Result<Vec<Made>, String> {
    Ok(vec![])
}

/// Frames of the video at these moments (hundredths of its length, four at most), to pick one from. They are kept as
/// pictures nothing points at: the one that is picked stays, the others go with the next sweep.
#[tauri::command]
pub async fn picture_frames(app: AppHandle, what: What, role: String, moments: Vec<u8>) -> Result<Vec<Made>, String> {
    let role = role_of(&what.kind, &role)?.to_string();
    if role == "logo" {
        return Err("a logo is not a frame".into());
    }
    let lib = library::library_get(app.clone()).await?;
    let path = frames_file(&lib, &what)?;
    tauri::async_runtime::spawn_blocking(move || frames(&app, &path, &role, &moments)).await.map_err(|e| e.to_string())?
}

/// Reads an image of the person's own for a role; nothing when it is no picture that can be read.
fn open(conn: &Connection, cache: &Path, role: &str, file: &Path) -> Result<Made, String> {
    let img = decoded(file)?;
    keep(conn, cache, role, img, "own", None).ok_or_else(|| "the picture could not be kept".to_string())
}

/// A picture file of the person's own, read: "too-large" or "not-a-picture" when it can't be used.
pub fn decoded(file: &Path) -> Result<DynamicImage, String> {
    let size = std::fs::metadata(file).map_err(|_| "this file can't be read".to_string())?.len();
    if size > OWN_MAX {
        return Err("too-large".into());
    }
    let mut reader = image::ImageReader::open(file).and_then(|r| r.with_guessed_format()).map_err(|_| "this file can't be read".to_string())?;
    reader.limits(image::Limits::default());
    reader.decode().map_err(|_| "not-a-picture".to_string())
}

/// Lets the person choose an image of their own in Windows' dialog (JPEG or PNG) and keeps it to be picked; nothing
/// when they chose none. The window never names a path.
#[tauri::command]
pub async fn picture_open(app: AppHandle, role: String, title: String, images: String) -> Result<Option<Made>, String> {
    use tauri_plugin_dialog::DialogExt;
    if !["poster", "backdrop", "logo", "still", "cover"].contains(&role.as_str()) {
        return Err(format!("no such picture: {role}"));
    }
    let file: Option<PathBuf> = match crate::import::scripted_pick() {
        Some(lines) => lines.first().map(PathBuf::from),
        // In Big Picture a dialog would lie under the window: nothing is picked.
        None if crate::tv::is_on(&app) => None,
        None => app.dialog().file().set_title(title).add_filter(images, &["jpg", "jpeg", "png"]).blocking_pick_file().and_then(|f| f.into_path().ok()),
    };
    let Some(file) = file else { return Ok(None) };
    let cache = images_dir(&app);
    let db = app.state::<Db>();
    let conn = db.conn()?;
    open(&conn, &cache, &role, &file).map(Some)
}

/// Picks a title's picture (one of TMDB's, or one made before), or lets go of the pick ("Use automatic").
#[tauri::command]
pub async fn picture_pick(app: AppHandle, what: What, role: String, source: Source) -> Result<(), String> {
    let lib = library::library_get(app.clone()).await?;
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // A second connection: one of TMDB's is fetched meanwhile, and the pages go on reading the library.
        let conn = work.state::<Db>().another()?;
        let http = Http::new();
        let tmdb = online::key("tmdb").map(|key| Tmdb::new(&http, key, online::language(&conn)));
        pick(&conn, &images_dir(&work), tmdb.as_ref(), &lib, &what, &role, &source)
    })
    .await
    .map_err(|e| e.to_string())??;
    crate::online_work::announce(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache;
    use crate::library::from_db;
    use crate::lookup::{self, Ctx, Kept};
    use crate::online::fake::Fake;

    /// A real picture, `w` by `h`, of one colour; see-through around a middle block when `alpha` is set.
    fn picture(w: u32, h: u32, shade: u8, alpha: bool) -> DynamicImage {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let inside = x > w / 4 && x < w * 3 / 4 && y > h / 4 && y < h * 3 / 4;
            image::Rgba([shade, shade, shade, if alpha && !inside { 0 } else { 255 }])
        });
        DynamicImage::ImageRgba8(img)
    }
    fn jpeg(w: u32, h: u32, shade: u8) -> Vec<u8> {
        art::jpeg(&picture(w, h, shade, false), 80).unwrap()
    }

    fn library(name: &str) -> (Connection, PathBuf) {
        let conn = db::memory();
        let cache = std::env::temp_dir().join(format!("pmp-picks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\The Matrix (1999).mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Home video.mkv', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\F\\Dark\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, year, season, episode) VALUES (1, 'movie', 'The Matrix', 1999, NULL, NULL), (2, 'movie', 'Home video', NULL, NULL, NULL), (3, 'episode', 'Dark', NULL, 1, 1);",
        )
        .unwrap();
        (conn, cache)
    }

    fn services() -> Fake {
        Fake::start(vec![
            ("/search/movie", 200, br#"{"results":[{"id":603,"title":"The Matrix","original_title":"The Matrix","release_date":"1999-03-31","popularity":90}]}"#.to_vec()),
            ("/movie/603", 200, br#"{"id":603,"title":"The Matrix","original_title":"The Matrix","release_date":"1999-03-31","overview":"A hacker.","runtime":136,
                "poster_path":"/m.jpg","backdrop_path":"/b.jpg","images":{"posters":[{"file_path":"/m.jpg","iso_639_1":"en","width":2000,"height":3000},{"file_path":"/other.jpg","iso_639_1":null,"width":1000,"height":1500}],
                "backdrops":[{"file_path":"/b.jpg","iso_639_1":null,"width":3840,"height":2160}],"logos":[{"file_path":"/logo.svg","iso_639_1":"en","width":500,"height":120}]}}"#.to_vec()),
            ("/img/w780/m.jpg", 200, jpeg(20, 30, 10)),
            ("/img/w1280/b.jpg", 200, jpeg(32, 18, 20)),
            ("/img/w780/other.jpg", 200, jpeg(20, 30, 200)),
            ("/img/w500/logo.png", 200, png(&picture(40, 12, 250, true)).unwrap()),
        ])
    }

    fn movie(name: &str) -> What {
        What { kind: "movie".into(), key: format!("D:\\F\\{name}.mkv") }
    }
    fn poster(conn: &Connection, id: &str) -> Option<String> {
        from_db(conn).unwrap().0.movies.into_iter().find(|m| m.id == id).unwrap().poster
    }
    fn there(cache: &Path, hash: &str) -> bool {
        art::read(cache, hash).is_some()
    }

    #[test]
    fn a_picked_poster_stays_over_what_tmdb_brings_and_use_automatic_shows_that_again() {
        let (conn, cache) = library("tmdb");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        assert_eq!(lookup::movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        let usual = poster(&conn, "v1").unwrap();
        let lib = from_db(&conn).unwrap().0;
        let matrix = movie("The Matrix (1999)");

        // What Choose pictures offers: the one shown, and TMDB's others
        let roles = state(&conn, &lib, &matrix).unwrap();
        assert_eq!(roles.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(), ["poster", "backdrop", "logo"]);
        assert_eq!((roles[0].current.as_ref(), roles[0].automatic.as_ref(), roles[0].own, roles[0].chosen.as_deref()), (Some(&usual), Some(&usual), false, Some("/m.jpg")));
        assert_eq!(roles[0].tmdb.iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), ["/m.jpg", "/other.jpg"]);
        assert_eq!((roles[2].tmdb.len(), roles[2].chosen.as_deref(), roles[2].frames), (1, None, false), "its logo was not fetched yet: it is offered with the others");

        pick(&conn, &cache, Some(&tmdb), &lib, &matrix, "poster", &Source::Tmdb { path: "/other.jpg".into() }).unwrap();
        let picked = poster(&conn, "v1").unwrap();
        assert_ne!(picked, usual);
        let (origin, from): (String, String) = conn.query_row("SELECT origin, remote FROM images WHERE hash = ?1", [&picked], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((origin.as_str(), from.as_str()), ("pick", "tmdb:/other.jpg"));
        let roles = state(&conn, &from_db(&conn).unwrap().0, &matrix).unwrap();
        assert_eq!((roles[0].current.as_ref(), roles[0].automatic.as_ref(), roles[0].own, roles[0].source.as_deref()), (Some(&picked), Some(&usual), true, Some("tmdb:/other.jpg")));

        // TMDB is asked again and writes its own poster in the slot: the pick stays over it
        lookup::ask_again(&conn, "movie", "1");
        assert_eq!(lookup::movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        assert_eq!(poster(&conn, "v1").as_ref(), Some(&picked));
        // Clear cache drops TMDB's and keeps the pick; nothing sweeps or trims it away
        assert!(cache::clear(&conn, &cache) > 0);
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!((cache::sweep(&conn, &cache), cache::trim(&conn, &cache, 0)), (0, 0));
        assert!(there(&cache, &picked) && poster(&conn, "v1").as_ref() == Some(&picked));

        // The same picture picked for a logo is another picture: a pick is of its role alone
        pick(&conn, &cache, Some(&tmdb), &lib, &matrix, "logo", &Source::Tmdb { path: "/logo.svg".into() }).unwrap();
        let logo = edits::of_files(&conn, &[1]).unwrap()["logo"].clone();
        assert_eq!((logo.tone.as_deref(), logo.source.as_deref()), (Some("light"), Some("tmdb:/logo.svg")));
        assert!(cache.join(format!("{}.png", logo.value.unwrap())).is_file());

        // Use automatic: TMDB's own again (fetched again after the clear), and the pick is swept
        assert_eq!(lookup::movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        pick(&conn, &cache, None, &lib, &matrix, "poster", &Source::Automatic).unwrap();
        assert_eq!(poster(&conn, "v1").as_ref(), Some(&usual));
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!(cache::sweep(&conn, &cache), 1);
        assert!(!there(&cache, &picked));

        // What is not one of TMDB's paths is never asked of it; without a key nothing is
        assert!(pick(&conn, &cache, Some(&tmdb), &lib, &matrix, "poster", &Source::Tmdb { path: "/../secret.jpg".into() }).is_err());
        assert_eq!(pick(&conn, &cache, None, &lib, &matrix, "poster", &Source::Tmdb { path: "/other.jpg".into() }), Err("no-key".into()));
        assert!(pick(&conn, &cache, None, &lib, &matrix, "still", &Source::Automatic).is_err(), "a film has no still");
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_picture_of_ones_own_is_kept_for_its_role_and_one_that_was_swept_is_said_to_be_gone() {
        let (conn, cache) = library("own");
        let lib = from_db(&conn).unwrap().0;
        let home = movie("Home video");
        let dir = cache.join("mine");
        std::fs::create_dir_all(&dir).unwrap();
        // A see-through PNG as a logo: its alpha and its tone are kept
        let file = dir.join("logo.png");
        std::fs::write(&file, png(&picture(1600, 400, 20, true)).unwrap()).unwrap();
        let logo = open(&conn, &cache, "logo", &file).unwrap();
        assert_eq!((logo.width, logo.tone.as_deref()), (LOGO_WIDTH, Some("dark")));
        let kept = image::open(cache.join(format!("{}.png", logo.hash))).unwrap().to_rgba8();
        assert_eq!(kept.get_pixel(0, 0)[3], 0);
        // The same file as a poster is a JPEG of its own
        let as_poster = open(&conn, &cache, "poster", &file).unwrap();
        assert_ne!(as_poster.hash, logo.hash);
        assert!(cache.join(format!("{}.jpg", as_poster.hash)).is_file());

        // A title TMDB doesn't know has its own poster and logo
        pick(&conn, &cache, None, &lib, &home, "poster", &Source::Made { hash: as_poster.hash.clone() }).unwrap();
        pick(&conn, &cache, None, &lib, &home, "logo", &Source::Made { hash: logo.hash.clone() }).unwrap();
        assert_eq!(poster(&conn, "v2"), Some(as_poster.hash.clone()));
        let page = crate::look::own(&conn, None, &crate::look::edits_of(&conn, "movie", "2").unwrap()).unwrap().0;
        assert_eq!((page.logo.as_deref(), page.logo_tone.as_deref(), page.logo_own), (Some(logo.hash.as_str()), Some("dark"), true));
        let roles = state(&conn, &from_db(&conn).unwrap().0, &home).unwrap();
        assert_eq!((roles[0].source.as_deref(), roles[0].automatic.clone(), roles[2].current.as_deref(), roles[2].tmdb.len()), (Some("own"), None, Some(logo.hash.as_str()), 0));

        // What is no picture, or too large, is refused; a made picture of another role is not this role's
        std::fs::write(dir.join("notes.png"), b"not a picture").unwrap();
        assert_eq!(open(&conn, &cache, "poster", &dir.join("notes.png")), Err("not-a-picture".into()));
        assert!(open(&conn, &cache, "poster", &dir.join("nowhere.png")).is_err());
        assert_eq!(pick(&conn, &cache, None, &lib, &home, "backdrop", &Source::Made { hash: logo.hash.clone() }), Err("picture-gone".into()));
        // Offered and not chosen: swept, and said to be gone when it is picked after all
        let other = keep(&conn, &cache, "backdrop", picture(64, 36, 90, false), "frame:35", Some(35)).unwrap();
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!(cache::sweep(&conn, &cache), 1);
        assert_eq!(pick(&conn, &cache, None, &lib, &home, "backdrop", &Source::Made { hash: other.hash }), Err("picture-gone".into()));
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_frame_becomes_a_poster_by_its_middle_and_an_episode_has_one_picture() {
        let (conn, cache) = library("frames");
        let wide = keep(&conn, &cache, "poster", picture(1920, 1080, 90, false), "frame:35", Some(35)).unwrap();
        assert_eq!((wide.width, wide.height, wide.at), (720, 1080, Some(35)));
        // A poster of TMDB's or of the person's own is left in its shape
        let tall = keep(&conn, &cache, "poster", picture(1000, 1500, 90, false), "own", None).unwrap();
        assert_eq!((tall.width, tall.height), (780, 1170));
        let still = keep(&conn, &cache, "still", picture(1920, 1080, 90, false), "frame:50", Some(50)).unwrap();
        assert_eq!(still.width, STILL_WIDTH);

        let lib = from_db(&conn).unwrap().0;
        let first = What { kind: "episode".into(), key: "D:\\F\\Dark\\Dark.S01E01.mkv".into() };
        let roles = state(&conn, &lib, &first).unwrap();
        assert_eq!((roles.len(), roles[0].role.as_str(), roles[0].own), (1, "still", false));
        pick(&conn, &cache, None, &lib, &first, "still", &Source::Made { hash: still.hash.clone() }).unwrap();
        assert_eq!(from_db(&conn).unwrap().0.series[0].episodes[0].still, Some(still.hash));
        assert!(pick(&conn, &cache, None, &lib, &first, "poster", &Source::Automatic).is_err());

        // A backdrop the app took from the video by itself is said to be one: other frames are then offered at once.
        // A frame the person picked over it is theirs, and no longer that.
        let home = movie("Home video");
        let taken = crate::frames::store(&conn, &cache, &picture(64, 36, 120, false).to_rgb8(), "backdrop", 1280).unwrap();
        conn.execute("UPDATE videos SET backdrop = ?1 WHERE file_id = 2", [&taken]).unwrap();
        let roles = state(&conn, &from_db(&conn).unwrap().0, &home).unwrap();
        assert_eq!((roles[0].current.as_ref(), roles[0].made, roles[1].current.as_ref(), roles[1].made), (None, false, Some(&taken), true));
        let mine = keep(&conn, &cache, "backdrop", picture(64, 36, 200, false), "frame:60", Some(60)).unwrap();
        pick(&conn, &cache, None, &from_db(&conn).unwrap().0, &home, "backdrop", &Source::Made { hash: mine.hash.clone() }).unwrap();
        let roles = state(&conn, &from_db(&conn).unwrap().0, &home).unwrap();
        assert_eq!((roles[1].current.as_ref(), roles[1].automatic.as_ref(), roles[1].own, roles[1].made), (Some(&mine.hash), Some(&taken), true, false));
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_pick_of_tmdbs_goes_after_six_months_and_comes_back_when_tmdb_answers() {
        let (conn, cache) = library("purge");
        let fake = services();
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: None };
        assert_eq!(lookup::movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        let lib = from_db(&conn).unwrap().0;
        let matrix = movie("The Matrix (1999)");
        pick(&conn, &cache, Some(&tmdb), &lib, &matrix, "poster", &Source::Tmdb { path: "/other.jpg".into() }).unwrap();
        let picked = poster(&conn, "v1").unwrap();
        // A picture of the person's own is theirs for good
        let mine = keep(&conn, &cache, "backdrop", picture(64, 36, 90, false), "own", None).unwrap();
        pick(&conn, &cache, None, &lib, &matrix, "backdrop", &Source::Made { hash: mine.hash.clone() }).unwrap();

        assert!(lookup::purge(&conn, &cache, db::now() + 190 * lookup::DAY) > 0);
        let edits = edits::of_files(&conn, &[1]).unwrap();
        assert_eq!((edits["poster"].value.clone(), edits["poster"].source.as_deref(), edits["backdrop"].value.as_ref()), (None, Some("tmdb:/other.jpg"), Some(&mine.hash)));
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        cache::sweep(&conn, &cache);
        assert!(!there(&cache, &picked) && there(&cache, &mine.hash));
        assert_eq!(poster(&conn, "v1"), None, "nothing of TMDB's is shown meanwhile");

        // TMDB can be asked again
        assert_eq!(lookup::movie(&ctx, 1, "The Matrix", Some(1999)), Ok(Kept::Whole));
        assert_eq!(poster(&conn, "v1"), Some(picked.clone()));
        assert!(there(&cache, &picked));
        std::fs::remove_dir_all(cache).ok();
    }

    #[test]
    fn a_preview_is_asked_small_then_larger_and_only_of_tmdbs_own_paths() {
        let fake = Fake::start(vec![("/img/w342/p.jpg", 200, jpeg(8, 12, 10)), ("/img/w500/logo.png", 200, png(&picture(40, 12, 10, true)).unwrap())]);
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: "k".into(), language: "en-US".into() };
        assert_eq!(preview(&tmdb, "poster", "/p.jpg").map(|(_, mime, tone)| (mime, tone)), Some(("image/jpeg", None)));
        // The small logo is not there: the larger one is, as a PNG whatever TMDB lists it as
        assert_eq!(preview(&tmdb, "logo", "/logo.svg").map(|(_, mime, tone)| (mime, tone)), Some(("image/png", Some("dark"))));
        assert!(fake.asked().iter().any(|a| a.contains("/img/w185/logo.png")));
        assert!(preview(&tmdb, "backdrop", "/none.jpg").is_none());
        for (path, ok) in [("/abc_DEF-123.jpg", true), ("/logo.svg", true), ("abc.jpg", false), ("/a/b.jpg", false), ("/../b.jpg", false), ("/b.gif", false), ("/.jpg", false), ("/b.jpg?x=1", false)] {
            assert_eq!(plain(path), ok, "{path}");
        }
    }
}
