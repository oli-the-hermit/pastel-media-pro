//! Hiding: what a person does not want seen while someone else looks at the screen. A label can be hidden (every
//! title that carries it goes with it, and its name too), and NSFW titles can be hidden: a title is NSFW because the
//! person said so, or by itself, from TMDB's "adult" mark or an age rating at or over a line the person picks.
//!
//! A hidden title is in no part of the app, and nothing says that something is missing. So the hiding is done in one
//! place, on the library as it leaves for the page (`strip`); what asks the database itself (people, the "needs a
//! look" list, counts, removed files, the names of labels) asks `hidden` for the files and series to leave out.
//!
//! It hides in the app only: the files stay where they are and the database is not encrypted. The PIN is a latch
//! for a shared screen, not a lock on the files.

use crate::db::{now, Db};
use crate::library::{self, Library};
use crate::online::{set_setting, setting};
use crate::watchlists::Item;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

const HIDE_NSFW: &str = "privacy_hide_nsfw";
const LINE: &str = "privacy_nsfw_line";
const PIN: &str = "privacy_pin";
const PIN_MIN: usize = 4;
const PIN_MAX: usize = 12;

#[derive(Default)]
pub struct Privacy {
    /// Hidden titles are shown for now: until this is switched off, or the app closes.
    shown: AtomicBool,
    /// The PIN was given in this run.
    open: AtomicBool,
    /// What is hidden in the library in memory; forgotten with it.
    hidden: Mutex<Option<Arc<Hidden>>>,
}

/// The files and the series that are hidden right now.
#[derive(Default, Debug, PartialEq)]
pub struct Hidden {
    pub files: HashSet<i64>,
    pub series: HashSet<String>,
    /// NSFW titles are hidden right now: what TMDB marks as adult is not listed either (a person's other work).
    pub no_adult: bool,
}

impl Hidden {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.series.is_empty()
    }

    pub fn file(&self, id: i64) -> bool {
        self.files.contains(&id)
    }

    /// A title as labels, collections and lists name it: a film or a clip by a file (`v34`), a series by its key.
    pub fn title(&self, kind: &str, key: &str) -> bool {
        match kind {
            "series" => self.series.contains(key),
            _ => file_id(key).is_some_and(|id| self.file(id)),
        }
    }
}

fn file_id(id: &str) -> Option<i64> {
    id.strip_prefix('v')?.parse().ok()
}

/// How old an age rating asks its viewers to be: 2 for adults only ("NC-17", "X", "18"), 1 for mature ("R", "TV-MA",
/// "16", "MA15+"), 0 for all else and for what is not a rating. Ratings differ by country and come as plain text, so
/// the known names are read first and a number in the text after them.
pub fn level(certification: &str) -> u8 {
    let c = certification.trim().to_uppercase().replace(' ', "");
    match c.as_str() {
        "NC-17" | "X" | "XXX" | "AO" => return 2,
        "R" | "TV-MA" | "MA" | "M/16" => return 1,
        _ => {}
    }
    let digits: String = c.chars().skip_while(|ch| !ch.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    match digits.parse::<u32>() {
        Ok(n) if n >= 18 => 2,
        Ok(n) if n >= 15 => 1,
        _ => 0,
    }
}

/// What the person chose, and what they said of single titles.
struct Rules {
    hide_nsfw: bool,
    /// The level from which a rating makes a title NSFW by itself: 2 (adults only) or 1 (mature and up).
    line: u8,
    /// `kind:key` of every title that carries a hidden label.
    labelled: HashSet<String>,
    /// `kind:key` to what the person said: NSFW or not.
    marks: HashMap<String, bool>,
}

fn line_of(conn: &Connection) -> &'static str {
    match setting(conn, LINE).as_deref() {
        Some("mature") => "mature",
        _ => "adult",
    }
}

