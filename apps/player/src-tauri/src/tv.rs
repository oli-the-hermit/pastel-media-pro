//! Big Picture: the main window over the whole screen, above every other window, with everything in it drawn larger
//! (Plan 8, Round M). The page decides when (its button, F11, its settings, a controller that wakes); this does it to
//! the window, and says when a launch asked for it:
//! - `--big-picture` on the command line at a cold start (`tv_state` tells the page once);
//! - `--big-picture` on a launch while the app already runs: the page is told with the `tv://enter` event. On
//!   Windows that second launch does not end at once: it stays until the app closes (`waiting`), because a program
//!   that starts the app for a TV (Sunshine) takes the end of what it started for the end of the app. In an app
//!   that hosts (`host`), that launch opens the window, and stays until the window closes: the app itself goes on.
//!
//! The video is a child of the window (engine.rs) and its place is given as shares of the window, so it follows.

use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// The switch that asks for Big Picture.
pub const SWITCH: &str = "--big-picture";
/// Tells the page to enter Big Picture: a launch asked for it while the app was running.
pub const EVENT: &str = "tv://enter";
/// How much larger everything is drawn, in percent: the sizes the settings offer.
pub const SIZES: [u32; 3] = [100, 125, 150];
/// How often the screen is looked at while Big Picture is on: its resolution changes when a stream starts.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// A screen's place and size, in its own pixels.
type Screen = (i32, i32, u32, u32);

#[derive(Default)]
pub struct Tv {
    inner: Mutex<Inner>,
    /// Lets the launches that wait go (`waiting::keep`).
    #[cfg(windows)]
    let_go: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

#[derive(Default)]
struct Inner {
    on: bool,
    size: u32,
    /// The launch asked for Big Picture, and the page has not been told yet.
    asked: bool,
    /// The screen the window was fitted to.
    fitted: Option<Screen>,
    /// The thread that looks at the screen runs.
    looking: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TvState {
    pub on: bool,
    /// In percent: 100, 125 or 150.
    pub size: u32,
    /// The launch asked for Big Picture (told once).
    pub asked: bool,
}

/// Whether a launch's arguments ask for Big Picture.
pub fn asked_in(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a.eq_ignore_ascii_case(SWITCH))
}

/// Whether a launch's arguments are switches only: nothing to open.
pub fn only_switches(args: &[String]) -> bool {
    args.iter().skip(1).all(|a| a.starts_with('-'))
}

/// The size nearest to the one asked among those offered.
pub fn fit_size(percent: u32) -> u32 {
    SIZES.into_iter().min_by_key(|s| s.abs_diff(percent)).unwrap_or(100)
}

/// Whether Big Picture is on: nothing may open another window then, it would lie under this one.
pub fn is_on(app: &AppHandle) -> bool {
    app.try_state::<Tv>().is_some_and(|tv| tv.inner.lock().unwrap().on)
}

/// At a cold start: remembers that the command line asked for Big Picture.
pub fn receive_launch(app: &AppHandle) {
    let args: Vec<String> = std::env::args().collect();
    app.state::<Tv>().inner.lock().unwrap().asked = asked_in(&args);
}

/// The window opens again in an app that went on without it, or was closed there (host mode): not in Big Picture,
/// and with a launch's asking for it to tell the page.
pub fn begin(app: &AppHandle, asked: bool) {
    let tv = app.state::<Tv>();
    let mut inner = tv.inner.lock().unwrap();
    (inner.on, inner.asked, inner.fitted) = (false, asked, None);
}

/// The window is gone and the app goes on without it (host mode): the launches that asked for Big Picture and wait
/// (`waiting`) end, as they do when the app closes.
pub fn window_gone(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(let_go) = &*app.state::<Tv>().let_go.lock().unwrap() {
        let _ = let_go.send(());
    }
    #[cfg(not(windows))]
    let _ = app;
}

/// A launch asked for Big Picture while the app runs: the window comes forward and the page is told.
pub fn ask(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit_to("main", EVENT, ());
}

fn screen_of(win: &WebviewWindow) -> Option<Screen> {
    let m = win.current_monitor().ok()??;
    Some((m.position().x, m.position().y, m.size().width, m.size().height))
}

/// Windows: the window is put above every other one and made the one in use, on the window's own thread, so after
/// the changes asked of it before this. `set_always_on_top` alone is not enough: the window library does nothing
/// when it believes the window is on top already, and it never makes the window the active one, which is when the
/// taskbar looks again at whether the window in front covers the whole screen.
#[cfg(windows)]
fn claim_top(win: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, SetWindowPos, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE};
    let Ok(hwnd) = win.hwnd() else { return };
    let hwnd = hwnd.0 as isize;
    let _ = win.run_on_main_thread(move || unsafe {
        SetWindowPos(hwnd as HWND, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(hwnd as HWND);
    });
}

#[cfg(not(windows))]
fn claim_top(_win: &WebviewWindow) {}

/// Does it to the window: over the whole screen and above the others, or back as it was.
fn apply(win: &WebviewWindow, on: bool, size: u32) -> Result<(), String> {
    let e = |e: tauri::Error| e.to_string();
    if on {
        win.unminimize().map_err(e)?;
        win.set_fullscreen(true).map_err(e)?;
        win.set_always_on_top(true).map_err(e)?;
        win.set_zoom(f64::from(size) / 100.0).map_err(e)?;
        let _ = win.set_focus();
        // Every time it is entered, not only the first (the user's report of 2026-12-07: entered a second time, the
        // window lay under the taskbar).
        claim_top(win);
    } else {
        win.set_zoom(1.0).map_err(e)?;
        win.set_always_on_top(false).map_err(e)?;
        win.set_fullscreen(false).map_err(e)?;
    }
    Ok(())
}

/// Whether the window has to be fitted again: the screen is not the one it was fitted to.
fn changed(fitted: Option<Screen>, now: Screen) -> bool {
    fitted != Some(now)
}

/// While Big Picture is on: when the screen changed (a stream to a TV sets its own resolution as it starts), the
/// window is laid over all of it again, and a window that lost full screen gets it back.
fn look(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(LOOK_EVERY);
        let tv = app.state::<Tv>();
        let (size, fitted) = {
            let mut inner = tv.inner.lock().unwrap();
            if !inner.on {
                inner.looking = false;
                return;
            }
            (inner.size, inner.fitted)
        };
        let Some(win) = app.get_webview_window("main") else { continue };
        if win.is_minimized().unwrap_or(false) {
            continue;
        }
        let Some(now) = screen_of(&win) else { continue };
        let full = win.is_fullscreen().unwrap_or(true);
        if full && !changed(fitted, now) {
            continue;
        }
        if !full {
            let _ = win.set_fullscreen(true);
            let _ = win.set_always_on_top(true);
            claim_top(&win);
        }
        let _ = win.set_position(PhysicalPosition::new(now.0, now.1));
        let _ = win.set_size(PhysicalSize::new(now.2, now.3));
        let _ = win.set_zoom(f64::from(size) / 100.0);
        // Only while it is still on: it may have been left meanwhile.
        let mut inner = tv.inner.lock().unwrap();
        if inner.on {
            inner.fitted = Some(now);
        }
    });
}

