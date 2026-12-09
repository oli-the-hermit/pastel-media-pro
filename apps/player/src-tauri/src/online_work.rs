//! Looking titles up, behind everything else, and the commands Settings → Online and a title page use.
//!
//! Nothing happens until a TMDB key was saved (that switches lookups on for every library folder; each folder has
//! its own switch after that). The worker has a database connection of its own, so the pages are never kept
//! waiting for an answer from the internet. `lookup.rs` decides what a file is and what is kept.

use crate::db::Db;
use crate::library::{self, Library};
use crate::lookup::{self, Ctx, Kept, Target};
use crate::numbering::File;
use crate::online::{self, Failure, Http};
use crate::search::{self, Found};
use crate::tmdb::{Kind, Omdb, Tmdb};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const ANNOUNCE_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
enum Job {
    Movie { file_id: i64, name: String, year: Option<u16> },
    Show { key: String, name: String, year: Option<u16>, episodes: Vec<File> },
}

impl Job {
    fn id(&self) -> String {
        match self {
            Job::Movie { file_id, .. } => format!("movie:{file_id}"),
            Job::Show { key, .. } => format!("show:{key}"),
        }
    }

    /// What is asked once a session: a series with an episode more is asked again.
    fn once(&self) -> String {
        match self {
            Job::Movie { .. } => self.id(),
            Job::Show { episodes, .. } => format!("{}:{}", self.id(), episodes.iter().map(|e| e.id).max().unwrap_or(0)),
        }
    }
}

#[derive(Default)]
pub struct Lookups {
    queue: Mutex<VecDeque<Job>>,
    known: Mutex<HashSet<String>>,
    wake: Condvar,
    started: AtomicBool,
    /// Why lookups stopped, when they did: the key was refused, there is no connection, TMDB has a fault.
    trouble: Mutex<Option<String>>,
    /// Counts the times everything was started over: a worker that rests wakes up, and lets go of what it held.
    round: AtomicU64,
}

fn file_id(video_id: &str) -> Option<i64> {
    video_id.strip_prefix('v')?.parse().ok()
}

/// Whether lookups are on at all: a key was saved and not taken away since.
fn switched_on(conn: &Connection) -> bool {
    online::setting(conn, "tmdb_on").as_deref() == Some("1")
}