impl Rules {
    fn read(conn: &Connection) -> rusqlite::Result<Rules> {
        Ok(Rules {
            hide_nsfw: setting(conn, HIDE_NSFW).as_deref() == Some("1"),
            line: if line_of(conn) == "mature" { 1 } else { 2 },
            labelled: conn
                .prepare("SELECT t.kind, t.key FROM title_labels t JOIN labels l ON l.name = t.label WHERE l.hidden = 1")?
                .query_map([], |r| Ok(format!("{}:{}", r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<_>>()?,
            marks: conn
                .prepare("SELECT kind, key, nsfw FROM nsfw_marks")?
                .query_map([], |r| Ok((format!("{}:{}", r.get::<_, String>(0)?, r.get::<_, String>(1)?), r.get::<_, bool>(2)?)))?
                .collect::<rusqlite::Result<_>>()?,
        })
    }

    fn by_itself(&self, adult: bool, certification: Option<&str>) -> bool {
        adult || certification.is_some_and(|c| level(c) >= self.line)
    }

    fn said<'a>(&self, kind: &str, ids: impl Iterator<Item = &'a str>) -> Option<bool> {
        ids.filter_map(|id| self.marks.get(&format!("{kind}:{id}")).copied()).next()
    }
}

/// Says of every film, clip, series and episode whether it is NSFW and whether it is hidden right now. A film is
/// named by any of its files (a label or a mark stays when another copy becomes the first); an episode takes its
/// series' word unless the person said otherwise of it; a film's extras go with the film.
pub fn describe(conn: &Connection, lib: &mut Library) -> rusqlite::Result<()> {
    let rules = Rules::read(conn)?;
    for m in &mut lib.movies {
        let ids = || std::iter::once(m.id.as_str()).chain(m.versions.iter().map(|v| v.id.as_str()));
        let nsfw = rules.said("film", ids()).unwrap_or_else(|| rules.by_itself(m.adult, m.certification.as_deref()));
        let private = ids().any(|id| rules.labelled.contains(&format!("film:{id}"))) || (rules.hide_nsfw && nsfw);
        (m.nsfw, m.private) = (nsfw, private);
        for e in &mut m.extras {
            (e.nsfw, e.private) = (nsfw, private);
        }
    }
    for s in &mut lib.series {
        s.nsfw = rules.said("series", std::iter::once(s.key.as_str())).unwrap_or_else(|| rules.by_itself(s.adult, s.certification.as_deref()));
        s.private = rules.labelled.contains(&format!("series:{}", s.key)) || (rules.hide_nsfw && s.nsfw);
        for e in &mut s.episodes {
            let ids = std::iter::once(e.id.as_str()).chain(e.versions.iter().map(|v| v.id.as_str()));
            e.nsfw = rules.said("episode", ids).unwrap_or(s.nsfw);
            e.private = s.private || (rules.hide_nsfw && e.nsfw);
        }
        for x in &mut s.extras {
            (x.nsfw, x.private) = (s.nsfw, s.private);
        }
    }
    Ok(())
}

/// The files and series a library says are hidden. A series whose every episode is hidden is hidden whole.
pub fn hidden_in(lib: &Library) -> Hidden {
    let mut hidden = Hidden::default();
    let mut add = |v: &library::LibVideo| hidden.files.extend(v.files().iter().filter_map(|f| file_id(f.id)));
    for m in lib.movies.iter().filter(|m| m.private) {
        add(m);
        m.extras.iter().for_each(&mut add);
    }
    for s in &lib.series {
        s.episodes.iter().filter(|e| s.private || e.private).for_each(&mut add);
        if s.private {
            s.extras.iter().for_each(&mut add);
        }
    }
    hidden.series = lib.series.iter().filter(|s| s.private || (!s.episodes.is_empty() && s.episodes.iter().all(|e| e.private))).map(|s| s.key.clone()).collect();
    hidden
}

/// The library without what is hidden: the only one a page ever gets while hidden titles are not shown.
pub fn without_hidden(mut lib: Library) -> Library {
    lib.movies.retain(|m| !m.private);
    lib.series.retain(|s| !s.private);
    for s in &mut lib.series {
        s.episodes.retain(|e| !e.private);
    }
    lib.series.retain(|s| !s.episodes.is_empty());
    lib
}

/// Hidden titles are shown for now.
pub fn shown(app: &AppHandle) -> bool {
    app.state::<Privacy>().shown.load(Ordering::SeqCst)
}

/// The library as the page may have it.
pub fn strip(app: &AppHandle, lib: Library) -> Library {
    if shown(app) {
        lib
    } else {
        without_hidden(lib)
    }
}

/// Keeps what a library that was just read says is hidden, for those that ask the database themselves.
pub fn keep(app: &AppHandle, lib: &Library) {
    *app.state::<Privacy>().hidden.lock().unwrap() = Some(Arc::new(hidden_in(lib)));
}

/// The library in memory was forgotten: so is what it said.
pub fn forget(app: &AppHandle) {
    if let Some(state) = app.try_state::<Privacy>() {
        *state.hidden.lock().unwrap() = None;
    }
}

/// The files and series to leave out right now: none while hidden titles are shown. Read from the library in memory
/// when there is one, else from the database (the caller's own connection: a thread has only one).
pub fn hidden(app: &AppHandle, conn: &Connection) -> Arc<Hidden> {
    if shown(app) {
        return Arc::default();
    }
    let state = app.state::<Privacy>();
    if let Some(known) = state.hidden.lock().unwrap().clone() {
        return known;
    }
    // Not kept: the library in memory is not this one, and `library_get` keeps its own when it reads.
    Arc::new(library::from_db(conn).map(|(lib, _)| hidden_in(&lib)).unwrap_or_default())
}

/// What is not to be named by those that list what the library has without reading the library: the hidden files
/// and series, and the files that were taken out of the library (their rows stay, with what they were matched as).
pub fn left_out(app: &AppHandle, conn: &Connection) -> Hidden {
    let hidden = hidden(app, conn);
    let mut files = hidden.files.clone();
    if let Ok(mut removed) = conn.prepare("SELECT id FROM files WHERE removed_at IS NOT NULL") {
        files.extend(removed.query_map([], |r| r.get::<_, i64>(0)).map(|rows| rows.flatten().collect::<Vec<_>>()).unwrap_or_default());
    }
    Hidden { files, series: hidden.series.clone(), no_adult: !shown(app) && setting(conn, HIDE_NSFW).as_deref() == Some("1") }
}

/// How many of each place's files are hidden: those there, and those missing. For the counts in Settings.
pub fn by_place(conn: &Connection, hidden: &Hidden) -> HashMap<i64, (u64, u64)> {
    let mut out: HashMap<i64, (u64, u64)> = HashMap::new();
    let Ok(mut file) = conn.prepare("SELECT place_id, missing FROM files WHERE id = ?1 AND removed_at IS NULL AND place_id IS NOT NULL") else { return out };
    for id in &hidden.files {
        if let Ok((place, missing)) = file.query_row([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?))) {
            let n = out.entry(place).or_default();
            if missing {
                n.1 += 1;
            } else {
                n.0 += 1;
            }
        }
    }
    out
}

fn folder_of(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or("", |at| &path[..at])
}

/// The files taken out of the library that would be hidden if they were in it, by their paths: the list of removed
/// files names files, so it leaves these out. A removed file is no longer in the library that says what is hidden,
/// so it is judged here by what is kept of it: a hidden label, the person's word, what TMDB says of the film it was
/// matched as; and a file in a folder that holds a hidden file goes with it (a hidden series' removed episode).
pub fn removed_hidden(app: &AppHandle, conn: &Connection) -> HashSet<String> {
    if shown(app) {
        return HashSet::new();
    }
    let hidden = hidden(app, conn);
    let Ok(rules) = Rules::read(conn) else { return HashSet::new() };
    let mut folders: HashSet<String> = HashSet::new();
    if let Ok(mut path) = conn.prepare("SELECT path FROM files WHERE id = ?1") {
        folders = hidden.files.iter().filter_map(|id| path.query_row([id], |r| r.get::<_, String>(0)).ok()).map(|p| folder_of(&p).to_lowercase()).collect();
    }
    let rows: Vec<(i64, String, Option<bool>, Option<String>)> = conn
        .prepare(
            "SELECT f.id, f.path, t.adult, t.certification
             FROM files f LEFT JOIN lookups l ON l.kind = 'movie' AND l.key = CAST(f.id AS TEXT) AND l.state IN ('matched', 'chosen')
             LEFT JOIN title_facts t ON t.kind = 'movie' AND l.external_id = 'tmdb:' || t.id
             WHERE f.removed_at IS NOT NULL",
        )
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect())
        .unwrap_or_default();
    rows.into_iter()
        .filter(|(id, path, adult, certification)| {
            let key = format!("v{id}");
            let nsfw = rules.said("film", std::iter::once(key.as_str())).or(rules.said("episode", std::iter::once(key.as_str()))).unwrap_or_else(|| rules.by_itself(adult.unwrap_or(false), certification.as_deref()));
            rules.labelled.contains(&format!("film:{key}")) || (rules.hide_nsfw && nsfw) || folders.contains(&folder_of(path).to_lowercase())
        })
        .map(|r| r.1)
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The PIN

fn pin_ok(pin: &str) -> Result<(), String> {
    match pin.chars().count() {
        n if n < PIN_MIN => Err(format!("a PIN has at least {PIN_MIN} characters")),
        n if n > PIN_MAX => Err(format!("a PIN has at most {PIN_MAX} characters")),
        _ => Ok(()),
    }
}

fn digest(salt: &str, pin: &str) -> String {
    blake3::hash(format!("pastel-media-pin:{salt}:{pin}").as_bytes()).to_hex().to_string()
}

/// A PIN as it is kept: a salt and the digest of both, never the PIN.
fn sealed(pin: &str, at: u128) -> String {
    let salt = blake3::hash(format!("{at}:{:?}", std::thread::current().id()).as_bytes()).to_hex()[..16].to_string();
    format!("{salt}:{}", digest(&salt, pin))
}

fn matches(kept: &str, pin: &str) -> bool {
    kept.split_once(':').is_some_and(|(salt, sum)| digest(salt, pin) == sum)
}

fn has_pin(conn: &Connection) -> bool {
    setting(conn, PIN).is_some_and(|p| !p.is_empty())
}

/// Whether the choices may be seen and changed: always without a PIN, else once it was given in this run.
fn free(app: &AppHandle, conn: &Connection) -> bool {
    !has_pin(conn) || app.state::<Privacy>().open.load(Ordering::SeqCst)
}

fn must_be_free(app: &AppHandle, conn: &Connection) -> Result<(), String> {
    if free(app, conn) {
        Ok(())
    } else {
        Err("locked".into())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// What the pages ask

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LabelChoice {
    pub name: String,
    pub hidden: bool,
}

/// The choices, for Settings. While a PIN keeps them shut, nothing but that is told: not a label's name, not
/// whether anything is hidden at all.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Choices {
    pub locked: bool,
    pub has_pin: bool,
    pub shown: bool,
    pub hide_nsfw: bool,
    /// "adult" or "mature".
    pub line: String,
    pub labels: Vec<LabelChoice>,
}

fn choices(app: &AppHandle, conn: &Connection) -> rusqlite::Result<Choices> {
    if !free(app, conn) {
        return Ok(Choices { locked: true, has_pin: true, line: "adult".into(), ..Default::default() });
    }
    Ok(Choices {
        locked: false,
        has_pin: has_pin(conn),
        shown: shown(app),
        hide_nsfw: setting(conn, HIDE_NSFW).as_deref() == Some("1"),
        line: line_of(conn).into(),
        labels: conn
            .prepare("SELECT name, hidden FROM labels ORDER BY name")?
            .query_map([], |r| Ok(LabelChoice { name: r.get(0)?, hidden: r.get(1)? }))?
            .collect::<rusqlite::Result<_>>()?,
    })
}

/// What the person says of these titles: NSFW or not. Their word is over what the app finds by itself.
pub fn mark(conn: &Connection, items: &[Item], nsfw: bool, at: i64) -> rusqlite::Result<()> {
    for i in items.iter().filter(|i| matches!(i.kind.as_str(), "film" | "series" | "episode") && !i.key.is_empty()) {
        conn.execute("INSERT OR REPLACE INTO nsfw_marks(kind, key, nsfw, marked_at) VALUES (?1, ?2, ?3, ?4)", params![i.kind, i.key, nsfw, at])?;
    }
    Ok(())
}

/// The library in memory no longer says what is hidden: the page asks for it again.
fn changed(app: &AppHandle) {
    library::forget_library(app);
}

#[tauri::command]
pub async fn privacy_get(app: AppHandle) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    choices(&app, &conn).map_err(|e| e.to_string())
}

/// Changes what is given, and leaves the rest: hidden titles shown for now, NSFW titles hidden, and the line.
#[tauri::command]
pub async fn privacy_set(app: AppHandle, shown: Option<bool>, hide_nsfw: Option<bool>, line: Option<String>) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    must_be_free(&app, &conn)?;
    if let Some(on) = hide_nsfw {
        set_setting(&conn, HIDE_NSFW, if on { "1" } else { "0" }).map_err(|e| e.to_string())?;
    }
    if let Some(line) = line {
        set_setting(&conn, LINE, if line == "mature" { "mature" } else { "adult" }).map_err(|e| e.to_string())?;
    }
    if let Some(on) = shown {
        app.state::<Privacy>().shown.store(on, Ordering::SeqCst);
    }
    changed(&app);
    choices(&app, &conn).map_err(|e| e.to_string())
}