fn state_of(inner: &Inner) -> TvState {
    TvState { on: inner.on, size: if inner.size == 0 { 100 } else { inner.size }, asked: inner.asked }
}

/// Whether Big Picture is on, and whether the launch asked for it. The asking is told once.
#[tauri::command]
pub fn tv_state(tv: tauri::State<'_, Tv>) -> TvState {
    let mut inner = tv.inner.lock().unwrap();
    let state = state_of(&inner);
    inner.asked = false;
    state
}

/// Enters or leaves Big Picture, at this size (in percent; the nearest of those offered is taken). Without a window
/// (the browser bridge) only what was asked is kept.
#[tauri::command]
pub async fn tv_set(app: AppHandle, on: bool, size: u32) -> Result<TvState, String> {
    let size = fit_size(size);
    let win = app.get_webview_window("main");
    if let Some(win) = &win {
        apply(win, on, size)?;
    }
    let tv = app.state::<Tv>();
    let (state, start) = {
        let mut inner = tv.inner.lock().unwrap();
        inner.on = on;
        inner.size = size;
        inner.fitted = if on { win.as_ref().and_then(screen_of) } else { None };
        let start = on && win.is_some() && !inner.looking;
        if start {
            inner.looking = true;
        }
        (state_of(&inner), start)
    };
    if start {
        look(app.clone());
    }
    Ok(state)
}

