//! Files the system hands the app play at once (D16), with no library involved. They arrive:
//! - on the command line at a cold start ("Open with", a double-click in Explorer);
//! - from a second launch, which the single-instance plugin relays here with its working directory;
//! - dropped on the window;
//! - picked in the Open dialog.
//!
//! Explorer starts one process per file for a multi-selection, about 12 ms apart (spike S4): a burst. Its first
//! arrival is handed to the page at once and plays (Plan 8, Round P: nothing waits before a file loads); what
//! arrives after it is collected until none has come for `QUIET`, then handed over to join what plays. Only these
//! files and the library's may reach the engine: the page can't name any other path (`is_allowed`).

use crate::formats::{self, MediaKind};
use crate::library::{self, LibTrack, LibVideo};
use crate::parse;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How long after the last arrival a burst is over, and what came after its first files is handed over.
const QUIET: Duration = Duration::from_millis(250);
/// The event that tells the page a batch is waiting (`open_take` hands it over).
pub const EVENT: &str = "open-files";

/// One opened file, as the page plays it: a song (tags read) or a video (its name parsed).
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Opened {
    Audio(LibTrack),
    Video(LibVideo),
}

#[derive(Default)]
pub struct OpenState {
    inner: Mutex<Inner>,
    /// Bumped by every arrival; a batch is handed over only by the wait that saw the last one.
    generation: AtomicU64,
    next_id: AtomicU64,
}

/// What `open_take` hands the page: the files, and whether they came after files of the same burst that the page
/// already took (they join what plays, rather than play in its place).
#[derive(Serialize, Default, Debug)]
pub struct Taken {
    pub items: Vec<Opened>,
    pub joins: bool,
}

#[derive(Default)]
struct Inner {
    /// Arrived, not yet described.
    incoming: Vec<PathBuf>,
    /// Described, waiting for the page; `joins`: all of them came after a burst's first files, which the page took.
    pending: Vec<Opened>,
    joins: bool,
    /// A burst is arriving: its first files were taken out to be handed over at once.
    burst: bool,
    /// The burst's first files are still being described; and whether any of them reached the page's batch.
    describing: bool,
    handed: bool,
    /// Every file handed to the app this session (canonical paths).
    allowed: HashSet<PathBuf>,
    /// The app was started with files: the page opens on the player.
    launched_with_files: bool,
}

/// The files among a launch's arguments: the program's own name and switches are skipped, relative paths are
/// read against the launch's working directory, and only existing files of a type the app plays are kept.
pub fn paths_from_args(args: &[String], cwd: &Path) -> Vec<PathBuf> {
    args.iter()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(|a| {
            let p = PathBuf::from(a);
            if p.is_absolute() { p } else { cwd.join(p) }
        })
        .filter(|p| p.is_file() && formats::kind_of(p).is_some())
        .collect()
}

impl Inner {
    /// Files arrived. Those that open a burst are answered, to be handed over at once; the others wait for its end.
    fn arrive(&mut self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        self.incoming.extend(paths);
        if self.burst || self.incoming.is_empty() {
            return vec![];
        }
        self.burst = true;
        self.describing = true;
        self.handed = false;
        std::mem::take(&mut self.incoming)
    }

    /// Described files wait for the page. `first`: they open a burst; otherwise they came after its first files.
    /// Answers whether there is anything to tell the page about.
    fn wait(&mut self, items: Vec<Opened>, first: bool) -> bool {
        if first {
            self.describing = false;
            self.handed = !items.is_empty();
        }
        if items.is_empty() {
            return false;
        }
        // They join what plays only when the page has the burst's first files already.
        self.joins = !first && self.handed && (self.pending.is_empty() || self.joins);
        self.pending.extend(items);
        true
    }

    /// The burst is over: what arrived after its first files.
    fn settle(&mut self) -> Vec<PathBuf> {
        self.burst = false;
        std::mem::take(&mut self.incoming)
    }

    fn take(&mut self) -> Taken {
        Taken { items: std::mem::take(&mut self.pending), joins: std::mem::take(&mut self.joins) }
    }
}