/// The titles of a library to ask about, in the folders that allow it: those not asked yet, those that got no
/// answer, matched ones that are to be asked again (`lookup::ask_again`), and matched series with new episodes.
fn pending(conn: &Connection, lib: &Library) -> Vec<Job> {
    let asked: HashMap<(String, String), (String, i64, bool, Option<i64>)> = conn
        .prepare("SELECT kind, key, state, tried_at, external_id IS NOT NULL, refresh_at FROM lookups")
        .and_then(|mut st| st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    let now = crate::db::now();
    // A file added on its own belongs to no folder: it follows the main switch. With each, when it was added.
    let allowed: HashMap<i64, i64> = conn
        .prepare("SELECT f.id, f.added_at FROM files f LEFT JOIN places p ON p.id = f.place_id WHERE f.kind = 'video' AND COALESCE(p.tmdb_enabled, 1) = 1")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    // Whether it is asked at all, and whether only to bring it up to date: those wait behind the rest.
    let open = |kind: &str, key: &str, newest: i64| match asked.get(&(kind.to_string(), key.to_string())) {
        None => Some(false),
        Some((state, tried_at, has_id, refresh_at)) => match state.as_str() {
            "failed" => Some(false),
            "matched" | "chosen" if *has_id && (*tried_at == 0 || newest >= *tried_at) => Some(false),
            // Matched before more was kept of a title (no date at all): once, last of all.
            "matched" | "chosen" if *has_id && refresh_at.is_none_or(|at| at <= now) => Some(true),
            _ => None,
        },
    };
    let (mut jobs, mut later) = (vec![], vec![]);
    for m in lib.movies.iter().filter(|m| !m.missing) {
        let Some(id) = file_id(&m.id) else { continue };
        if !allowed.contains_key(&id) || !crate::clips::looked_up(m) {
            continue;
        }
        // Asked by what it was called before the person's own edits: those change what is shown, not what it is.
        let (name, year) = crate::edits::said(lib, &crate::edits::film_key(m), &m.title, m.year);
        if let Some(only_refresh) = open("movie", &id.to_string(), -1) {
            if only_refresh { &mut later } else { &mut jobs }.push(Job::Movie { file_id: id, name: name.clone(), year });
        }
        // The film's other files: each has a lookup of its own.
        for v in m.files().iter().filter(|v| v.id != m.id && !v.missing) {
            let Some(id) = file_id(v.id).filter(|id| allowed.contains_key(id)) else { continue };
            if open("movie", &id.to_string(), -1).is_some() {
                later.push(Job::Movie { file_id: id, name: name.clone(), year });
            }
        }
    }
    for s in &lib.series {
        let episodes: Vec<File> = s.episodes.iter().filter(|e| !e.missing).filter_map(library::episode_file).filter(|e| allowed.contains_key(&e.id)).collect();
        let newest = episodes.iter().filter_map(|e| allowed.get(&e.id)).max().copied().unwrap_or(-1);
        if episodes.is_empty() {
            continue;
        }
        if let Some(only_refresh) = open("show", &s.key, newest) {
            let (name, year) = crate::edits::said(lib, &crate::edits::series_key(s), &s.title, s.year);
            if only_refresh { &mut later } else { &mut jobs }.push(Job::Show { key: s.key.clone(), name, year, episodes });
        }
    }
    jobs.extend(later);
    jobs
}

/// Called with each library the pages are given: what was not asked about yet is queued.
pub fn after_library(app: &AppHandle, lib: &Library) {
    let jobs = {
        let db = app.state::<Db>();
        let Ok(conn) = db.conn() else { return };
        if !switched_on(&conn) {
            return;
        }
        lookup::ask_lost_again(&conn);
        lookup::ask_unfound_again(&conn);
        crate::people::fill(&conn);
        pending(&conn, lib)
    };
    if jobs.is_empty() || online::key("tmdb").is_none() {
        return;
    }
    let state = app.state::<Lookups>();
    {
        let mut known = state.known.lock().unwrap();
        let mut queue = state.queue.lock().unwrap();
        for job in jobs {
            if known.insert(job.once()) {
                queue.push_back(job);
            }
        }
    }
    if !state.started.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::Builder::new().name("lookups".into()).spawn(move || worker(app)).ok();
    }
    state.wake.notify_one();
}

fn images_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("images");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn announce(app: &AppHandle) {
    library::forget_library(app);
    let _ = app.emit("library://changed", ());
}

