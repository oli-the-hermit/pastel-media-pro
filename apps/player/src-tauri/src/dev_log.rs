//! Debug builds only: what the app did, for the "Logs" page of the test build. Lines (a level, an area, a message)
//! and spans (an area, a name, how long, how many items) go into two bounded rings in memory; the page reads what is
//! new, every second, while it is open. Nothing is written to disk but the runs the page saves on purpose, into
//! `logs/` of the notes' folder (`dev_docs::folder()`, which git ignores).
//!
//! Code anywhere adds to it with the `dev_log!`, `dev_span!`, `dev_begin!` and `dev_end!` macros of `lib.rs`, which a
//! release build reduces to nothing.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The commands this module adds; `lib.rs` sends these to its own handler.
pub const COMMANDS: &[&str] = &["dev_log_since", "dev_log_clear", "dev_log_build", "dev_runs_list", "dev_runs_read", "dev_runs_save"];

/// How many lines, and how many spans, are kept: the newest.
pub const KEPT: usize = 5000;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u64,
    /// Milliseconds since 1970.
    pub t: f64,
    pub level: Level,
    pub area: String,
    pub message: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Span {
    pub id: u64,
    /// When it ended, in milliseconds since 1970.
    pub t: f64,
    pub area: String,
    pub name: String,
    pub ms: f64,
    pub items: Option<u64>,
}

/// The newest `cap` of what was pushed.
#[derive(Debug)]
pub struct Ring<T> {
    items: VecDeque<T>,
    cap: usize,
}

impl<T> Ring<T> {
    pub fn new(cap: usize) -> Self {
        Ring { items: VecDeque::new(), cap: cap.max(1) }
    }
    pub fn push(&mut self, item: T) {
        if self.items.len() >= self.cap {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.items.iter()
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

struct State {
    next: u64,
    entries: Ring<Entry>,
    spans: Ring<Span>,
    /// What `dev_begin!` started and `dev_end!` has not ended yet.
    open: HashMap<String, Instant>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State { next: 1, entries: Ring::new(KEPT), spans: Ring::new(KEPT), open: HashMap::new() }))
}

fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0).round()
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    // A panic while it was held (the panic hook logs too) leaves what is there usable.
    state().lock().unwrap_or_else(|e| e.into_inner())
}

/// A line.
pub fn push(level: Level, area: &str, message: String) {
    let mut s = lock();
    let id = s.next;
    s.next += 1;
    s.entries.push(Entry { id, t: now_ms(), level, area: area.to_string(), message });
}

/// Something that took from `began` until now; `items`, how many it did.
pub fn span(area: &str, name: &str, began: Instant, items: Option<u64>) {
    let ms = (began.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
    let mut s = lock();
    let id = s.next;
    s.next += 1;
    s.spans.push(Span { id, t: now_ms(), area: area.to_string(), name: name.to_string(), ms, items });
}

/// Starts a span that ends somewhere else (`end`), by a key such as `import:12`.
pub fn begin(key: String) {
    let mut s = lock();
    if s.open.len() > 1000 {
        s.open.clear();
    }
    s.open.insert(key, Instant::now());
}

/// Ends what `begin` started under `key`, if it did.
pub fn end(key: &str, area: &str, name: &str, items: Option<u64>) {
    let began = lock().open.remove(key);
    if let Some(began) = began {
        span(area, name, began, items);
    }
}

/// Panics are logged as errors (and then handled as before).
pub fn catch_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        push(Level::Error, "panic", format!("{what}{at}"));
        before(info);
    }));
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Since {
    pub entries: Vec<Entry>,
    pub spans: Vec<Span>,
    /// Pass this back as `after` next time.
    pub last: u64,
}

/// What came after `after`.
pub fn since(after: u64) -> Since {
    let s = lock();
    Since {
        entries: s.entries.iter().filter(|e| e.id > after).cloned().collect(),
        spans: s.spans.iter().filter(|e| e.id > after).cloned().collect(),
        last: s.next - 1,
    }
}

#[tauri::command]
pub async fn dev_log_since(after: u64) -> Result<Since, String> {
    Ok(since(after))
}

#[tauri::command]
pub async fn dev_log_clear() -> Result<(), String> {
    let mut s = lock();
    s.entries.clear();
    s.spans.clear();
    Ok(())
}

/// The repository's root: three folders up from this crate.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("..")
}

/// The commit and branch the repository is on, read from `.git` (no program is started).
pub fn git_head(repo: &Path) -> (Option<String>, Option<String>) {
    let git = repo.join(".git");
    let Ok(head) = std::fs::read_to_string(git.join("HEAD")) else { return (None, None) };
    let head = head.trim();
    let Some(reference) = head.strip_prefix("ref: ") else { return (Some(head.chars().take(12).collect()), None) };
    let branch = reference.strip_prefix("refs/heads/").map(str::to_string);
    let commit = std::fs::read_to_string(git.join(reference)).ok().map(|c| c.trim().to_string()).or_else(|| {
        std::fs::read_to_string(git.join("packed-refs"))
            .ok()?
            .lines()
            .find_map(|l| l.strip_suffix(reference).map(|c| c.trim().to_string()))
    });
    (commit.map(|c| c.chars().take(12).collect()), branch)
}

