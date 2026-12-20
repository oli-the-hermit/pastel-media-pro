//! Clips: the videos that are neither films nor episodes. One rule says what a clip is (the window and the lookups go
//! by it), a clip has a kind when the app is sure of it or the person said it, and a film's extras (its trailer, a
//! making-of) leave the shelves for the film's own page.

use crate::db::Db;
use crate::filters;
use crate::library::{self, LibVideo, Library};
use crate::online_work;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Shorter than this, a video that nothing else speaks for is a clip.
pub const CLIP_SECONDS: f64 = 20.0 * 60.0;
/// An upright video up to this long is a short.
pub const SHORT_SECONDS: f64 = 3.0 * 60.0;
/// The kinds a person can give a clip. The app itself only ever says music, web or short.
pub const KINDS: [&str; 4] = ["music", "web", "home", "short"];

fn file_id(id: &str) -> Option<i64> {
    id.strip_prefix('v')?.parse().ok()
}

/// What yt-dlp said of a file.
struct Web {
    channel: Option<String>,
    uploaded: Option<String>,
    url: Option<String>,
    artist: Option<String>,
    track: Option<String>,
    music: bool,
}

fn web_rows(conn: &Connection) -> rusqlite::Result<HashMap<i64, Web>> {
    conn.prepare("SELECT file_id, channel, uploaded, url, artist, track, categories FROM clip_details")?
        .query_map([], |r| {
            let categories: Option<String> = r.get(6)?;
            Ok((
                r.get(0)?,
                Web {
                    channel: r.get(1)?,
                    uploaded: r.get(2)?,
                    url: r.get(3)?,
                    artist: r.get(4)?,
                    track: r.get(5)?,
                    music: categories.is_some_and(|c| c.split(", ").any(|c| c.eq_ignore_ascii_case("music"))),
                },
            ))
        })?
        .collect()
}

/// Taller than wide, as a phone films: the pages put an upright clip in its own section, not in Clips.
fn upright(m: &LibVideo) -> bool {
    matches!((m.width, m.height), (Some(w), Some(h)) if h > w)
}

/// Whether TMDB is asked about a video. Never about what the person called a clip, nor a video yt-dlp downloaded;
/// always about what they called a film; otherwise not about a short or an upright video with no year in its name
/// (a clip or a home video). A short video with a year is asked about: it is a film once TMDB knows it.
pub fn looked_up(m: &LibVideo) -> bool {
    match m.said_shelf.as_deref() {
        Some("clip") => false,
        Some(_) => true,
        None => !m.web && !(m.year.is_none() && (upright(m) || m.duration.is_some_and(|d| d < CLIP_SECONDS))),
    }
}

/// The one rule for what a clip is: what the person said; else a film TMDB knows is a film; else a video yt-dlp
/// downloaded is a clip; else an upright video is one, however long; else a video whose length is known and under
/// twenty minutes is one.
fn is_clip(m: &LibVideo) -> bool {
    match m.said_shelf.as_deref() {
        Some(said) => said == "clip",
        None if m.matched => false,
        None => m.web || upright(m) || m.duration.is_some_and(|d| d > 0.0 && d < CLIP_SECONDS),
    }
}

/// A clip's kind, when the app is sure: a music video (the site names an artist and a song, or files it under
/// Music), a web video (yt-dlp downloaded it), or a short (upright, a few minutes at most).
fn kind_of(m: &LibVideo, web: Option<&Web>) -> Option<&'static str> {
    if let Some(w) = web {
        return Some(if (w.artist.is_some() && w.track.is_some()) || w.music { "music" } else { "web" });
    }
    (upright(m) && m.duration.is_some_and(|d| d > 0.0 && d <= SHORT_SECONDS)).then_some("short")
}

/// What an extra can be, in the order a film's page shows them: a release's sample last.
const EXTRA_KINDS: [&str; 7] = ["trailer", "featurette", "behind", "deleted", "interview", "other", "sample"];

/// What an extra is, from the word in its name or its folder's name.
fn extra_kind(word: &str) -> &'static str {
    let w: String = word.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match w.as_str() {
        "trailer" | "trailers" | "teaser" | "promo" => "trailer",
        "featurette" | "featurettes" => "featurette",
        "behindthescenes" => "behind",
        "deleted" | "deletedscenes" => "deleted",
        "interview" | "interviews" => "interview",
        "sample" | "samples" => "sample",
        _ => "other",
    }
}

fn dir_of(path: &str) -> PathBuf {
    Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default()
}