/// TMDB's terms: nothing of theirs is kept longer than six months. Checked once the library is first opened, whether
/// lookups are on or not (data kept while they were on must still go), and once a day after while the app is open.
pub fn keep_terms(app: &AppHandle) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new().name("tmdb-terms".into()).spawn(move || {
        let mut last = i64::MIN;
        loop {
            let now = crate::db::now();
            if now.saturating_sub(last) >= lookup::DAY {
                if let Ok(conn) = app.state::<Db>().another() {
                    last = now;
                    if enforce_terms(&conn, &images_dir(&app), now) > 0 {
                        crate::art::forget(&app);
                        announce(&app);
                    }
                }
            }
            // Wall-clock time is checked often: a computer that slept through the day still counts it.
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

/// One check of TMDB's terms: pictures kept before they were dated are dated, what is too old goes, and the
/// pictures nothing shows any more leave the disk. How many rows went or changed.
pub(crate) fn enforce_terms(conn: &Connection, cache: &Path, now: i64) -> usize {
    lookup::date_pictures(conn, cache);
    let gone = lookup::purge(conn, cache, now);
    if gone > 0 {
        crate::cache::sweep(conn, cache);
    }
    gone
}

/// Everything waiting is dropped and may be asked again (a key, a language or a folder's switch changed).
pub fn start_over(app: &AppHandle) {
    let state = app.state::<Lookups>();
    state.round.fetch_add(1, Ordering::SeqCst);
    state.queue.lock().unwrap().clear();
    state.known.lock().unwrap().clear();
    *state.trouble.lock().unwrap() = None;
    state.wake.notify_all();
}

/// After a change in Settings: the pages are told, and the library is read here too, so lookups start at once and
/// not only when a page that shows the library is opened.
pub fn restart(app: &AppHandle) {
    start_over(app);
    announce(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = library::library_get(app).await;
    });
}

/// What a worker does after a lookup (the films', the albums' and the covers' alike).
#[derive(Debug, PartialEq)]
pub(crate) enum Then {
    /// On to the next one.
    Go,
    /// The key was refused: everything stops.
    Stop,
    /// This one can't be had now: the next one, after a rest.
    Leave(Duration),
    /// Nothing can be had now: the same one again, after a rest.
    Again(Duration),
}

/// `misses`: how many in a row got no answer. The rests grow, so a computer that is offline for the evening is not
/// asking all the while, and lookups go on by themselves when the connection is back.
pub(crate) fn then<T>(outcome: &Result<T, Failure>, misses: &mut u32) -> Then {
    let rest = |misses: u32| Duration::from_secs([0, 5, 15, 60, 300][misses.min(4) as usize]);
    match outcome {
        // An answer, even "no such title"
        Ok(_) | Err(Failure::NotFound) => {
            *misses = 0;
            if outcome.is_ok() {
                Then::Go
            } else {
                Then::Leave(Duration::ZERO)
            }
        }
        Err(Failure::Unauthorized) => Then::Stop,
        Err(Failure::Offline) => {
            *misses += 1;
            Then::Again(rest(*misses))
        }
        Err(Failure::Busy(_) | Failure::Limit) => {
            *misses += 1;
            let said = match outcome {
                Err(Failure::Busy(Some(s))) => Duration::from_secs((*s).clamp(1, 600)),
                _ => Duration::from_secs(3),
            };
            Then::Again(if *misses < 3 { said } else { said.max(rest(*misses)) })
        }
        Err(Failure::Server(_) | Failure::Other(_)) => {
            *misses += 1;
            Then::Leave(if *misses < 3 { Duration::ZERO } else { Duration::from_secs(60) })
        }
    }
}

/// What Settings says after so many misses.
pub(crate) fn trouble_of<T>(outcome: &Result<T, Failure>, misses: u32) -> Option<&'static str> {
    match outcome {
        Err(Failure::Unauthorized) => Some("key"),
        Err(Failure::Offline) if misses >= 2 => Some("offline"),
        Err(_) if misses >= 3 => Some("service"),
        _ => None,
    }
}

/// Waits, unless everything is started over meanwhile (`round` is counted on, and `wake` told).
pub(crate) fn rest<J>(queue: &Mutex<VecDeque<J>>, wake: &Condvar, round: &AtomicU64, at: u64, how_long: Duration) {
    let until = Instant::now() + how_long;
    let mut queue = queue.lock().unwrap();
    while round.load(Ordering::SeqCst) == at {
        let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return };
        queue = wake.wait_timeout(queue, left).unwrap().0;
    }
}

fn run(ctx: &Ctx, job: &Job) -> Result<Kept, Failure> {
    match job {
        Job::Movie { file_id, name, year } => lookup::movie(ctx, *file_id, name, *year),
        Job::Show { key, name, year, episodes } => lookup::show(ctx, key, name, *year, episodes),
    }
}