/// What this build is: its version, and the commit and branch the repository is on now.
pub fn build() -> Value {
    let (commit, branch) = git_head(&repo());
    json!({ "version": env!("CARGO_PKG_VERSION"), "commit": commit, "branch": branch })
}

#[tauri::command]
pub async fn dev_log_build() -> Result<Value, String> {
    Ok(build())
}

/// Where saved runs go.
pub fn runs_folder() -> PathBuf {
    crate::dev_docs::folder().join("logs")
}

/// A saved run's file name from what the page asks for: letters, digits, `.`, `_` and `-` only (spaces become `-`),
/// no path, ending in `.json`.
pub fn run_name(asked: &str) -> Result<String, String> {
    let mut name: String = asked.trim().chars().map(|c| if c == ' ' { '-' } else { c }).collect();
    if !name.to_ascii_lowercase().ends_with(".json") {
        name.push_str(".json");
    }
    let stem = &name[..name.len() - 5];
    let ok = !stem.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && !name.contains("..")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(name)
    } else {
        Err(format!("{asked} isn't a name a run can be saved as"))
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RunEntry {
    pub name: String,
    pub modified: u64,
    pub size: u64,
}

pub fn list_runs(folder: &Path) -> Vec<RunEntry> {
    let mut runs: Vec<RunEntry> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            run_name(&name).ok().filter(|n| *n == name)?;
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
            Some(RunEntry { name, modified, size: meta.len() })
        })
        .collect();
    runs.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    runs
}

pub fn read_run(folder: &Path, name: &str) -> Result<Option<Value>, String> {
    let path = folder.join(run_name(name)?);
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| e.to_string()),
        Err(_) => Ok(None),
    }
}

/// Saves `run` as `name`, stamped with the build and the time; returns the file's name.
pub fn save_run(folder: &Path, name: &str, mut run: Value) -> Result<String, String> {
    let file = run_name(name)?;
    if let Value::Object(map) = &mut run {
        map.insert("build".into(), build());
        map.insert("saved".into(), json!(now_ms()));
    } else {
        return Err("a run is an object".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&run).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(&file), text).map_err(|e| e.to_string())?;
    Ok(file)
}

#[tauri::command]
pub async fn dev_runs_list() -> Result<Vec<RunEntry>, String> {
    Ok(list_runs(&runs_folder()))
}

#[tauri::command]
pub async fn dev_runs_read(name: String) -> Result<Option<Value>, String> {
    read_run(&runs_folder(), &name)
}

#[tauri::command]
pub async fn dev_runs_save(name: String, run: Value) -> Result<String, String> {
    save_run(&runs_folder(), &name, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_keeps_only_the_newest() {
        let mut ring = Ring::new(3);
        for n in 0..10 {
            ring.push(n);
        }
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), vec![7, 8, 9]);
    }

    #[test]
    fn lines_and_spans_come_back_after_an_id() {
        push(Level::Warn, "test", "first".into());
        let mark = since(0).last;
        push(Level::Error, "test", "second".into());
        span("test", "work", Instant::now(), Some(4));
        begin("test:1".into());
        end("test:1", "test", "ended", None);
        end("test:never", "test", "not this", None);
        let new = since(mark);
        assert_eq!(new.entries.iter().map(|e| e.message.as_str()).collect::<Vec<_>>(), vec!["second"]);
        assert_eq!(new.spans.iter().map(|s| (s.name.as_str(), s.items)).collect::<Vec<_>>(), vec![("work", Some(4)), ("ended", None)]);
    }

    #[test]
    fn runs_are_saved_only_under_plain_names() {
        for bad in ["../x", "a/b", "a\\b", "C:x", ".hidden", "", "..json", "a..b", "x\0y", ".json"] {
            assert!(run_name(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(run_name("run 2026-12-09").unwrap(), "run-2026-12-09.json");
        assert_eq!(run_name("before.json").unwrap(), "before.json");

        let folder = std::env::temp_dir().join(format!("pastel-dev-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let saved = save_run(&folder, "a run", json!({ "stats": [] })).unwrap();
        assert_eq!(saved, "a-run.json");
        let back = read_run(&folder, "a-run.json").unwrap().unwrap();
        assert!(back["build"]["version"].is_string() && back["saved"].is_number());
        assert_eq!(list_runs(&folder).iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["a-run.json"]);
        assert!(save_run(&folder, "x", json!([1])).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