fn canonical(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

/// Whether the engine may open this path: a file the system handed the app this session.
pub fn is_allowed(state: &OpenState, path: &str) -> bool {
    canonical(Path::new(path)).is_some_and(|p| state.inner.lock().unwrap().allowed.contains(&p))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
}

/// What the page needs to play a file: a song's tags (its file name when it has none), or a video's parsed name.
fn describe(path: &Path, id: String) -> Option<Opened> {
    let shown = path.to_string_lossy().to_string();
    match formats::kind_of(path)? {
        MediaKind::Audio => {
            let track = library::read_track(path).map(|(t, _)| t).unwrap_or_else(|| LibTrack {
                id: String::new(),
                title: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                artist: String::new(),
                album: String::new(),
                number: None,
                disc: None,
                year: None,
                duration: 0.0,
                path: shown.clone(),
                unplayable: false,
                added_at: 0,
                missing: false,
                ..Default::default()
            });
            Some(Opened::Audio(LibTrack { id, path: shown, ..track }))
        }
        MediaKind::Video => {
            let name = file_name(path);
            let parsed = parse::parse(&name);
            Some(Opened::Video(LibVideo {
                id,
                title: parsed.title,
                year: parsed.year,
                season: parsed.season,
                episode: parsed.episode,
                episode_title: parsed.episode_title,
                file_name: name,
                path: shown,
                ..Default::default()
            }))
        }
    }
}

/// Allows the files and describes them, in order (files that vanished or aren't media are left out).
fn admit(state: &OpenState, paths: &[PathBuf]) -> Vec<Opened> {
    let mut out = vec![];
    for p in paths {
        let Some(c) = canonical(p) else { continue };
        let id = format!("o{}", state.next_id.fetch_add(1, Ordering::Relaxed));
        if let Some(item) = describe(p, id) {
            state.inner.lock().unwrap().allowed.insert(c);
            out.push(item);
        }
    }
    out
}

/// Brings the main window forward, out of the taskbar if it was minimized.
pub fn raise(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Files arrived from the system. The first of a burst are handed to the page at once; what follows them, once
/// no more have come for `QUIET`.
pub fn receive(app: &AppHandle, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let state = app.state::<OpenState>();
    let first = state.inner.lock().unwrap().arrive(paths);
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<OpenState>();
        let tell = |items: Vec<Opened>, first: bool| {
            if state.inner.lock().unwrap().wait(items, first) {
                let _ = app.emit_to("main", EVENT, ());
                raise(&app);
            }
        };
        if !first.is_empty() {
            tell(admit(&state, &first), true);
        }
        std::thread::sleep(QUIET);
        if state.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        // What follows never overtakes the burst's first files (a disk that sleeps makes describing them slow).
        let patience = std::time::Instant::now();
        while state.inner.lock().unwrap().describing && patience.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let rest = state.inner.lock().unwrap().settle();
        tell(admit(&state, &rest), false);
    });
}

/// At a cold start: the files on the command line.
pub fn receive_launch(app: &AppHandle) {
    let args: Vec<String> = std::env::args().collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    let paths = paths_from_args(&args, &cwd);
    if !paths.is_empty() {
        app.state::<OpenState>().inner.lock().unwrap().launched_with_files = true;
        receive(app, paths);
    }
}

/// The window opens again in an app that went on without it (host mode): as at a start, with files or without.
pub fn begin(app: &AppHandle, with_files: bool) {
    app.state::<OpenState>().inner.lock().unwrap().launched_with_files = with_files;
}

/// Whether the app was started with files (they arrive a moment later): the page then opens on the player.
#[tauri::command]
pub fn open_launched(state: tauri::State<'_, OpenState>) -> bool {
    state.inner.lock().unwrap().launched_with_files
}

/// The opened files waiting for the page, emptied by the call.
#[tauri::command]
pub fn open_take(state: tauri::State<'_, OpenState>) -> Taken {
    state.inner.lock().unwrap().take()
}

/// An opened song's cover (its embedded picture, or a cover image beside it) as a small JPEG data URL, or nothing.
/// Only for files the system handed the app: songs in the library get theirs by album.
#[tauri::command]
pub async fn open_cover(app: AppHandle, path: String) -> Result<Option<String>, String> {
    if !is_allowed(&app.state::<OpenState>(), &path) {
        return Ok(None);
    }
    library::cover_url(vec![PathBuf::from(path)]).await
}

