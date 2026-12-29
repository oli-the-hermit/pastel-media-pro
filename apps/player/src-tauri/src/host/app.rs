//! Host mode in the app: the start without a window, the library and pictures it answers with, the window that opens
//! when the person starts the app while it hosts, and the end.
//!
//! - `--host` starts the app as the host. Its password is `PASTEL_HOST_PASSWORD`; without one it does not start.
//!   `PASTEL_HOST_PORT` (3320), `PASTEL_HOST_NAMES` (names it may be asked by, comma-separated) and
//!   `PASTEL_HOST_PAGE` (the page's folder; `web` beside the app) are read as it starts.
//! - Any other launch while it hosts opens the app's window; closing that window leaves the host answering.
//! - `--host-stop` ends the hosting. A window that is open stays, as the app it is without a host.
//!
//! What happens is written to `host.log` beside the library: an installed app has no console to say it in.

use super::{cover, server, Account, Host, Settings, Source};
use crate::library::{self, Library};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::block_on;
use tauri::utils::config::WindowConfig;
use tauri::{AppHandle, Context, Manager, WebviewWindowBuilder};

const PORT: u16 = 3320;
/// The log is begun anew past this size; the one before is kept.
const LOG_BYTES: u64 = 1_000_000;

/// What a launch asks of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asked {
    Start,
    Stop,
}

/// What a launch's arguments ask of the host; nothing for a launch of the app itself.
pub fn asked_in(args: &[String]) -> Option<Asked> {
    let has = |switch: &str| args.iter().skip(1).any(|a| a.eq_ignore_ascii_case(switch));
    match (has("--host-stop"), has("--host")) {
        (true, _) => Some(Asked::Stop),
        (_, true) => Some(Asked::Start),
        _ => None,
    }
}

#[derive(Default)]
pub struct Hosting {
    on: Arc<AtomicBool>,
    /// The main window as the app's configuration has it, to open it later.
    window: Mutex<Option<WindowConfig>>,
    /// Held while the window is made or what it leaves is cleared away: one of these at a time. Never waited for on
    /// the window's thread, which has to make the window.
    changing: Mutex<()>,
    /// A window was closed, and what it left is still there.
    left: AtomicBool,
}

/// Whether this app answers browsers right now.
pub fn is_on(app: &AppHandle) -> bool {
    app.state::<Hosting>().on.load(Ordering::SeqCst)
}

/// A start as the host, before the app is made.
pub struct Launch {
    settings: Result<Settings, String>,
    window: Option<WindowConfig>,
}

impl Launch {
    /// Takes the windows out of the app's configuration, so none is made, and reads the settings. The password
    /// leaves the environment, which every program this one starts would get a copy of.
    pub fn take(context: &mut Context) -> Launch {
        let windows = std::mem::take(&mut context.config_mut().app.windows);
        let settings = settings(|name| std::env::var(name).ok(), &beside_the_app());
        std::env::remove_var("PASTEL_HOST_PASSWORD");
        Launch { settings, window: windows.into_iter().find(|w| w.label == "main") }
    }
}

fn beside_the_app() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("web"))).unwrap_or_else(|| "web".into())
}

fn settings(var: impl Fn(&str) -> Option<String>, page: &Path) -> Result<Settings, String> {
    let said = |name: &str| var(name).filter(|v| !v.trim().is_empty());
    let port = match said("PASTEL_HOST_PORT") {
        None => PORT,
        Some(text) => text.trim().parse().ok().filter(|p| *p != 0).ok_or("PASTEL_HOST_PORT is not the number of a port")?,
    };
    let page = said("PASTEL_HOST_PAGE").map_or_else(|| page.to_path_buf(), PathBuf::from);
    if !page.join("index.html").is_file() {
        return Err(format!("the page is not in {} (PASTEL_HOST_PAGE names its folder)", page.display()));
    }
    Ok(Settings {
        password: said("PASTEL_HOST_PASSWORD").ok_or("set PASTEL_HOST_PASSWORD to the password the log-in page asks for")?,
        port,
        names: said("PASTEL_HOST_NAMES").unwrap_or_default().split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect(),
        page,
    })
}

/// The app's own library and pictures.
struct Desk {
    app: AppHandle,
    /// Held while the library is read (`cover::of`).
    reading: Mutex<()>,
}

impl cover::Shelf for Desk {
    fn changes(&self) -> u64 {
        library::changes(&self.app)
    }

    fn has(&self, album: &str) -> bool {
        library::album_named(&self.app, album).is_some()
    }