/// Hides a label, or shows it again.
#[tauri::command]
pub async fn privacy_label(app: AppHandle, name: String, hidden: bool) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    must_be_free(&app, &conn)?;
    conn.execute("UPDATE labels SET hidden = ?2 WHERE name = ?1", params![name, hidden]).map_err(|e| e.to_string())?;
    changed(&app);
    choices(&app, &conn).map_err(|e| e.to_string())
}

/// Sets a PIN, changes it, or takes it away (`pin` empty). With one set, the one in use has to be given.
#[tauri::command]
pub async fn privacy_pin(app: AppHandle, current: Option<String>, pin: Option<String>) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    if let Some(kept) = setting(&conn, PIN).filter(|p| !p.is_empty()) {
        if !matches(&kept, current.as_deref().unwrap_or("")) {
            return Err("wrong PIN".into());
        }
    }
    match pin.as_deref().filter(|p| !p.is_empty()) {
        Some(pin) => {
            pin_ok(pin)?;
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            set_setting(&conn, PIN, &sealed(pin, at)).map_err(|e| e.to_string())?;
        }
        None => set_setting(&conn, PIN, "").map_err(|e| e.to_string())?,
    }
    // Who set it has it open.
    app.state::<Privacy>().open.store(true, Ordering::SeqCst);
    choices(&app, &conn).map_err(|e| e.to_string())
}