/// The Open dialog: the files picked, allowed and described; empty when cancelled.
#[tauri::command]
pub async fn open_pick(app: AppHandle, title: String, audio_label: String, video_label: String) -> Result<Vec<Opened>, String> {
    use tauri_plugin_dialog::DialogExt;
    if let Some(lines) = crate::import::scripted_pick() {
        let paths: Vec<PathBuf> = lines.iter().map(PathBuf::from).collect();
        return Ok(admit(&app.state::<OpenState>(), &paths));
    }
    let audio = formats::extensions(MediaKind::Audio);
    let video = formats::extensions(MediaKind::Video);
    let all: Vec<&str> = audio.iter().chain(video.iter()).copied().collect();
    // In Big Picture a dialog would lie under the window: nothing is picked (the page hides what asks for one).
    if crate::tv::is_on(&app) {
        return Ok(vec![]);
    }
    let picked = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(format!("{audio_label} · {video_label}"), &all)
        .add_filter(audio_label, &audio)
        .add_filter(video_label, &video)
        .blocking_pick_files();
    let paths: Vec<PathBuf> = picked.unwrap_or_default().into_iter().filter_map(|f| f.into_path().ok()).collect();
    Ok(admit(&app.state::<OpenState>(), &paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pastel-open-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn keeps_existing_media_files_and_reads_relative_paths_against_the_launch_folder() {
        let d = temp_dir("args");
        for f in ["a song.mp3", "Movie (2019).mkv", "notes.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let args: Vec<String> = ["app.exe", "--flag", "a song.mp3", "notes.txt", "missing.mkv"]
            .iter()
            .map(|s| s.to_string())
            .chain([d.join("Movie (2019).mkv").to_string_lossy().to_string()])
            .collect();
        let got = paths_from_args(&args, &d);
        assert_eq!(got, vec![d.join("a song.mp3"), d.join("Movie (2019).mkv")]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_first_files_of_a_burst_go_at_once_and_what_follows_joins_them() {
        let d = temp_dir("burst");
        let file = |name: &str| {
            let p = d.join(name);
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let (one, two, three) = (file("One (2001).mkv"), file("Two (2002).mkv"), file("Three (2003).mkv"));
        let state = OpenState::default();
        let mut inner = Inner::default();
        // Explorer's first process: its file is handed over at once
        let first = inner.arrive(vec![one.clone()]);
        assert_eq!(first, vec![one.clone()]);
        assert!(inner.wait(admit(&state, &first), true));
        let taken = inner.take();
        assert_eq!((taken.items.len(), taken.joins), (1, false));
        // The others, a few milliseconds apart: they wait for the burst's end, then join
        assert!(inner.arrive(vec![two.clone()]).is_empty());
        assert!(inner.arrive(vec![three.clone()]).is_empty());
        let rest = inner.settle();
        assert_eq!(rest, vec![two.clone(), three.clone()]);
        assert!(inner.wait(admit(&state, &rest), false));
        let taken = inner.take();
        assert_eq!((taken.items.len(), taken.joins), (2, true));
        assert!(inner.take().items.is_empty(), "taken once");
        // The next burst starts over: several files in one arrival (a drop, a command line) all go at once
        let first = inner.arrive(vec![two.clone(), three.clone()]);
        assert_eq!(first.len(), 2);
        assert!(inner.wait(admit(&state, &first), true));
        assert!(!inner.take().joins);
        assert!(inner.settle().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_follows_plays_by_itself_when_the_page_has_nothing_of_the_burst() {
        let d = temp_dir("burst-alone");
        let film = d.join("One (2001).mkv");
        std::fs::write(&film, b"x").unwrap();
        let state = OpenState::default();
        // The first file is gone by the time it is described: what follows is not said to join anything
        let mut inner = Inner::default();
        let first = inner.arrive(vec![d.join("gone.mkv")]);
        assert!(!inner.wait(admit(&state, &first), true));
        inner.arrive(vec![film.clone()]);
        let rest = inner.settle();
        assert!(inner.wait(admit(&state, &rest), false));
        assert!(!inner.take().joins);
        // The page was not ready for the first files: they and what follows are taken together, as one batch
        let mut inner = Inner::default();
        let first = inner.arrive(vec![film.clone()]);
        assert!(inner.wait(admit(&state, &first), true));
        inner.arrive(vec![film.clone()]);
        let rest = inner.settle();
        assert!(inner.wait(admit(&state, &rest), false));
        let taken = inner.take();
        assert_eq!((taken.items.len(), taken.joins), (2, false));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn admits_only_described_files_and_allows_exactly_those() {
        let d = temp_dir("admit");
        let video = d.join("Some.Film.2019.1080p.BluRay.x265.mkv");
        let song = d.join("Untagged song.mp3");
        std::fs::write(&video, b"x").unwrap();
        std::fs::write(&song, b"not really audio").unwrap();
        let state = OpenState::default();
        let items = admit(&state, &[video.clone(), song.clone(), d.join("gone.mp4")]);
        assert_eq!(items.len(), 2);
        match &items[0] {
            Opened::Video(v) => {
                assert_eq!(v.title, "Some Film");
                assert_eq!(v.year, Some(2019));
            }
            other => panic!("expected a video, got {other:?}"),
        }
        match &items[1] {
            Opened::Audio(t) => assert_eq!(t.title, "Untagged song"),
            other => panic!("expected a song, got {other:?}"),
        }
        assert!(is_allowed(&state, &video.to_string_lossy()));
        assert!(is_allowed(&state, &song.to_string_lossy()));
        assert!(!is_allowed(&state, &d.join("other.mkv").to_string_lossy()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