    fn read(&self, album: &str) -> Result<bool, String> {
        Ok(block_on(library::library_get(self.app.clone()))?.albums.iter().any(|a| a.id == album))
    }

    fn cover(&self, album: &str) -> Result<Option<String>, String> {
        block_on(library::library_cover(self.app.clone(), self.app.state(), album.to_string()))
    }
}

impl Source for Desk {
    fn library(&self, _: &Account) -> Result<Library, String> {
        let _one = self.reading.lock().unwrap();
        block_on(library::library_get(self.app.clone()))
    }

    fn cover(&self, _: &Account, album: &str) -> Result<Option<String>, String> {
        cover::of(self, &self.reading, album)
    }

    fn picture(&self, _: &Account, name: &str) -> Option<(Vec<u8>, &'static str)> {
        crate::art::answer(&self.app, name)
    }
}

/// Starts answering. When it can't, the log says why and the app ends: it has no window to say it in.
pub fn start(app: &AppHandle, launch: Launch) {
    let log = log_file(app);
    let ready = launch.settings.and_then(|settings| {
        let listener = server::bind(settings.port).map_err(|e| format!("port {} could not be opened: {e}", settings.port))?;
        let host = Host::new(&settings, Box::new(Desk { app: app.clone(), reading: Mutex::default() }), Box::new(log.clone()))?;
        Ok((settings.port, listener, host))
    });
    let (port, listener, host) = match ready {
        Ok(ready) => ready,
        Err(why) => {
            log(&format!("the host did not start: {why}"));
            std::process::exit(1);
        }
    };
    let hosting = app.state::<Hosting>();
    *hosting.window.lock().unwrap() = launch.window;
    hosting.on.store(true, Ordering::SeqCst);
    log(&format!("the host started: http://127.0.0.1:{port}"));
    let on = hosting.on.clone();
    std::thread::spawn(move || server::run(listener, Arc::new(host), on));
}

/// Another launch asked something of the host. Whether it did: such a launch opens nothing.
pub fn relayed(app: &AppHandle, args: &[String]) -> bool {
    let Some(asked) = asked_in(args) else { return false };
    match (asked, is_on(app)) {
        (Asked::Start, true) => log_file(app)("the host was started again: it runs already"),
        (Asked::Start, false) => log_file(app)("the host did not start: the app is open; close it and start the host again"),
        (Asked::Stop, true) => {
            app.state::<Hosting>().on.store(false, Ordering::SeqCst);
            log_file(app)("the host was stopped");
            if app.webview_windows().is_empty() {
                app.exit(0);
            }
        }
        (Asked::Stop, false) => {}
    }
    true
}

/// Does something on the window's thread, after everything that thread is doing, and waits until it is done.
fn on_window_thread(app: &AppHandle, what: impl FnOnce(&AppHandle) + Send + 'static) {
    let (done, is_done) = std::sync::mpsc::channel();
    let own = app.clone();
    let asked = app.run_on_main_thread(move || {
        what(&own);
        let _ = done.send(());
    });
    if asked.is_ok() {
        let _ = is_done.recv();
    }
}

/// The app was started while it hosts: its window opens as at a start, or comes forward. `big` is whether that launch
/// asks for Big Picture, `files` whether it came with files. Not on the window's own thread, which has to make it.
pub fn show_window(app: &AppHandle, big: bool, files: bool) {
    if !is_on(app) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let hosting = app.state::<Hosting>();
        let _one = hosting.changing.lock().unwrap();
        if app.get_webview_window("main").is_none() {
            let Some(config) = hosting.window.lock().unwrap().clone() else { return };
            // A window that is being closed is gone before `window_closed` hears of it, on its thread.
            on_window_thread(&app, |_| {});
            clear_away(&app);
            crate::open::begin(&app, files);
            crate::tv::begin(&app, big);
            // A start of the app checks the folders for changes; so does this one.
            app.state::<crate::import::ImportState>().rescanned.store(false, Ordering::SeqCst);
            if let Err(e) = WebviewWindowBuilder::from_config(&app, &config).and_then(|w| w.build()) {
                crate::tv::window_gone(&app);
                return log_file(&app)(&format!("the window could not be opened: {e}"));
            }
            // As at a start: on the window's thread, before any file is asked for (engine.rs).
            on_window_thread(&app, crate::engine::start);
        }
        crate::open::raise(&app);
    });
}