fn worker(app: AppHandle) {
    let state = app.state::<Lookups>();
    let cache = images_dir(&app);
    let http = Http::new();
    let mut conn: Option<Connection> = app.state::<Db>().another().ok();
    let mut omdb: Option<Omdb> = None;
    let (mut found, mut misses, mut announced) = (0usize, 0u32, Instant::now());
    loop {
        let (job, round) = {
            let mut queue = state.queue.lock().unwrap();
            loop {
                if let Some(next) = queue.pop_front() {
                    break (next, state.round.load(Ordering::SeqCst));
                }
                if found > 0 {
                    drop(queue);
                    announce(&app);
                    (found, announced) = (0, Instant::now());
                    queue = state.queue.lock().unwrap();
                    continue;
                }
                queue = state.wake.wait(queue).unwrap();
            }
        };
        if conn.is_none() {
            conn = app.state::<Db>().another().ok();
        }
        let (Some(db), Some(key)) = (conn.as_ref(), online::key("tmdb")) else {
            state.queue.lock().unwrap().clear();
            continue;
        };
        // OMDb is kept between titles: it remembers that a day's lookups are used up.
        let omdb_key = online::key("omdb");
        if omdb.as_ref().map(|o| &o.key) != omdb_key.as_ref() {
            omdb = omdb_key.map(Omdb::new);
        }
        let tmdb = Tmdb::new(&http, key, online::language(db));
        let ctx = Ctx { conn: db, cache: &cache, http: &http, tmdb: &tmdb, omdb: omdb.as_ref() };
        let began = Instant::now();
        let outcome = run(&ctx, &job);
        dev_span!("online", if matches!(job, Job::Movie { .. }) { "TMDB film" } else { "TMDB series" }, began, None);
        #[cfg(debug_assertions)]
        if let Err(e) = &outcome {
            dev_log!(Warn, "online", "TMDB lookup of {}: {e:?}", job.id());
        }
        found += matches!(outcome, Ok(Kept::Whole | Kept::Partly)) as usize;
        let next = then(&outcome, &mut misses);
        let current = || state.round.load(Ordering::SeqCst) == round;
        if misses == 0 && next == Then::Go {
            *state.trouble.lock().unwrap() = None;
        } else if let Some(trouble) = trouble_of(&outcome, misses).filter(|_| current()) {
            *state.trouble.lock().unwrap() = Some(trouble.into());
        }
        let wait = match next {
            Then::Go => Duration::ZERO,
            Then::Stop => {
                state.queue.lock().unwrap().clear();
                state.known.lock().unwrap().clear();
                Duration::ZERO
            }
            Then::Leave(wait) => {
                // No answer for this one: tried again another time. A title that was matched before keeps what it has.
                let (kind, key) = match &job {
                    Job::Movie { file_id, .. } => ("movie", file_id.to_string()),
                    Job::Show { key, .. } => ("show", key.clone()),
                };
                let _ = db.execute(
                    "INSERT INTO lookups(kind, key, state, tried_at) VALUES (?1, ?2, 'failed', ?3)
                     ON CONFLICT(kind, key) DO UPDATE SET tried_at = excluded.tried_at WHERE lookups.state = 'failed'",
                    params![kind, key, crate::db::now()],
                );
                wait
            }
            Then::Again(wait) => {
                let mut queue = state.queue.lock().unwrap();
                if current() {
                    queue.push_front(job);
                }
                wait
            }
        };
        if !wait.is_zero() {
            if found > 0 {
                announce(&app);
                (found, announced) = (0, Instant::now());
            }
            rest(&state.queue, &state.wake, &state.round, round, wait);
        }
        if found > 0 && announced.elapsed() > ANNOUNCE_EVERY {
            announce(&app);
            (found, announced) = (0, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Commands

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlaceSwitch {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// A key is saved (the key itself never leaves the keychain).
    pub tmdb_key: bool,
    pub omdb_key: bool,
    pub language: String,
    pub places: Vec<PlaceSwitch>,
    pub matched: u64,
    pub unmatched: u64,
    /// How many want a person's look (`look.rs`).
    pub look: u64,
    pub waiting: u64,
    /// "key" (the key was refused), "offline" or "service" (TMDB has a fault), when lookups stopped.
    pub trouble: Option<String>,
    /// Covers of albums that have none are looked for at MusicBrainz (no key needed).
    pub album_covers: bool,
    /// Albums looked up at MusicBrainz (`music_work.rs`).
    pub music: crate::music_work::Status,
}

pub(crate) fn status(app: &AppHandle) -> Result<Status, String> {
    let db = app.state::<Db>();
    let conn = db.conn()?;
    // Without what is hidden: a number must not say that something is not shown.
    let hidden = crate::privacy::hidden(app, &conn);
    let count = |state: &str| {
        if hidden.is_empty() {
            return conn.query_row("SELECT count(*) FROM lookups WHERE state IN (SELECT value FROM json_each(?1))", [state], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
        }
        let rows: Vec<(String, String)> = conn
            .prepare("SELECT kind, key FROM lookups WHERE state IN (SELECT value FROM json_each(?1))")
            .and_then(|mut st| st.query_map([state], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        rows.iter().filter(|(kind, key)| if kind == "movie" { !key.parse().is_ok_and(|id| hidden.file(id)) } else { !hidden.series.contains(key) }).count() as u64
    };
    let places = conn
        .prepare("SELECT id, path, tmdb_enabled FROM places ORDER BY id")
        .and_then(|mut st| {
            st.query_map([], |r| Ok(PlaceSwitch { id: r.get(0)?, path: library::shown(std::path::Path::new(&r.get::<_, String>(1)?)), enabled: r.get(2)? })).map(|m| m.flatten().collect())
        })
        .unwrap_or_default();
    let lookups = app.state::<Lookups>();
    let waiting = lookups.queue.lock().unwrap().len() as u64;
    let trouble = lookups.trouble.lock().unwrap().clone();
    Ok(Status {
        tmdb_key: switched_on(&conn) && online::key("tmdb").is_some(),
        omdb_key: online::key("omdb").is_some(),
        language: online::language(&conn),
        places,
        matched: count(r#"["matched","chosen"]"#),
        unmatched: count(r#"["none"]"#),
        look: crate::look::count_but(&conn, &hidden),
        waiting,
        trouble,
        album_covers: online::setting(&conn, crate::musicbrainz::SETTING).as_deref() == Some("1"),
        music: crate::music_work::status(app, &conn),
    })
}

/// Settings → Online: what is switched on, and how far the lookups are.
#[tauri::command]
pub async fn online_status(app: AppHandle) -> Result<Status, String> {
    library::ensure_ready(&app)?;
    status(&app)
}

/// Saves a key after the service accepted it (`key` given), or takes it away (`None`). Saving TMDB's switches
/// lookups on for every library folder; taking it away switches them off. What was found stays.
#[tauri::command]
pub async fn online_set_key(app: AppHandle, service: String, key: Option<String>) -> Result<Status, String> {
    library::ensure_ready(&app)?;
    let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    if let Some(k) = &key {
        let http = Http::new();
        let checked = match service.as_str() {
            "tmdb" => Tmdb::new(&http, k.clone(), "en-US".into()).check(),
            // A film OMDb is sure to have
            "omdb" => Omdb::new(k.clone()).rating(&http, "tt0133093").map(|_| ()),
            _ => return Err("no such service".into()),
        };
        match checked {
            // A key whose lookups for today are used up is a good key.
            Ok(()) | Err(Failure::Limit) => {}
            Err(Failure::Unauthorized) => return Err("key-refused".into()),
            Err(e) => return Err(format!("{e}")),
        }
        online::save_key(&service, k)?;
    } else {
        online::forget_key(&service)?;
    }
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        if service == "tmdb" {
            online::set_setting(&conn, "tmdb_on", if key.is_some() { "1" } else { "0" }).map_err(|e| e.to_string())?;
            if key.is_some() {
                conn.execute("UPDATE places SET tmdb_enabled = 1", []).map_err(|e| e.to_string())?;
            }
        } else if key.is_some() {
            // Titles found before the key came are asked again, for their IMDb rating.
            lookup::ask_all_again(&conn).map_err(|e| e.to_string())?;
        }
    }
    restart(&app);
    status(&app)
}

/// A library folder's own switch.
#[tauri::command]
pub async fn online_set_place(app: AppHandle, place_id: i64, enabled: bool) -> Result<Status, String> {
    library::ensure_ready(&app)?;
    app.state::<Db>().conn()?.execute("UPDATE places SET tmdb_enabled = ?2 WHERE id = ?1", params![place_id, enabled]).map_err(|e| e.to_string())?;
    restart(&app);
    status(&app)
}

/// The language titles and descriptions are asked in ("en-US", "es-ES"…). What was found is asked again in it.
#[tauri::command]
pub async fn online_set_language(app: AppHandle, language: String) -> Result<Status, String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        online::set_setting(&conn, "metadata_language", language.trim()).map_err(|e| e.to_string())?;
        lookup::ask_all_again(&conn).map_err(|e| e.to_string())?;
    }
    restart(&app);
    status(&app)
}

/// "Look up now": what found nothing, or got no answer, is asked again.
#[tauri::command]
pub async fn online_lookup_now(app: AppHandle) -> Result<Status, String> {
    library::ensure_ready(&app)?;
    app.state::<Db>().conn()?.execute("DELETE FROM lookups WHERE state = 'failed' OR (state = 'none' AND seen_ok = 0)", []).map_err(|e| e.to_string())?;
    restart(&app);
    status(&app)
}

fn kind_of(kind: &str) -> Result<Kind, String> {
    match kind {
        "movie" => Ok(Kind::Movie),
        "show" => Ok(Kind::Show),
        _ => Err("no such kind".into()),
    }
}

/// "Not the right title?": TMDB's answers for what the person typed or pasted (`search.rs`), a page at a time.
#[tauri::command]
pub async fn online_search(app: AppHandle, kind: String, query: String, year: Option<u16>, page: Option<u32>) -> Result<Found, String> {
    library::ensure_ready(&app)?;
    let which = kind_of(&kind)?;
    let key = online::key("tmdb").ok_or("no-key")?;
    let language = online::language(&*app.state::<Db>().conn()?);
    tauri::async_runtime::spawn_blocking(move || {
        let http = Http::new();
        search::search(&Tmdb::new(&http, key, language), which, query.trim(), year, page.unwrap_or(1)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A search answer's poster, small, as a data URL. It is not kept: most of what a search finds is never picked.
#[tauri::command]
pub async fn online_poster(path: String) -> Result<Option<String>, String> {
    use base64::Engine;
    let plain = path.strip_prefix('/').is_some_and(|p| p.ends_with(".jpg") && p.len() < 80 && p.trim_end_matches(".jpg").chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    let Some(key) = online::key("tmdb").filter(|_| plain) else { return Ok(None) };
    tauri::async_runtime::spawn_blocking(move || {
        let http = Http::new();
        let jpeg = Tmdb::new(&http, key, "en-US".into()).picture(&path, "w154").ok();
        Ok(jpeg.map(|j| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The person's own answer for a film (`key` = its file's path) or a series (`key` = the series' key): a TMDB id
/// ("tmdb:603"), fetched before anything is changed, or `None` for "this has no match" (TMDB's words and pictures are taken away and
/// it is never asked again).
#[tauri::command]
pub async fn online_set_match(app: AppHandle, kind: String, key: String, external: Option<String>) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let which = kind_of(&kind)?;
    let external = match external.as_deref().map(|e| e.strip_prefix("tmdb:").and_then(|n| n.parse::<u64>().ok())) {
        Some(None) => return Err("not a TMDB id".into()),
        Some(Some(n)) => Some(n),
        None => None,
    };
    // The series' episodes as the library has them now (it may have been forgotten since the page was opened)
    let episodes: Vec<File> = match which {
        Kind::Show => {
            library::library_get(app.clone()).await?;
            library::episodes_of(&app, &key)
        }
        Kind::Movie => vec![],
    };
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = work.state::<Db>().another()?;
        let target = match which {
            Kind::Movie => Target::Movie(conn.query_row("SELECT id FROM files WHERE path = ?1", [&key], |r| r.get(0)).map_err(|_| "this file is not in the library")?),
            Kind::Show => Target::Show(&key, &episodes),
        };
        let Some(id) = external else { return lookup::remove_match(&conn, &target).map_err(|e| e.to_string()) };
        let http = Http::new();
        let omdb = online::key("omdb").map(Omdb::new);
        let tmdb = Tmdb::new(&http, online::key("tmdb").ok_or("no-key")?, online::language(&conn));
        let cache = images_dir(&work);
        let ctx = Ctx { conn: &conn, cache: &cache, http: &http, tmdb: &tmdb, omdb: omdb.as_ref() };
        lookup::rematch(&ctx, &target, id).map(|_| ()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    announce(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{LibSeries, LibVideo};

    #[test]
    fn only_what_was_not_asked_in_folders_that_allow_it_is_queued() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO places(id, path, kind_hint, created_at, tmdb_enabled) VALUES (1, 'D:\\On', 'mixed', 1, 1), (2, 'D:\\Off', 'mixed', 1, 0);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\On\\a.mkv', 1, 1, 'video', 1, 1), (2, 2, 'D:\\Off\\b.mkv', 1, 1, 'video', 1, 1), (3, 1, 'D:\\On\\c.mkv', 1, 1, 'video', 1, 1),
               (4, NULL, 'D:\\Loose\\d.mkv', 1, 1, 'video', 1, 1), (5, 1, 'D:\\On\\clip.mkv', 1, 1, 'video', 1, 1), (6, 1, 'D:\\On\\e1.mkv', 1, 1, 'video', 1, 1),
               (7, 1, 'D:\\On\\gone.mkv', 1, 1, 'video', 1, 1), (8, 1, 'D:\\On\\again.mkv', 1, 1, 'video', 1, 1),
               (9, 1, 'D:\\On\\lost.mkv', 1, 1, 'video', 1, 1), (10, 1, 'D:\\On\\more2.mkv', 1, 1, 'video', 90, 90);
             INSERT INTO lookups(kind, key, state, tried_at) VALUES ('movie', '3', 'none', 1), ('movie', '8', 'failed', 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '9', 'chosen', 'tmdb:9', 0), ('show', 'asked', 'matched', 'tmdb:1', 50), ('show', 'more', 'matched', 'tmdb:2', 50), ('show', 'old', 'matched', 'tmdb:3', 50);
             UPDATE lookups SET refresh_at = 9999999999 WHERE key <> 'old';",
        )
        .unwrap();
        let film = |id: i64, more: LibVideo| LibVideo { id: format!("v{id}"), title: format!("Film {id}"), year: Some(2001), duration: Some(6000.0), ..more };
        let lib = Library {
            movies: vec![
                film(1, LibVideo::default()),
                film(2, LibVideo::default()),
                film(3, LibVideo::default()),
                film(4, LibVideo::default()),
                LibVideo { year: None, duration: Some(90.0), ..film(5, LibVideo::default()) },
                film(7, LibVideo { missing: true, ..Default::default() }),
                film(8, LibVideo::default()),
                film(9, LibVideo::default()),
            ],
            series: vec![
                LibSeries { key: "dark".into(), title: "Dark".into(), episodes: vec![LibVideo { season: Some(1), episode: Some(1), ..film(6, LibVideo::default()) }], ..Default::default() },
                LibSeries { key: "old".into(), title: "Old".into(), episodes: vec![LibVideo { season: Some(1), episode: Some(1), ..film(6, LibVideo::default()) }], ..Default::default() },
                LibSeries {
                    key: "more".into(),
                    title: "More".into(),
                    episodes: vec![
                        LibVideo { season: Some(1), episode: Some(1), ..film(6, LibVideo::default()) },
                        LibVideo { season: Some(1), episode: Some(2), ..film(10, LibVideo::default()) },
                    ],
                    ..Default::default()
                },
                LibSeries { key: "asked".into(), title: "Asked".into(), episodes: vec![LibVideo { season: Some(1), episode: Some(1), ..film(6, LibVideo::default()) }], ..Default::default() },
            ],
            ..Default::default()
        };
        let ids: Vec<String> = pending(&conn, &lib).iter().map(Job::id).collect();
        // 2 is in a folder switched off, 3 found nothing before, 5 is a clip, 7 can't be found; 8 got no answer and is
        // asked again; 9 lost its pictures; "more" has an episode added since it was asked, "asked" has none
        assert_eq!(ids, ["movie:1", "movie:4", "movie:8", "movie:9", "show:dark", "show:more", "show:old"], "what is only brought up to date comes last");
        assert!(!switched_on(&conn));
        online::set_setting(&conn, "tmdb_on", "1").unwrap();
        assert!(switched_on(&conn));
    }

    #[test]
    fn a_title_is_asked_about_by_what_it_was_called_before_a_persons_edits() {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at, tmdb_enabled) VALUES (1, 'D:\\F', 1, 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 1, 'D:\\F\\Heat (1995).mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Dark\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, year, season, episode, duration_ms) VALUES (1, 'movie', 'Heat', 1995, NULL, NULL, 6000000), (2, 'episode', 'Dark', NULL, 1, 1, 3000000);
             INSERT INTO file_edits(file_id, field, value, edited_at) VALUES (1, 'title', 'Fuego contra fuego', 1), (1, 'year', '1996', 1);
             INSERT INTO series_edits(key, field, value, edited_at) VALUES ('dark', 'title', 'Dark (Netflix)', 1);",
        )
        .unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        assert_eq!((lib.movies[0].title.as_str(), lib.series[0].title.as_str()), ("Fuego contra fuego", "Dark (Netflix)"));
        let asked: Vec<(String, Option<u16>)> = pending(&conn, &lib)
            .into_iter()
            .map(|job| match job {
                Job::Movie { name, year, .. } | Job::Show { name, year, .. } => (name, year),
            })
            .collect();
        assert_eq!(asked, [("Heat".to_string(), Some(1995)), ("Dark".to_string(), None)]);
    }

    #[test]
    fn an_episode_more_is_asked_about_in_the_same_session() {
        let show = |ids: &[i64]| Job::Show { key: "dark".into(), name: "Dark".into(), year: None, episodes: ids.iter().map(|id| File::new(*id, 1, *id as u32)).collect() };
        assert_ne!(show(&[1, 2]).once(), show(&[1, 2, 3]).once());
        assert_eq!(show(&[1, 2]).once(), show(&[2, 1]).once());
    }

    #[test]
    fn lookups_wait_and_go_on_by_themselves() {
        // The films' answers: what waits is the same for any answer
        fn then(outcome: &Result<Kept, Failure>, misses: &mut u32) -> Then {
            super::then(outcome, misses)
        }
        fn trouble_of(outcome: &Result<Kept, Failure>, misses: u32) -> Option<&'static str> {
            super::trouble_of(outcome, misses)
        }
        let mut misses = 0;
        // No connection: the same title again, after longer and longer rests
        let rests: Vec<Then> = (0..5).map(|_| then(&Err(Failure::Offline), &mut misses)).collect();
        assert_eq!(rests, [5, 15, 60, 300, 300].map(|s| Then::Again(Duration::from_secs(s))));
        assert_eq!(trouble_of(&Err(Failure::Offline), misses), Some("offline"));
        // It is back
        assert_eq!((then(&Ok(Kept::Whole), &mut misses), misses), (Then::Go, 0));
        // TMDB says how long to wait
        assert_eq!(then(&Err(Failure::Busy(Some(7))), &mut misses), Then::Again(Duration::from_secs(7)));
        assert_eq!(then(&Err(Failure::Busy(Some(99_999))), &mut misses), Then::Again(Duration::from_secs(600)));
        then(&Ok(Kept::Nothing), &mut misses);
        // A fault with one title leaves it behind; with three in a row, all of them rest
        assert_eq!(then(&Err(Failure::Server(500)), &mut misses), Then::Leave(Duration::ZERO));
        assert_eq!(then(&Err(Failure::Server(500)), &mut misses), Then::Leave(Duration::ZERO));
        assert_eq!(trouble_of(&Err(Failure::Server(500)), misses), None);
        assert_eq!(then(&Err(Failure::Server(500)), &mut misses), Then::Leave(Duration::from_secs(60)));
        assert_eq!(trouble_of(&Err(Failure::Server(500)), misses), Some("service"));
        // "No such title" is an answer
        assert_eq!((then(&Err(Failure::NotFound), &mut misses), misses), (Then::Leave(Duration::ZERO), 0));
        assert_eq!(then(&Err(Failure::Unauthorized), &mut misses), Then::Stop);
    }

    #[test]
    fn a_rest_ends_when_everything_is_started_over() {
        let state = std::sync::Arc::new(Lookups::default());
        let resting = state.clone();
        let started = Instant::now();
        let thread = std::thread::spawn(move || rest(&resting.queue, &resting.wake, &resting.round, 0, Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(50));
        {
            let _queue = state.queue.lock().unwrap();
            state.round.fetch_add(1, Ordering::SeqCst);
        }
        state.wake.notify_all();
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        rest(&state.queue, &state.wake, &state.round, 1, Duration::from_millis(20));
    }
}