/// Opens the choices with the PIN. A wrong one tells nothing but that.
#[tauri::command]
pub async fn privacy_unlock(app: AppHandle, pin: String) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    if !setting(&conn, PIN).is_some_and(|kept| matches(&kept, &pin)) {
        return Err("wrong PIN".into());
    }
    app.state::<Privacy>().open.store(true, Ordering::SeqCst);
    choices(&app, &conn).map_err(|e| e.to_string())
}

/// Shuts the choices and hides what was shown for now, as a closed app does.
pub fn shut(app: &AppHandle) {
    let state = app.state::<Privacy>();
    state.open.store(false, Ordering::SeqCst);
    state.shown.store(false, Ordering::SeqCst);
    changed(app);
}

/// Shuts the choices again and hides what was shown for now.
#[tauri::command]
pub async fn privacy_lock(app: AppHandle) -> Result<Choices, String> {
    library::ensure_ready(&app)?;
    shut(&app);
    let db = app.state::<Db>();
    let conn = db.conn()?;
    choices(&app, &conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn nsfw_mark(app: AppHandle, items: Vec<Item>, nsfw: bool) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let db = app.state::<Db>();
    let conn = db.conn()?;
    mark(&conn, &items, nsfw, now()).map_err(|e| e.to_string())?;
    changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{LibSeries, LibVersion, LibVideo};

    fn item(kind: &str, key: &str) -> Item {
        Item { kind: kind.into(), key: key.into() }
    }

    fn film(id: &str, certification: Option<&str>) -> LibVideo {
        LibVideo { id: id.into(), certification: certification.map(String::from), ..Default::default() }
    }

    fn lib() -> Library {
        Library {
            movies: vec![
                film("v1", Some("PG-13")),
                film("v2", Some("R")),
                film("v3", Some("NC-17")),
                LibVideo { adult: true, ..film("v4", None) },
                LibVideo {
                    versions: vec![LibVersion { id: "v5".into(), ..Default::default() }, LibVersion { id: "v6".into(), ..Default::default() }],
                    extras: vec![film("v7", None)],
                    ..film("v5", Some("12"))
                },
            ],
            series: vec![
                LibSeries { key: "dark".into(), certification: Some("TV-MA".into()), episodes: vec![film("v10", None), film("v11", None)], ..Default::default() },
                LibSeries { key: "bluey".into(), certification: Some("TV-Y".into()), episodes: vec![film("v12", None), film("v13", None)], ..Default::default() },
            ],
            ..Default::default()
        }
    }

    fn described(conn: &Connection) -> Library {
        let mut lib = lib();
        describe(conn, &mut lib).unwrap();
        lib
    }

    fn seen(lib: &Library) -> (Vec<String>, Vec<(String, Vec<String>)>) {
        let lib = without_hidden(lib.clone());
        (lib.movies.iter().map(|m| m.id.clone()).collect(), lib.series.iter().map(|s| (s.key.clone(), s.episodes.iter().map(|e| e.id.clone()).collect())).collect())
    }

    #[test]
    fn a_rating_is_read_for_how_old_it_asks_its_viewers_to_be() {
        for adult in ["NC-17", "X", "18", "18+", "R18+", "FSK 18", "M18", "R21", " nc-17 "] {
            assert_eq!(level(adult), 2, "{adult}");
        }
        for mature in ["R", "TV-MA", "16", "FSK 16", "MA15+", "MA 15+", "15", "R15+", "17+"] {
            assert_eq!(level(mature), 1, "{mature}");
        }
        for neither in ["PG-13", "TV-14", "12A", "14A", "PG", "G", "U", "TV-Y7", "NR", "Unrated", "", "0", "6"] {
            assert_eq!(level(neither), 0, "{neither}");
        }
    }

    #[test]
    fn nothing_is_hidden_until_the_person_asks_for_it() {
        let conn = crate::db::memory();
        let lib = described(&conn);
        // NSFW is said of what is: TMDB's adult mark, an adults-only rating. "R" and "TV-MA" are under the line.
        assert_eq!(lib.movies.iter().filter(|m| m.nsfw).map(|m| m.id.as_str()).collect::<Vec<_>>(), ["v3", "v4"]);
        assert!(lib.series.iter().all(|s| !s.nsfw));
        assert!(hidden_in(&lib).is_empty());
        assert_eq!(seen(&lib).0, ["v1", "v2", "v3", "v4", "v5"]);
    }

    #[test]
    fn nsfw_titles_go_when_they_are_hidden_and_the_line_can_be_lower() {
        let conn = crate::db::memory();
        set_setting(&conn, HIDE_NSFW, "1").unwrap();
        let lib = described(&conn);
        assert_eq!(seen(&lib).0, ["v1", "v2", "v5"]);
        assert_eq!(hidden_in(&lib), Hidden { files: [3, 4].into(), ..Default::default() });

        set_setting(&conn, LINE, "mature").unwrap();
        let lib = described(&conn);
        assert_eq!(seen(&lib), (vec!["v1".to_string(), "v5".to_string()], vec![("bluey".to_string(), vec!["v12".to_string(), "v13".to_string()])]));
        // A hidden series takes its episodes' files with it
        let hidden = hidden_in(&lib);
        assert_eq!(hidden.series, ["dark".to_string()].into());
        assert!(hidden.file(10) && hidden.file(11) && hidden.file(2) && !hidden.file(12));
        assert!(hidden.title("series", "dark") && hidden.title("film", "v2") && !hidden.title("film", "v1"));
    }

    #[test]
    fn the_persons_word_is_over_what_the_app_finds_both_ways() {
        let conn = crate::db::memory();
        set_setting(&conn, HIDE_NSFW, "1").unwrap();
        // Not NSFW after all; NSFW although nothing says so; a film named by its second file; one episode only.
        mark(&conn, &[item("film", "v3")], false, 1).unwrap();
        mark(&conn, &[item("film", "v1"), item("film", "v6"), item("episode", "v12"), item("song", "t1")], true, 2).unwrap();
        let lib = described(&conn);
        assert_eq!(seen(&lib), (vec!["v2".to_string(), "v3".to_string()], vec![("dark".to_string(), vec!["v10".to_string(), "v11".to_string()]), ("bluey".to_string(), vec!["v13".to_string()])]));
        // A film's extras and every copy go with it
        let hidden = hidden_in(&lib);
        assert!(hidden.file(5) && hidden.file(6) && hidden.file(7) && hidden.file(12) && !hidden.file(13));
        assert!(hidden.series.is_empty());

        // A series whose every episode is hidden leaves no empty shell
        mark(&conn, &[item("episode", "v13")], true, 3).unwrap();
        let lib = described(&conn);
        assert_eq!(seen(&lib).1.len(), 1);
        assert_eq!(hidden_in(&lib).series, ["bluey".to_string()].into());

        // A series' own mark is its episodes', unless one of them was spoken of
        mark(&conn, &[item("series", "dark")], true, 4).unwrap();
        mark(&conn, &[item("episode", "v10")], false, 5).unwrap();
        let lib = described(&conn);
        assert!(lib.series[0].nsfw && !lib.series[0].episodes[0].nsfw && lib.series[0].episodes[1].nsfw);
        assert!(seen(&lib).1.is_empty(), "the series is hidden whole");
    }

    #[test]
    fn a_hidden_label_hides_its_titles_whatever_is_said_of_nsfw() {
        let conn = crate::db::memory();
        crate::organise::set_label(&conn, &[item("film", "v1"), item("film", "v6"), item("series", "bluey")], "Private", true, 1).unwrap();
        crate::organise::set_label(&conn, &[item("film", "v2")], "Noir", true, 1).unwrap();
        assert_eq!(seen(&described(&conn)).0.len(), 5, "a label hides nothing by being there");
        conn.execute("UPDATE labels SET hidden = 1 WHERE name = 'private'", []).unwrap();
        let lib = described(&conn);
        assert_eq!(seen(&lib), (vec!["v2".to_string(), "v3".to_string(), "v4".to_string()], vec![("dark".to_string(), vec!["v10".to_string(), "v11".to_string()])]));
        assert!(!lib.movies[0].nsfw, "hidden is not NSFW");
    }

    #[test]
    fn a_pin_is_kept_as_a_digest_and_only_the_same_one_fits() {
        assert!(pin_ok("123").is_err() && pin_ok("1234").is_ok() && pin_ok("1234567890123").is_err());
        let kept = sealed("4711", 1);
        assert!(!kept.contains("4711"));
        assert!(matches(&kept, "4711") && !matches(&kept, "4712") && !matches(&kept, "") && !matches("", "4711"));
        assert_ne!(sealed("4711", 1), sealed("4711", 2), "another salt each time");
    }
}