fn stem_of(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Where an extra's film would be, and by what name, from the extra's own path: the folder above an "Extras" folder
/// (any film there), or its own folder with what its name starts with ("heat" of "Heat-trailer"). And what it is.
fn sought(m: &LibVideo) -> Option<(PathBuf, String, &'static str)> {
    let folders: Vec<&str> = m.rel.split('/').collect();
    let folders = &folders[..folders.len().saturating_sub(1)];
    if let Some(at) = folders.iter().position(|f| filters::extra_folder(f)) {
        // As many folders up from the file as there are from the extras folder down.
        let mut dir = dir_of(&m.path);
        for _ in at..folders.len() {
            dir = dir.parent().map(Path::to_path_buf)?;
        }
        let named = filters::extra_word(&stem_of(&m.path)).map(|(word, _)| extra_kind(&word));
        return Some((dir, String::new(), named.filter(|k| *k != "other").unwrap_or_else(|| extra_kind(folders[at]))));
    }
    let (word, before) = filters::extra_word(&stem_of(&m.path))?;
    Some((dir_of(&m.path), before, extra_kind(&word)))
}

/// Says what each video of the library is beyond its name: a film or a clip, a clip's kind and what yt-dlp wrote of
/// it, and takes a film's extras off the shelves to that film.
pub fn apply(conn: &Connection, lib: &mut Library) -> rusqlite::Result<()> {
    let webs = web_rows(conn)?;
    let kinds: HashMap<i64, String> = conn
        .prepare("SELECT file_id, clip_kind FROM overrides WHERE clip_kind IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // What the person said of extras: the film's file, or nothing for "not an extra".
    let said: HashMap<i64, Option<i64>> = conn.prepare("SELECT file_id, host FROM extras")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;

    for m in &mut lib.movies {
        m.said_shelf = m.shelf.take();
        // Any of a film's files may be the one yt-dlp's file is beside.
        let own = file_id(&m.id).into_iter().chain(m.versions.iter().filter_map(|v| file_id(&v.id)));
        if let Some(w) = own.clone().find_map(|id| webs.get(&id)) {
            m.web = true;
            (m.channel, m.uploaded, m.url, m.artist) = (w.channel.clone(), w.uploaded.clone(), w.url.clone(), w.artist.clone());
        }
    }

    // Which videos are extras, and of which film. Only a file nothing else speaks for is one by its name: not a film
    // in several files, not one TMDB knows, not one yt-dlp downloaded, not one the person said anything of.
    let alone = |m: &LibVideo| m.versions.is_empty() && m.parts.is_empty();
    let unsaid = |m: &LibVideo| m.said_shelf.is_none() && !m.matched && !m.web;
    let mut wanted: Vec<Option<Wanted>> = lib
        .movies
        .iter()
        .map(|m| match file_id(&m.id).and_then(|id| said.get(&id)) {
            Some(Some(host)) => Some(Wanted::File(*host, sought(m).map_or("other", |s| s.2))),
            Some(None) => None,
            None if alone(m) && unsaid(m) && filters::is_extra(&m.rel) => sought(m).map(|(dir, name, kind)| Wanted::Near(dir, name, kind)),
            None => None,
        })
        .collect();
    // Where the films' files are, by folder and by name, and whose each file is: looked up once, however many
    // extras ask. Nothing is an extra in most libraries, and then none of it is made.
    let (mut spots, mut owner): (HashMap<PathBuf, Vec<(usize, String)>>, HashMap<i64, usize>) = Default::default();
    // The series each episode's file is of: the person can say a file is a series' extra, by any of its episodes.
    let mut of_series: HashMap<i64, usize> = HashMap::new();
    if wanted.iter().any(Option::is_some) {
        for (i, s) in lib.series.iter().enumerate() {
            of_series.extend(s.episodes.iter().flat_map(|e| e.files()).filter_map(|f| file_id(f.id)).map(|id| (id, i)));
        }
        for (i, m) in lib.movies.iter().enumerate() {
            let film = !is_clip(m);
            for f in m.files() {
                owner.extend(file_id(f.id).map(|id| (id, i)));
                if film {
                    spots.entry(dir_of(f.path)).or_default().push((i, stem_of(f.path)));
                }
            }
        }
    }
    // The films with a file in a folder, of that name when one is given, that are no extras themselves.
    let films_at = |wanted: &[Option<Wanted>], dir: &Path, name: &str| -> Vec<usize> {
        let mut at: Vec<usize> = spots.get(dir).into_iter().flatten().filter(|(i, stem)| wanted[*i].is_none() && (name.is_empty() || stem == name)).map(|(i, _)| *i).collect();
        at.dedup();
        at
    };
    // A file whose name ends in such a word after a name that is no film's there ("The Interview" beside "Heat") is
    // no extra: it is a video like any other, and one of the films of its folder.
    let plain: Vec<usize> = (0..wanted.len()).filter(|i| matches!(&wanted[*i], Some(Wanted::Near(dir, name, _)) if !name.is_empty() && films_at(&wanted, dir, name).is_empty())).collect();
    for i in plain {
        wanted[i] = None;
    }
    let mut found: Vec<(usize, Host, &'static str)> = vec![];
    for (i, want) in wanted.iter().enumerate() {
        let host = match want {
            None => continue,
            // The person said which: any video that is no extra itself, or a series (by one of its episodes).
            Some(Wanted::File(id, _)) => owner.get(id).copied().filter(|h| wanted[*h].is_none()).map(Host::Film).or_else(|| of_series.get(id).copied().map(Host::Series)),
            // The film it is named after ("Heat-trailer" beside "Heat"); one that names no film ("trailer", or
            // anything in an "Extras" folder) is of the only film there. Two films to choose from: nobody's.
            Some(Wanted::Near(dir, name, _)) => match films_at(&wanted, dir, name)[..] {
                [one] => Some(Host::Film(one)),
                _ => None,
            },
        };
        if let (Some(host), Some(Wanted::File(_, kind) | Wanted::Near(_, _, kind))) = (host, want) {
            found.push((i, host, kind));
        }
    }
    // Each film (or series) is named before anything moves; then the extras are taken out from the last one back, so
    // the places before it stay where they are.
    let mut extras: HashMap<String, Vec<LibVideo>> = HashMap::new();
    let mut found: Vec<(usize, String, &'static str)> = found
        .into_iter()
        .map(|(i, host, kind)| {
            let name = match host {
                Host::Film(at) => lib.movies[at].id.clone(),
                Host::Series(at) => series_name(&lib.series[at].key),
            };
            (i, name, kind)
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (i, host, kind) in found {
        let mut extra = lib.movies.remove(i);
        extra.extra_kind = Some(kind.to_string());
        extra.shelf = Some("clip".into());
        extras.entry(host).or_default().push(extra);
    }

    let in_order = |mut mine: Vec<LibVideo>| {
        mine.sort_by_key(|x| (EXTRA_KINDS.iter().position(|k| Some(*k) == x.extra_kind.as_deref()), x.title.to_lowercase()));
        mine
    };
    for s in &mut lib.series {
        if let Some(mine) = extras.remove(&series_name(&s.key)) {
            s.extras = in_order(mine);
        }
    }
    for m in &mut lib.movies {
        if let Some(mine) = extras.remove(&m.id) {
            m.extras = in_order(mine);
        }
        let clip = is_clip(m);
        m.shelf = Some(if clip { "clip" } else { "film" }.into());
        if clip {
            let own = file_id(&m.id);
            let web = own.and_then(|id| webs.get(&id));
            m.clip_kind = own.and_then(|id| kinds.get(&id)).filter(|k| KINDS.contains(&k.as_str())).cloned().or_else(|| kind_of(m, web).map(String::from));
        }
    }
    Ok(())
}

/// Whose an extra is: a film (its place among the films) or a series (its place among the series).
enum Host {
    Film(usize),
    Series(usize),
}

/// A series among the films' ids, which all start with "v".
fn series_name(key: &str) -> String {
    format!("series:{key}")
}

enum Wanted {
    /// The person said which film or series: one of its files.
    File(i64, &'static str),
    /// A film in this folder, by this name when it has one.
    Near(PathBuf, String, &'static str),
}

/// The person says what kind of clip files are (which makes them clips), or, with no kind, lets the app say.
pub fn set_kind(conn: &Connection, files: &[i64], kind: Option<&str>) -> Result<(), String> {
    if kind.is_some_and(|k| !KINDS.contains(&k)) {
        return Err("no such kind of clip".into());
    }
    for id in files {
        match kind {
            Some(k) => conn.execute("INSERT INTO overrides(file_id, kind, clip_kind) VALUES (?1, 'clip', ?2) ON CONFLICT(file_id) DO UPDATE SET kind = 'clip', clip_kind = ?2", params![id, k]),
            None => conn.execute("UPDATE overrides SET clip_kind = NULL WHERE file_id = ?1", [id]),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The person says a file is an extra of a film (by one of the film's files) or of a series (by one of its
/// episodes' files), or, with neither, that it is not an extra. `forget` lets the app say again.
pub fn set_extra(conn: &Connection, file: i64, host: Option<i64>) -> Result<(), String> {
    if host == Some(file) {
        return Err("a film is not its own extra".into());
    }
    conn.execute("INSERT OR REPLACE INTO extras(file_id, host) VALUES (?1, ?2)", params![file, host]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn forget_extra(conn: &Connection, file: i64) -> Result<(), String> {
    conn.execute("DELETE FROM extras WHERE file_id = ?1", [file]).map(|_| ()).map_err(|e| e.to_string())
}

/// The page a downloaded video came from, as yt-dlp wrote it: only a web address is one (the import keeps no other,
/// and a database written by anything else is not trusted to).
pub fn page_of(conn: &Connection, file: i64) -> Result<String, String> {
    let url: Option<String> = conn.query_row("SELECT url FROM clip_details WHERE file_id = ?1", [file], |r| r.get(0)).unwrap_or(None);
    url.filter(|u| u.starts_with("https://") || u.starts_with("http://")).ok_or_else(|| "this video has no page online".to_string())
}

/// Opens the page a downloaded video came from in the computer's own browser. The window names the file, never an
/// address: nothing but what yt-dlp wrote for that file can be opened this way.
#[tauri::command]
pub async fn clip_page_open(app: AppHandle, path: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    // In Big Picture the browser would open under the window (the page hides the button).
    if crate::tv::is_on(&app) {
        return Err("Big Picture is on".into());
    }
    let url = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        page_of(&conn, library::video_id(&conn, &path)?)?
    };
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// For the browser bridge (checks without a window): the address `clip_page_open` would open, and nothing is opened,
/// so a check never puts a browser window on the person's desktop.
#[cfg(debug_assertions)]
pub fn clip_page(app: &AppHandle, path: &str) -> Result<String, String> {
    library::ensure_ready(app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    page_of(&conn, library::video_id(&conn, path)?)
}

/// The file to show in its folder: only a video the library holds, by the path the library has for it.
pub fn clip_file(app: &AppHandle, path: &str) -> Result<String, String> {
    library::ensure_ready(app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    library::video_id(&conn, path).map(|_| path.to_string())
}

/// Shows a video's file in its folder, in the computer's own file manager. Only a file of the library is shown:
/// the window names a path, and nothing else on the disk can be opened this way.
#[tauri::command]
pub async fn clip_folder_open(app: AppHandle, path: String) -> Result<(), String> {
    // In Big Picture the folder would open under the window (the page hides the menu's line).
    if crate::tv::is_on(&app) {
        return Err("Big Picture is on".into());
    }
    let file = clip_file(&app, &path)?;
    tauri_plugin_opener::reveal_item_in_dir(file).map_err(|e| e.to_string())
}

/// The kind of clip these files are: "music", "web", "home", "short", or nothing for what the app says.
#[tauri::command]
pub async fn clip_kind_set(app: AppHandle, paths: Vec<String>, kind: Option<String>) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let files = paths.iter().map(|p| library::video_id(&conn, p)).collect::<Result<Vec<_>, String>>()?;
        set_kind(&conn, &files, kind.as_deref())?;
    }
    online_work::restart(&app);
    Ok(())
}

/// Makes a file an extra of the film or series `of` (any of that film's files, any of that series' episodes), or,
/// with none, says it is not an extra.
#[tauri::command]
pub async fn extra_set(app: AppHandle, path: String, of: Option<String>) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let host = of.map(|p| library::video_id(&conn, &p)).transpose()?;
        set_extra(&conn, library::video_id(&conn, &path)?, host)?;
    }
    online_work::restart(&app);
    Ok(())
}

/// Lets the app say again whether a file is an extra.
#[tauri::command]
pub async fn extra_forget(app: AppHandle, path: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        forget_extra(&conn, library::video_id(&conn, &path)?)?;
    }
    online_work::restart(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn lib(conn: &Connection) -> Library {
        library::from_db(conn).unwrap().0
    }
    fn of<'a>(lib: &'a Library, id: &str) -> &'a LibVideo {
        lib.movies.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{id} is on no shelf: {:?}", lib.movies.iter().map(|m| &m.id).collect::<Vec<_>>()))
    }
    /// A video as the pages get it: its shelf and, for a clip, its kind.
    fn shown<'a>(lib: &'a Library, id: &str) -> (&'a str, Option<&'a str>) {
        let m = of(lib, id);
        (m.shelf.as_deref().unwrap(), m.clip_kind.as_deref())
    }

    /// Videos of every sort the rule tells apart. Lengths in minutes.
    fn videos() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\V', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\V\\Heat (1995).mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\V\\Holiday.mp4', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\V\\La Jetee (1962).mkv', 1, 1, 'video', 1, 1), (4, 1, 'D:\\V\\Unread.mkv', 1, 1, 'video', 1, 1),
               (5, 1, 'D:\\V\\Web\\Talk [a1].mp4', 1, 1, 'video', 1, 1), (6, 1, 'D:\\V\\Web\\Song [b2].mp4', 1, 1, 'video', 1, 1),
               (7, 1, 'D:\\V\\Web\\Live set [c3].mp4', 1, 1, 'video', 1, 1), (8, 1, 'D:\\V\\Phone\\VID_0001.mp4', 1, 1, 'video', 1, 1),
               (9, 1, 'D:\\V\\Phone\\VID_0002.mp4', 1, 1, 'video', 1, 1), (10, 1, 'D:\\V\\Long evening.mkv', 1, 1, 'video', 1, 1),
               (11, 1, 'D:\\V\\Meshes (1943).mkv', 1, 1, 'video', 1, 1), (12, 1, 'D:\\V\\Web\\Unreadable [d4].mp4', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, width, height, duration_ms) VALUES
               (1, 'movie', 'Heat', 1920, 1080, 170 * 60000), (2, 'movie', 'Holiday', 1920, 1080, 5 * 60000),
               (3, 'movie', 'La Jetee', 1920, 1080, 28 * 60000), (4, 'movie', 'Unread', NULL, NULL, NULL),
               (5, 'movie', 'Talk', 1920, 1080, 45 * 60000), (6, 'movie', 'Song', 1920, 1080, 4 * 60000),
               (7, 'movie', 'Live set', 1920, 1080, 62 * 60000), (8, 'movie', 'VID_0001', 1080, 1920, 40000),
               (9, 'movie', 'VID_0002', 1080, 1920, 10 * 60000), (10, 'movie', 'Long evening', 1920, 1080, 95 * 60000),
               (11, 'movie', 'Meshes', 1440, 1080, 14 * 60000), (12, 'movie', 'Unreadable', 1920, 1080, 3 * 60000);
             -- TMDB knows Heat; yt-dlp wrote of four videos, of the last one nothing that could be read
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (1, 'tmdb', 'tmdb:949', 'Heat', 1);
             INSERT INTO clip_details(file_id, channel, uploaded, url, site, artist, track, categories) VALUES
               (5, 'Slow Talks', '2024-03-09', 'https://example.org/watch?v=a1', 'Youtube', NULL, NULL, 'Education'),
               (6, 'Some Band', '2019-11-02', 'https://example.org/watch?v=b2', 'Youtube', 'Some Band', 'Song', NULL),
               (7, 'Venue', NULL, NULL, 'Vimeo', NULL, NULL, 'Entertainment, Music'),
               (12, NULL, NULL, NULL, NULL, NULL, NULL, NULL);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn one_rule_says_what_a_clip_is_and_what_is_asked_about_online() {
        let conn = videos();
        let l = lib(&conn);
        let table: Vec<(&str, &str, bool, &str)> = vec![
            ("v1", "film", true, "a film TMDB knows"),
            ("v2", "clip", false, "short, no year in its name"),
            ("v3", "film", true, "longer than twenty minutes"),
            ("v4", "film", true, "a length that is not known is no reason to call it a clip"),
            ("v5", "clip", false, "yt-dlp downloaded it, however long it is"),
            ("v10", "film", true, "long, nothing known of it"),
            ("v11", "clip", true, "short with a year: a clip until TMDB knows it, so it is asked about"),
            ("v12", "clip", false, "yt-dlp's file is beside it, though nothing could be read of it"),
        ];
        for (id, shelf, asked, why) in table {
            let m = of(&l, id);
            assert_eq!((m.shelf.as_deref(), looked_up(m)), (Some(shelf), asked), "{id}: {why}");
        }
        // The short film with a year, once TMDB knows it, is a film
        conn.execute("INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (11, 'tmdb', 'tmdb:27040', 'Meshes of the Afternoon', 1)", []).unwrap();
        assert_eq!(shown(&lib(&conn), "v11"), ("film", None));
        // What the person says is over all of it: the long one a clip (never asked about), the holiday video a film
        conn.execute_batch("INSERT INTO overrides(file_id, kind) VALUES (10, 'clip'), (2, 'movie'), (5, 'movie')").unwrap();
        let l = lib(&conn);
        assert_eq!((shown(&l, "v10"), looked_up(of(&l, "v10"))), (("clip", None), false));
        assert_eq!((shown(&l, "v2"), looked_up(of(&l, "v2"))), (("film", None), true));
        assert_eq!((shown(&l, "v5"), looked_up(of(&l, "v5"))), (("film", None), true), "a downloaded film the person calls one");
    }

    #[test]
    fn an_upright_video_is_a_clip_however_long_it_is() {
        let conn = videos();
        conn.execute("UPDATE videos SET width = 1080, height = 1920 WHERE file_id IN (1, 3, 10)", []).unwrap();
        let l = lib(&conn);
        assert_eq!((shown(&l, "v10"), looked_up(of(&l, "v10"))), (("clip", None), false), "filmed upright, an hour and a half: a clip, and TMDB is not asked");
        assert_eq!((shown(&l, "v3"), looked_up(of(&l, "v3"))), (("clip", None), true), "upright with a year: a clip until TMDB knows it");
        assert_eq!(shown(&l, "v1"), ("film", None), "a film TMDB knows stays a film, whatever its shape");
        // What the person says is over it
        conn.execute_batch("INSERT INTO overrides(file_id, kind) VALUES (10, 'movie')").unwrap();
        assert_eq!(shown(&lib(&conn), "v10"), ("film", None));
    }

    #[test]
    fn a_clip_has_a_kind_when_the_app_is_sure_and_the_persons_is_over_it() {
        let conn = videos();
        let l = lib(&conn);
        assert_eq!(shown(&l, "v5"), ("clip", Some("web")));
        assert_eq!(shown(&l, "v6"), ("clip", Some("music")), "the site names an artist and a song");
        assert_eq!(shown(&l, "v7"), ("clip", Some("music")), "the site files it under Music");
        assert_eq!(shown(&l, "v12"), ("clip", Some("web")));
        assert_eq!(shown(&l, "v8"), ("clip", Some("short")), "upright, under three minutes");
        assert_eq!(shown(&l, "v9"), ("clip", None), "upright, but ten minutes long");
        assert_eq!(shown(&l, "v2"), ("clip", None), "a home video is only what the person calls one");
        assert_eq!(shown(&l, "v1"), ("film", None));
        // What yt-dlp wrote goes with the video
        let talk = of(&l, "v5");
        assert_eq!((talk.channel.as_deref(), talk.uploaded.as_deref(), talk.url.as_deref(), talk.artist.as_deref()), (Some("Slow Talks"), Some("2024-03-09"), Some("https://example.org/watch?v=a1"), None));
        assert_eq!(of(&l, "v6").artist.as_deref(), Some("Some Band"));

        // The person's kind, for several at once; it makes a film a clip too
        set_kind(&conn, &[2, 5, 1], Some("home")).unwrap();
        let l = lib(&conn);
        assert_eq!((shown(&l, "v2"), shown(&l, "v5"), shown(&l, "v1")), (("clip", Some("home")), ("clip", Some("home")), ("clip", Some("home"))));
        assert!(!looked_up(of(&l, "v1")));
        // "Not said": the app says again; what was made a clip stays one
        set_kind(&conn, &[2, 5, 1], None).unwrap();
        let l = lib(&conn);
        assert_eq!((shown(&l, "v2"), shown(&l, "v5"), shown(&l, "v1")), (("clip", None), ("clip", Some("web")), ("clip", None)));
        assert!(set_kind(&conn, &[2], Some("trailer")).is_err());
        // A kind written by something else is not shown
        conn.execute("UPDATE overrides SET clip_kind = 'podcast' WHERE file_id = 2", []).unwrap();
        assert_eq!(shown(&lib(&conn), "v2"), ("clip", None));
    }

    /// Films with what people keep beside them. Lengths in minutes.
    fn films() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\Heat (1995)\\Heat (1995).mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Heat (1995)\\Heat (1995)-trailer.mp4', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\F\\Heat (1995)\\Extras\\Making of.mkv', 1, 1, 'video', 1, 1), (4, 1, 'D:\\F\\Heat (1995)\\Featurettes\\The cast.mkv', 1, 1, 'video', 1, 1),
               (5, 1, 'D:\\F\\Heat (1995)\\Sample\\heat-sample.mkv', 1, 1, 'video', 1, 1),
               (6, 1, 'D:\\F\\Loose\\Alien (1979).mkv', 1, 1, 'video', 1, 1), (7, 1, 'D:\\F\\Loose\\Brazil (1985).mkv', 1, 1, 'video', 1, 1),
               (8, 1, 'D:\\F\\Loose\\Alien (1979)-trailer.mp4', 1, 1, 'video', 1, 1), (9, 1, 'D:\\F\\Loose\\trailer.mp4', 1, 1, 'video', 1, 1),
               (10, 1, 'D:\\F\\Loose\\Extras\\A talk.mkv', 1, 1, 'video', 1, 1), (11, 1, 'D:\\F\\Pair\\The Interview.mkv', 1, 1, 'video', 1, 1),
               (12, 1, 'D:\\F\\Pair\\Stalker (1979).mkv', 1, 1, 'video', 1, 1), (13, 1, 'D:\\F\\Pair\\Deleted Scenes\\The lake.mp4', 1, 1, 'video', 1, 1),
               (14, 1, 'D:\\F\\Tiny\\Tiny.mkv', 1, 1, 'video', 1, 1), (15, 1, 'D:\\F\\Tiny\\Tiny-trailer.mkv', 1, 1, 'video', 1, 1),
               (16, 1, 'D:\\F\\Solo\\Mirror (1975).mkv', 1, 1, 'video', 1, 1), (17, 1, 'D:\\F\\Solo\\behindthescenes.mp4', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, duration_ms) VALUES
               (1, 'movie', 'Heat', 170 * 60000), (2, 'movie', 'Heat', 2 * 60000), (3, 'movie', 'Making of', 30 * 60000), (4, 'movie', 'The cast', 8 * 60000),
               (5, 'movie', 'heat', 60000), (6, 'movie', 'Alien', 117 * 60000), (7, 'movie', 'Brazil', 142 * 60000), (8, 'movie', 'Alien', 2 * 60000),
               (9, 'movie', 'trailer', 2 * 60000), (10, 'movie', 'A talk', 25 * 60000), (11, 'movie', 'The Interview', 112 * 60000),
               (12, 'movie', 'Stalker', 161 * 60000), (13, 'movie', 'The lake', 4 * 60000), (14, 'movie', 'Tiny', 5 * 60000), (15, 'movie', 'Tiny', 60000),
               (16, 'movie', 'Mirror', 107 * 60000), (17, 'movie', 'behindthescenes', 12 * 60000);",
        )
        .unwrap();
        conn
    }
    /// A film's extras as its page lists them: each file with what it is.
    fn extras(lib: &Library, id: &str) -> Vec<(String, String)> {
        of(lib, id).extras.iter().map(|x| (x.id.clone(), x.extra_kind.clone().unwrap())).collect()
    }
    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }
    fn on_shelves(lib: &Library) -> Vec<&str> {
        let mut ids: Vec<&str> = lib.movies.iter().map(|m| m.id.as_str()).collect();
        ids.sort_by_key(|id| id[1..].parse::<u32>().unwrap());
        ids
    }

    #[test]
    fn an_extra_finds_its_one_film_by_its_name_or_its_folder() {
        let conn = films();
        let l = lib(&conn);
        // By its name beside the film, and from the folders people keep extras in; the sample last
        assert_eq!(extras(&l, "v1"), pairs(&[("v2", "trailer"), ("v4", "featurette"), ("v3", "other"), ("v5", "sample")]));
        // In a folder of several films: the one it is named after
        assert_eq!(extras(&l, "v6"), pairs(&[("v8", "trailer")]));
        assert!(of(&l, "v7").extras.is_empty());
        // One film in the folder: what is named only for what it is, and what its folders of extras hold
        assert_eq!(extras(&l, "v16"), pairs(&[("v17", "behind")]));
        // Two candidate films and no name ("trailer.mp4", "Extras/A talk.mkv", "Deleted Scenes/The lake.mp4"):
        // nobody's, they stay on the shelves. "The Interview" is a film: what comes before the word is no film's
        // name. And nothing is an extra of a clip ("Tiny" is five minutes long).
        assert_eq!(on_shelves(&l), ["v1", "v6", "v7", "v9", "v10", "v11", "v12", "v13", "v14", "v15", "v16"]);
        assert_eq!((shown(&l, "v9"), shown(&l, "v11"), shown(&l, "v13")), (("clip", None), ("film", None), ("clip", None)));
        assert!(l.movies.iter().all(|m| m.extra_kind.is_none()), "what is on a shelf is no extra");
        // An extra is a clip to play, with its own name; it is not asked about online (only the shelves' videos are)
        let trailer = &of(&l, "v1").extras[0];
        assert_eq!((trailer.shelf.as_deref(), trailer.path.as_str()), (Some("clip"), r"D:\F\Heat (1995)\Heat (1995)-trailer.mp4"));
    }

    #[test]
    fn only_a_file_nothing_else_speaks_for_is_an_extra_by_its_name() {
        let conn = films();
        // TMDB knows the featurette as a film of its own; the person called the making-of a film; yt-dlp downloaded
        // the sample; the trailer and the film were put together as one title's copies by the person
        conn.execute_batch(
            "INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (4, 'tmdb', 'tmdb:77', 'The Cast', 1);
             INSERT INTO overrides(file_id, kind) VALUES (3, 'movie'), (13, 'clip');
             INSERT INTO clip_details(file_id, channel) VALUES (5, 'Someone');",
        )
        .unwrap();
        crate::versions::join(&conn, &[6], &[8]).unwrap();
        let l = lib(&conn);
        assert_eq!(extras(&l, "v1"), pairs(&[("v2", "trailer")]));
        assert_eq!((shown(&l, "v4"), shown(&l, "v3"), shown(&l, "v5")), (("film", None), ("film", None), ("clip", Some("web"))));
        let alien = l.movies.iter().find(|m| m.title == "Alien").unwrap();
        assert_eq!((alien.versions.len(), alien.extras.len()), (2, 0));
        // Its film gone from the library: the trailer is a clip again
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(shown(&lib(&conn), "v2"), ("clip", None));
    }

    #[test]
    fn the_person_says_what_is_an_extra_and_of_which_film() {
        let conn = films();
        // "trailer.mp4" among two films is Brazil's, by the person; so is a file with a plain name
        set_extra(&conn, 9, Some(7)).unwrap();
        set_extra(&conn, 11, Some(7)).unwrap();
        let l = lib(&conn);
        assert_eq!(extras(&l, "v7"), pairs(&[("v9", "trailer"), ("v11", "interview")]));
        // Of a film in several files: any of its files names it
        crate::versions::join(&conn, &[12], &[16]).unwrap();
        set_extra(&conn, 10, Some(16)).unwrap();
        let l = lib(&conn);
        let film = l.movies.iter().find(|m| m.versions.len() == 2).unwrap();
        assert!(film.extras.iter().any(|x| x.id == "v10"), "{:?}", extras(&l, &film.id));
        // "Not an extra": Heat's trailer is on the Clips shelf, whatever its name says
        set_extra(&conn, 2, None).unwrap();
        let l = lib(&conn);
        assert_eq!((shown(&l, "v2"), extras(&l, "v1").len()), (("clip", None), 3));
        // Forgotten: the app says again
        forget_extra(&conn, 2).unwrap();
        forget_extra(&conn, 9).unwrap();
        let l = lib(&conn);
        assert_eq!((extras(&l, "v1").len(), shown(&l, "v9")), (4, ("clip", None)));
        assert!(set_extra(&conn, 7, Some(7)).is_err(), "a film is not its own extra");
        // The film it was said to be of is gone: so is what was said
        conn.execute("DELETE FROM files WHERE id = 7", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM extras WHERE file_id = 11", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(shown(&lib(&conn), "v11"), ("film", None));
    }

    #[test]
    fn the_person_says_a_file_is_an_extra_of_a_series() {
        let conn = films();
        conn.execute_batch(
            "INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (20, 1, 'D:\\F\\Dark\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1), (21, 1, 'D:\\F\\Dark\\Dark.S01E02.mkv', 1, 1, 'video', 1, 1),
               (22, 1, 'D:\\F\\More\\Dark - making of.mkv', 1, 1, 'video', 1, 1), (23, 1, 'D:\\F\\Dark\\Trailer.mp4', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, season, episode, duration_ms) VALUES
               (20, 'episode', 'Dark', 1, 1, 50 * 60000), (21, 'episode', 'Dark', 1, 2, 50 * 60000),
               (22, 'movie', 'Dark - making of', NULL, NULL, 20 * 60000), (23, 'movie', 'Trailer', NULL, NULL, 2 * 60000);",
        )
        .unwrap();
        let dark = |l: &Library| l.series.iter().find(|s| s.title == "Dark").unwrap().extras.iter().map(|x| (x.id.clone(), x.extra_kind.clone().unwrap())).collect::<Vec<_>>();
        // Nothing is a series' extra by its name alone: the person says it, by any of the series' episodes. (A plain
        // video inside the series' own folder is taken for an episode; the Type tab makes it a clip first.)
        assert!(dark(&lib(&conn)).is_empty());
        set_extra(&conn, 22, Some(21)).unwrap();
        set_extra(&conn, 23, Some(20)).unwrap();
        let l = lib(&conn);
        assert_eq!(dark(&l), pairs(&[("v23", "trailer"), ("v22", "other")]));
        // They are on no shelf, and are played as clips; the films' own extras are as they were
        assert!(l.movies.iter().all(|m| m.id != "v22" && m.id != "v23"));
        let s = l.series.iter().find(|s| s.title == "Dark").unwrap();
        assert_eq!((s.episodes.len(), s.extras[0].shelf.as_deref()), (2, Some("clip")));
        assert_eq!(extras(&l, "v1").len(), 4);
        // "Not an extra", and the series gone: so is what was said
        set_extra(&conn, 23, None).unwrap();
        assert_eq!(dark(&lib(&conn)), pairs(&[("v22", "other")]));
        conn.execute("DELETE FROM files WHERE id IN (20, 21)", []).unwrap();
        assert!(lib(&conn).movies.iter().any(|m| m.id == "v22"));
    }

    #[test]
    fn only_the_page_yt_dlp_wrote_for_a_video_can_be_opened() {
        let conn = videos();
        assert_eq!(page_of(&conn, 5).unwrap(), "https://example.org/watch?v=a1");
        // A download with no address, a video that is no download, a file that is not there
        for file in [7, 12, 1, 99] {
            assert!(page_of(&conn, file).is_err(), "file {file}");
        }
        // Whatever else got into the database is not handed to the system to open
        for odd in ["file:///C:/Windows/System32/calc.exe", "C:\\Windows\\System32\\calc.exe", "javascript:alert(1)", " https://example.org", "ms-settings:"] {
            conn.execute("UPDATE clip_details SET url = ?1 WHERE file_id = 5", [odd]).unwrap();
            assert!(page_of(&conn, 5).is_err(), "{odd}");
        }
        conn.execute("UPDATE clip_details SET url = 'http://example.org/v' WHERE file_id = 5", []).unwrap();
        assert_eq!(page_of(&conn, 5).unwrap(), "http://example.org/v");
    }
}