/// Windows: a launch with `--big-picture` while the app runs asks the running app and then stays until that app
/// closes. Two named things of the system carry it, both with the app's identifier in their names, so a test build
/// and the installed app never meet: a mutex the running app holds for as long as it lives (or, while it hosts, lets
/// go of for a moment as its window closes), and an event that asks.
#[cfg(windows)]
pub mod waiting {
    use std::ffi::c_void;
    use std::sync::mpsc::{channel, Receiver};
    use tauri::Manager;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, ReleaseMutex, SetEvent, WaitForSingleObject, INFINITE};

    /// The right to wait for a thing of the system, and the right to set an event.
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    const WAIT_OBJECT_0: u32 = 0;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn alive_name(identifier: &str) -> String {
        format!("Local\\{identifier}-big-picture-alive")
    }

    pub fn ask_name(identifier: &str) -> String {
        format!("Local\\{identifier}-big-picture-ask")
    }

    /// Takes the mutex and keeps it until the thread that called ends. Returns the handle, or null.
    pub fn take(name: &str) -> *mut c_void {
        unsafe { CreateMutexW(std::ptr::null(), 1, wide(name).as_ptr()) }
    }

    /// Holds the mutex on this thread for as long as the app lives. At each `let_go` whoever waits for it gets it,
    /// one after the other, and then it is taken back, for those who come later.
    pub fn keep(name: &str, let_go: Receiver<()>) {
        let mutex = take(name);
        if mutex.is_null() {
            return;
        }
        for () in let_go {
            unsafe {
                ReleaseMutex(mutex);
                WaitForSingleObject(mutex, INFINITE);
            }
        }
        // The mutex belongs to this thread: it never ends.
        loop {
            std::thread::park();
        }
    }

    /// Calls `asked` every time someone sets the event; never returns while the event can be made.
    pub fn listen(name: &str, asked: impl Fn()) {
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(name).as_ptr()) };
        if event.is_null() {
            return;
        }
        while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
            asked();
        }
    }

    /// Sets the event. Whether someone listens.
    pub fn signal(name: &str) -> bool {
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr()) };
        if event.is_null() {
            return false;
        }
        let set = unsafe { SetEvent(event) } != 0;
        unsafe { CloseHandle(event) };
        set
    }

    /// Waits until whoever holds the mutex is gone. `false` at once when nobody holds it; `found` runs once it is
    /// known that someone does, before the wait.
    pub fn until_gone(name: &str, found: impl FnOnce()) -> bool {
        let mutex = unsafe { OpenMutexW(SYNCHRONIZE, 0, wide(name).as_ptr()) };
        if mutex.is_null() {
            return false;
        }
        found();
        // It comes back when the holder's thread ended (the mutex is then ours, abandoned) or let it go.
        unsafe {
            WaitForSingleObject(mutex, INFINITE);
            ReleaseMutex(mutex);
            CloseHandle(mutex);
        }
        true
    }

    /// The running app: holds the mutex for as long as it lives, and enters Big Picture when asked.
    pub fn hold(app: &tauri::AppHandle) {
        let identifier = app.config().identifier.clone();
        let alive = alive_name(&identifier);
        let (let_go, is_let_go) = channel();
        *app.state::<super::Tv>().let_go.lock().unwrap() = Some(let_go);
        std::thread::spawn(move || keep(&alive, is_let_go));
        let app = app.clone();
        std::thread::spawn(move || {
            listen(&ask_name(&identifier), || {
                // Without a window (host mode) one is opened, in Big Picture.
                crate::host::show_window(&app, true, false);
                super::ask(&app);
            })
        });
    }

    /// A launch that asks for Big Picture and has nothing to open: when the app already runs, asks it and stays
    /// until it closes (its window, while it hosts). `false` when no app runs (this launch then becomes the app).
    pub fn join(identifier: &str) -> bool {
        until_gone(&alive_name(identifier), || {
            signal(&ask_name(identifier));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_switch_is_found_among_a_launch_s_arguments_but_not_in_the_program_s_own_name() {
        assert!(asked_in(&args(&["app.exe", "--big-picture"])));
        assert!(asked_in(&args(&["app.exe", "film.mkv", "--Big-Picture"])));
        assert!(!asked_in(&args(&["app.exe", "film.mkv"])));
        assert!(!asked_in(&args(&["--big-picture"])));
    }

    #[test]
    fn a_launch_with_a_file_is_not_switches_only() {
        assert!(only_switches(&args(&["app.exe", "--big-picture"])));
        assert!(only_switches(&args(&["app.exe"])));
        assert!(!only_switches(&args(&["app.exe", "--big-picture", "film.mkv"])));
    }

    #[test]
    fn a_size_that_is_not_offered_becomes_the_nearest_one() {
        assert_eq!(fit_size(100), 100);
        assert_eq!(fit_size(125), 125);
        assert_eq!(fit_size(150), 150);
        assert_eq!(fit_size(0), 100);
        assert_eq!(fit_size(140), 150);
        assert_eq!(fit_size(400), 150);
    }

    #[test]
    fn the_window_is_fitted_again_only_when_the_screen_is_another_one() {
        let hd = (0, 0, 1920, 1080);
        assert!(changed(None, hd));
        assert!(!changed(Some(hd), hd));
        assert!(changed(Some(hd), (0, 0, 3840, 2160)));
        assert!(changed(Some(hd), (1920, 0, 1920, 1080)));
    }

    #[test]
    fn the_asking_of_a_launch_is_told_once() {
        let tv = Tv::default();
        tv.inner.lock().unwrap().asked = true;
        let first = {
            let mut inner = tv.inner.lock().unwrap();
            let s = state_of(&inner);
            inner.asked = false;
            s
        };
        assert_eq!(first, TvState { on: false, size: 100, asked: true });
        assert!(!state_of(&tv.inner.lock().unwrap()).asked);
    }

    #[cfg(windows)]
    #[test]
    fn a_second_launch_asks_the_running_app_and_stays_until_it_is_gone() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{mpsc, Arc};
        let id = format!("pastel-test-{}", std::process::id());
        let (alive, asking) = (waiting::alive_name(&id), waiting::ask_name(&id));

        // No app runs: nothing to wait for, nobody to ask.
        assert!(!waiting::until_gone(&alive, || panic!("nobody holds it")));
        assert!(!waiting::signal(&asking));

        // The app: holds the mutex until told to end, and counts what it is asked.
        let asked = Arc::new(AtomicUsize::new(0));
        let (ready, is_ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let name = alive.clone();
        let app = std::thread::spawn(move || {
            assert!(!waiting::take(&name).is_null());
            ready.send(()).unwrap();
            let _ = ended.recv();
        });
        let (count, name) = (asked.clone(), asking.clone());
        std::thread::spawn(move || waiting::listen(&name, || { count.fetch_add(1, Ordering::SeqCst); }));
        is_ready.recv().unwrap();
        while !waiting::signal(&asking) {
            std::thread::sleep(Duration::from_millis(5));
        }

        // The second launch: asks, and comes back only once the app's thread has ended.
        let (gone, is_gone) = mpsc::channel();
        let (a, b) = (alive.clone(), asking.clone());
        std::thread::spawn(move || {
            let waited = waiting::until_gone(&a, || { waiting::signal(&b); });
            gone.send(waited).unwrap();
        });
        assert!(is_gone.recv_timeout(Duration::from_millis(300)).is_err(), "it must wait while the app lives");
        assert!(asked.load(Ordering::SeqCst) >= 1);
        end.send(()).unwrap();
        app.join().unwrap();
        assert_eq!(is_gone.recv_timeout(Duration::from_secs(5)), Ok(true));
    }
    #[cfg(windows)]
    #[test]
    fn launches_that_wait_are_let_go_when_the_window_closes_and_the_next_one_waits_again() {
        use std::sync::mpsc;
        let name = waiting::alive_name(&format!("pastel-test-window-{}", std::process::id()));
        let wait = || {
            let (gone, is_gone) = mpsc::channel();
            let name = name.clone();
            std::thread::spawn(move || gone.send(waiting::until_gone(&name, || {})));
            is_gone
        };
        let moment = Duration::from_millis(300);
        let still = |launch: &mpsc::Receiver<bool>| launch.recv_timeout(moment) == Err(mpsc::RecvTimeoutError::Timeout);

        let (let_go, is_let_go) = mpsc::channel();
        let app = name.clone();
        std::thread::spawn(move || waiting::keep(&app, is_let_go));
        // Until the app holds the mutex there is nothing to wait for.
        let first = loop {
            let launch = wait();
            if still(&launch) {
                break launch;
            }
        };
        let second = wait();
        assert!(still(&second) && still(&first), "both wait while the window is open");
        let_go.send(()).unwrap();
        assert_eq!([&first, &second].map(|l| l.recv_timeout(Duration::from_secs(5))), [Ok(true), Ok(true)]);

        std::thread::sleep(moment);
        let third = wait();
        assert!(still(&third), "the app goes on: the next launch waits for the next window");
        let_go.send(()).unwrap();
        assert_eq!(third.recv_timeout(Duration::from_secs(5)), Ok(true));
    }
}