/// The main window was closed. While hosting the app goes on without it, and what ends with the app ends here: the
/// mini player, what plays, Big Picture, and hidden titles that were shown. Whether it did.
pub fn window_closed(app: &AppHandle) -> bool {
    if !is_on(app) {
        return false;
    }
    app.webview_windows().values().filter(|w| w.label() != "main").for_each(|w| drop(w.close()));
    app.state::<Hosting>().left.store(true, Ordering::SeqCst);
    crate::tv::window_gone(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let hosting = app.state::<Hosting>();
        let _one = hosting.changing.lock().unwrap();
        clear_away(&app);
    });
    true
}

/// Clears away what a closed window left, once: before the next window is made, whichever thread comes first. Only
/// with `changing` held. Its engine takes a moment to end, which nothing waits for.
fn clear_away(app: &AppHandle) {
    if app.state::<Hosting>().left.swap(false, Ordering::SeqCst) {
        crate::privacy::shut(app);
        crate::tv::begin(app, false);
        std::thread::spawn(crate::engine::take(app));
    }
}

/// Writes to `host.log`, with the time (UTC).
fn log_file(app: &AppHandle) -> impl Fn(&str) + Clone + Send + Sync + 'static {
    static WRITING: Mutex<()> = Mutex::new(());
    let path = app.path().app_data_dir().ok().map(|dir| dir.join("host.log"));
    move |what: &str| {
        let line = format!("{} {what}\n", stamp(crate::db::now()));
        let _ = std::io::stderr().write_all(line.as_bytes());
        let Some(path) = &path else { return };
        let _one = WRITING.lock().unwrap();
        if std::fs::metadata(path).is_ok_and(|m| m.len() > LOG_BYTES) {
            let _ = std::fs::rename(path, path.with_extension("old.log"));
        }
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| f.write_all(line.as_bytes()));
    }
}

/// Seconds since 1970 as "2026-12-29T12:08:05Z".
fn stamp(at: i64) -> String {
    let (day, second) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    // Days to a date of the Gregorian calendar, in years that begin in March: the leap day is then a year's last.
    let days = day + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let date = of_year - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 { from_march + 3 } else { from_march - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}Z", second / 3600, second / 60 % 60, second % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_a_launch_with_the_switch_is_the_host_s() {
        assert_eq!(asked_in(&args(&["app.exe"])), None);
        assert_eq!(asked_in(&args(&["app.exe", "film.mkv", "--big-picture", "--hosts"])), None);
        assert_eq!(asked_in(&args(&["--host"])), None, "the program's own name");
        assert_eq!(asked_in(&args(&["app.exe", "--host"])), Some(Asked::Start));
        assert_eq!(asked_in(&args(&["app.exe", "--Host-Stop"])), Some(Asked::Stop));
        assert_eq!(asked_in(&args(&["app.exe", "--host", "--host-stop"])), Some(Asked::Stop));
    }

    #[test]
    fn the_host_does_not_start_without_a_password_or_a_page() {
        let page = std::env::temp_dir().join(format!("pmp-host-settings-{}", std::process::id()));
        std::fs::create_dir_all(&page).unwrap();
        std::fs::write(page.join("index.html"), "the page").unwrap();
        let read = |vars: &[(&str, &str)], page: &Path| settings(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string()), page);
        let password = ("PASTEL_HOST_PASSWORD", "correct horse");

        assert!(read(&[], &page).unwrap_err().contains("PASTEL_HOST_PASSWORD"));
        assert!(read(&[("PASTEL_HOST_PASSWORD", "")], &page).unwrap_err().contains("PASTEL_HOST_PASSWORD"));
        assert!(read(&[password], &page.join("nowhere")).unwrap_err().contains("PASTEL_HOST_PAGE"));
        for port in ["0", "70000", "http"] {
            assert!(read(&[password, ("PASTEL_HOST_PORT", port)], &page).unwrap_err().contains("PASTEL_HOST_PORT"));
        }
        assert_eq!(read(&[password], &page), Ok(Settings { password: "correct horse".into(), port: 3320, names: vec![], page: page.clone() }));
        let said = [password, ("PASTEL_HOST_PORT", "4000"), ("PASTEL_HOST_NAMES", "pc.tail.ts.net, ,pc:8443"), ("PASTEL_HOST_PAGE", page.to_str().unwrap())];
        assert_eq!(read(&said, Path::new("nowhere")), Ok(Settings { password: "correct horse".into(), port: 4000, names: vec!["pc.tail.ts.net".into(), "pc:8443".into()], page: page.clone() }));
        std::fs::remove_dir_all(page).ok();
    }

    #[test]
    fn a_time_is_written_as_a_date() {
        assert_eq!(stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(stamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(stamp(1_798_546_085), "2026-12-29T12:08:05Z");
        assert_eq!(stamp(1_798_761_599), "2026-12-31T23:59:59Z");
    }
}
