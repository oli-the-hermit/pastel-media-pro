//! The playback engine: libmpv, loaded at run time, drawing into the main window behind the transparent page
//! (spikes S1 and S7). The app starts without the DLL; the engine is created on the first `engine_load`.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Told to the page when the file that was asked for shows its first frame (with the file's path), so it need not
/// wait for its next look at the engine.
pub const PICTURE_EVENT: &str = "engine://picture";

/// A file picked up where it was left starts at the key frame before that point, which costs no decoding. A
/// file with key frames further apart than this many seconds is then sought to the point itself, as before.
const KEY_FRAME_BACK: f64 = 10.0;

#[cfg(windows)]
pub(crate) mod mpv {
    use libloading::Library;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::mem::ManuallyDrop;

    pub struct Mpv {
        h: *mut c_void,
        command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
        set_prop: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
        get_prop: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
        free: unsafe extern "C" fn(*mut c_void),
        wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *const Event,
        error_string: unsafe extern "C" fn(c_int) -> *const c_char,
        terminate: unsafe extern "C" fn(*mut c_void),
    }

    /// Where an engine puts its picture.
    pub enum Output<'a> {
        /// The app's window: the player.
        Window(isize),
        /// Nowhere, and no sound either: reading what is in a file (`details.rs`), and the tests.
        Nothing,
        /// One JPEG per frame shown, in this folder, with no sound: taking a frame out of a video (`frames.rs`).
        Images(&'a std::path::Path),
        /// One small JPEG per frame shown, in this folder, fitted into a square this many pixels a side, with no
        /// sound: many frames of one video in one run, a seek apart (`Mpv::strip`, for `scrub.rs`).
        Strip(&'a std::path::Path, u32),
    }

    /// `mpv_event` and the start of `mpv_event_end_file`, from client.h (checked against the shipped header).
    #[repr(C)]
    pub struct Event {
        event_id: c_int,
        error: c_int,
        reply_userdata: u64,
        data: *mut c_void,
    }
    #[repr(C)]
    struct EndFile {
        reason: c_int,
        error: c_int,
    }
    const EVENT_NONE: c_int = 0;
    const EVENT_SHUTDOWN: c_int = 1;
    const EVENT_END_FILE: c_int = 7;
    const EVENT_PLAYBACK_RESTART: c_int = 21;
    const END_FILE_REASON_ERROR: c_int = 4;
    // The handle is only used behind the engine's mutex; libmpv's client API is thread-safe.
    unsafe impl Send for Mpv {}

    impl Mpv {
        pub fn new(dll: &std::path::Path, output: Output) -> Result<Mpv, String> {
            unsafe {
                // Never let go of: the DLL stays loaded for as long as the app runs, also while no engine is left (a
                // host whose window was closed), so what it, FFmpeg or the graphics driver still does is not cut off.
                let lib = ManuallyDrop::new(Library::new(dll).map_err(|e| format!("could not load {}: {e}", dll.display()))?);
                let create: unsafe extern "C" fn() -> *mut c_void = *lib.get(b"mpv_create\0").map_err(|e| e.to_string())?;
                let init: unsafe extern "C" fn(*mut c_void) -> c_int = *lib.get(b"mpv_initialize\0").map_err(|e| e.to_string())?;
                let set_opt: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int =
                    *lib.get(b"mpv_set_option_string\0").map_err(|e| e.to_string())?;
                let command = *lib.get(b"mpv_command\0").map_err(|e| e.to_string())?;
                let set_prop = *lib.get(b"mpv_set_property_string\0").map_err(|e| e.to_string())?;
                let get_prop = *lib.get(b"mpv_get_property_string\0").map_err(|e| e.to_string())?;
                let free = *lib.get(b"mpv_free\0").map_err(|e| e.to_string())?;
                let wait_event = *lib.get(b"mpv_wait_event\0").map_err(|e| e.to_string())?;
                let error_string = *lib.get(b"mpv_error_string\0").map_err(|e| e.to_string())?;
                let terminate = *lib.get(b"mpv_terminate_destroy\0").map_err(|e| e.to_string())?;
                let h = create();
                if h.is_null() {
                    return Err("mpv_create failed".into());
                }
                let opt = |k: &str, v: &str| {
                    let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                    set_opt(h, k.as_ptr(), v.as_ptr())
                };
                match output {
                    Output::Window(wid) => {
                        opt("wid", &wid.to_string());
                        opt("vo", "gpu-next");
                        opt("gpu-context", "d3d11");
                    }
                    Output::Nothing => {
                        opt("vo", "null");
                        opt("ao", "null");
                    }
                    Output::Images(dir) => {
                        opt("vo", "image");
                        opt("vo-image-format", "jpg");
                        opt("vo-image-jpeg-quality", "92");
                        opt("vo-image-outdir", &dir.to_string_lossy());
                        opt("ao", "null");
                    }
                    Output::Strip(dir, side) => {
                        opt("vo", "image");
                        opt("vo-image-format", "jpg");
                        // They are packed into sheets and written again there: little is lost on the way.
                        opt("vo-image-jpeg-quality", "92");
                        opt("vo-image-outdir", &dir.to_string_lossy());
                        opt("ao", "null");
                        opt("vf", &format!("lavfi=[scale={side}:{side}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=fast_bilinear]"));
                    }
                }
                // PASTEL_MPV_LOG=<file> writes mpv's own log, for diagnosing a file that will not play.
                if let Ok(log) = std::env::var("PASTEL_MPV_LOG") {
                    opt("log-file", &log);
                }
                // PASTEL_MPV_MUTE=1 starts muted: automated runs of the desktop build make no sound.
                if std::env::var_os("PASTEL_MPV_MUTE").is_some() {
                    opt("mute", "yes");
                }
                for (k, v) in [
                    ("hwdec", "auto-safe"),
                    ("keep-open", "yes"),
                    ("idle", "yes"),
                    ("osc", "no"),
                    ("osd-level", "0"),
                    // A song's embedded cover would otherwise be drawn as a picture behind the page.
                    ("audio-display", "no"),
                    // Everything that is not the picture is pure black: the bars, and the window while nothing plays.
                    ("background", "color"),
                    ("background-color", "#000000"),
                    ("force-window", "no"),
                    ("input-default-bindings", "no"),
                    ("input-vo-keyboard", "no"),
                    ("config", "no"),
                    ("terminal", "no"),
                    ("ytdl", "no"),
                    ("volume", "80"),
                    ("volume-max", "100"),
                    ("msg-level", "all=warn"),
                ] {
                    opt(k, v);
                }
                if matches!(output, Output::Images(_)) {
                    // One frame of each file, from the nearest key frame (any frame near the asked moment will do),
                    // then the file ends. Decoded in software: for one frame the graphics card was three to four
                    // times slower and cost more processor time, its setup per file being the larger part
                    // (frames.rs' `measuring`, Round Q). Two decoding threads; several engines run side by side.
                    for (k, v) in [("frames", "1"), ("hwdec", "no"), ("hr-seek", "no"), ("keep-open", "no"), ("aid", "no"), ("sid", "no"), ("vd-lavc-threads", "2")] {
                        opt(k, v);
                    }
                }
                if matches!(output, Output::Strip(..)) {
                    // The file stays open and paused; each seek shows the key frame it lands on, and nothing is read
                    // ahead of it. Decoded on the graphics card where it can be, and copied back (a 4K film's frames
                    // took three times as long in software: scrub.rs' `measure`); else in software, on few threads,
                    // since it works while a film plays.
                    for (k, v) in [
                        ("pause", "yes"),
                        ("hwdec", "auto-copy-safe"),
                        ("hr-seek", "no"),
                        ("aid", "no"),
                        ("sid", "no"),
                        ("cache", "no"),
                        ("demuxer-readahead-secs", "0"),
                        ("vd-lavc-threads", "2"),
                        ("vd-lavc-skiploopfilter", "all"),
                        ("vd-lavc-fast", "yes"),
                    ] {
                        opt(k, v);
                    }
                    // For measuring only (scrub.rs' ignored test): "name=value,name=value" set last.
                    #[cfg(test)]
                    if let Ok(extra) = std::env::var("PASTEL_STRIP_OPTS") {
                        for pair in extra.split(',') {
                            if let Some((k, v)) = pair.split_once('=') {
                                opt(k, v);
                            }
                        }
                    }
                }
                // For measuring only (`measure_start`): "name=value,name=value" set last, for any output.
                #[cfg(test)]
                if let Ok(extra) = std::env::var("PASTEL_MPV_OPTS") {
                    for pair in extra.split(',') {
                        if let Some((k, v)) = pair.split_once('=') {
                            opt(k, v);
                        }
                    }
                }
                let rc = init(h);
                if rc < 0 {
                    return Err(format!("mpv_initialize failed: {rc}"));
                }
                Ok(Mpv { h, command, set_prop, get_prop, free, wait_event, error_string, terminate })
            }
        }

        /// Reads mpv's events on a thread of its own (the only reader, as mpv requires) and reports each file that
        /// ended in an error, with mpv's reason ("unrecognized file format", "loading failed"…). The thread ends when
        /// mpv shuts down; the engine must not be freed before that (`end`).
        /// `on_event` hears every event's number (the steps of a file's start, for `perf.rs`).
        pub fn watch_errors(&self, on_error: impl Fn(String) + Send + 'static, on_event: impl Fn(c_int) + Send + 'static) -> std::thread::JoinHandle<()> {
            let (h, wait, describe) = (self.h as usize, self.wait_event, self.error_string);
            std::thread::spawn(move || loop {
                let e = unsafe { &*wait(h as *mut c_void, -1.0) };
                on_event(e.event_id);
                match e.event_id {
                    EVENT_SHUTDOWN => break,
                    EVENT_END_FILE if !e.data.is_null() => {
                        let end = unsafe { &*(e.data as *const EndFile) };
                        if end.reason == END_FILE_REASON_ERROR {
                            on_error(unsafe { CStr::from_ptr(describe(end.error)) }.to_string_lossy().into_owned());
                        }
                    }
                    _ => {}
                }
            })
        }

        /// Ends an engine whose events a thread reads (`watch_errors`): told to quit, and freed once that thread has
        /// heard it and ended.
        pub fn end(self, watcher: std::thread::JoinHandle<()>) {
            self.cmd(&["quit"]);
            let _ = watcher.join();
            self.close();
        }

        /// Waits for the file that was loaded to end, reading mpv's events on this thread: only for an engine nothing
        /// else reads the events of (`watch_errors` is the other reader). An error is mpv's reason.
        pub fn wait_end(&self, timeout: std::time::Duration) -> Result<(), String> {
            let until = std::time::Instant::now() + timeout;
            while std::time::Instant::now() < until {
                let e = unsafe { &*(self.wait_event)(self.h, 0.25) };
                match e.event_id {
                    EVENT_NONE => {}
                    EVENT_SHUTDOWN => return Err("the engine stopped".into()),
                    EVENT_END_FILE if !e.data.is_null() => {
                        let end = unsafe { &*(e.data as *const EndFile) };
                        return if end.reason == END_FILE_REASON_ERROR {
                            Err(unsafe { CStr::from_ptr((self.error_string)(end.error)) }.to_string_lossy().into_owned())
                        } else {
                            Ok(())
                        };
                    }
                    _ => {}
                }
            }
            Err("it took too long".into())
        }

        /// One frame of a video, from about `percent` of the way in, as the JPEG file an `Output::Images` engine
        /// leaves in `dir` (emptied first). A file that can't be sought that way (some transport streams) gives a
        /// frame from two seconds in, or its first.
        pub fn frame(&self, path: &str, percent: u8, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
            let mut failure = String::new();
            // The last try asks for no place at all: a seek in a stream with one key frame finds nothing to show.
            for start in [format!("start={percent}%"), "start=2".to_string(), String::new()] {
                for old in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
                    std::fs::remove_file(old.path()).ok();
                }
                self.set("pause", "no");
                let asked = if start.is_empty() { self.cmd(&["loadfile", path]) } else { self.cmd(&["loadfile", path, "replace", "-1", &start]) };
                if asked < 0 {
                    return Err("loadfile failed".into());
                }
                match self.wait_end(std::time::Duration::from_secs(30)) {
                    Ok(()) => {
                        let made = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).next();
                        match made {
                            Some(file) => return Ok(file),
                            None => failure = "no picture was written".into(),
                        }
                    }
                    Err(e) => {
                        // A file that is still open after the wait would write its frame into the next try
                        self.cmd(&["stop"]);
                        failure = e;
                    }
                }
            }
            Err(failure)
        }

        /// Waits for the frame after a load or a seek to be shown. An error when the file ends first, or after `timeout`.
        fn wait_shown(&self, timeout: std::time::Duration) -> Result<(), String> {
            let until = std::time::Instant::now() + timeout;
            while std::time::Instant::now() < until {
                let e = unsafe { &*(self.wait_event)(self.h, 0.25) };
                match e.event_id {
                    EVENT_PLAYBACK_RESTART => return Ok(()),
                    EVENT_SHUTDOWN => return Err("the engine stopped".into()),
                    EVENT_END_FILE if !e.data.is_null() => {
                        let end = unsafe { &*(e.data as *const EndFile) };
                        return Err(if end.reason == END_FILE_REASON_ERROR {
                            unsafe { CStr::from_ptr((self.error_string)(end.error)) }.to_string_lossy().into_owned()
                        } else {
                            "the file ended".into()
                        });
                    }
                    _ => {}
                }
            }
            Err("it took too long".into())
        }

        /// For measuring only: loads a file (with `options` for this load, as `loadfile` takes them) and answers, in
        /// milliseconds from the request, when mpv began on it, had read its headers and showed its first frame;
        /// and where that frame is in the file, in seconds. Reads mpv's events on this thread (see `wait_end`).
        #[cfg(test)]
        pub fn timed_start(&self, path: &str, options: &str) -> Result<([f64; 3], f64), String> {
            let began = std::time::Instant::now();
            let ms = || began.elapsed().as_secs_f64() * 1000.0;
            let rc = if options.is_empty() { self.cmd(&["loadfile", path]) } else { self.cmd(&["loadfile", path, "replace", "-1", options]) };
            if rc < 0 {
                return Err(format!("loadfile failed ({rc})"));
            }
            let mut at = [0.0; 3];
            while ms() < 30_000.0 {
                let e = unsafe { &*(self.wait_event)(self.h, 0.25) };
                match e.event_id {
                    crate::perf::EVENT_START_FILE => at[0] = ms(),
                    // What the file before it still sends is not this one's.
                    _ if at[0] == 0.0 => {}
                    crate::perf::EVENT_FILE_LOADED => at[1] = ms(),
                    EVENT_PLAYBACK_RESTART => {
                        at[2] = ms();
                        return Ok((at, self.get("time-pos").and_then(|t| t.parse().ok()).unwrap_or(0.0)));
                    }
                    EVENT_END_FILE if !e.data.is_null() => {
                        let end = unsafe { &*(e.data as *const EndFile) };
                        if end.reason == END_FILE_REASON_ERROR {
                            return Err(unsafe { CStr::from_ptr((self.error_string)(end.error)) }.to_string_lossy().into_owned());
                        }
                    }
                    _ => {}
                }
            }
            Err("it took too long".into())
        }

        /// Small frames of one video, one every `every` seconds from its start, with an `Output::Strip` engine whose
        /// folder is `dir` (emptied first). The file is opened once and sought from frame to frame; each frame is the
        /// key frame at or before its moment. `each(index, count, file, late)` is called for every frame that was made,
        /// in order (a moment that gave none is passed over), and stops the run by answering false; `late` is how many
        /// seconds before its moment the frame is (a video with few key frames gives the same one for many moments);
        /// the file is removed after the call. Answers how many frames the video has at that pace.
        pub fn strip(&self, path: &str, every: f64, dir: &std::path::Path, mut each: impl FnMut(usize, usize, &std::path::Path, f64) -> bool) -> Result<usize, String> {
            use std::time::{Duration, Instant};
            for old in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
                std::fs::remove_file(old.path()).ok();
            }
            self.set("pause", "yes");
            if self.cmd(&["loadfile", path]) < 0 {
                return Err("loadfile failed".into());
            }
            if let Err(e) = self.wait_shown(Duration::from_secs(30)) {
                self.cmd(&["stop"]);
                return Err(e);
            }
            let length: f64 = self.get("duration").and_then(|d| d.parse().ok()).unwrap_or(0.0);
            let count = ((length / every).ceil() as usize).max(1);
            // The engine numbers its pictures as it writes them: the frame of a moment is the first one after those
            // that were there before. A picture is whole once a later one exists (they are written one at a time),
            // so each is handed on one step late.
            let number = |p: &std::path::Path| p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<i64>().ok());
            let newer = |than: i64| -> Option<(i64, std::path::PathBuf)> {
                let until = Instant::now() + Duration::from_secs(2);
                loop {
                    let found = std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| Some((number(&e.path())?, e.path()))).filter(|(n, _)| *n > than).min_by_key(|(n, _)| *n);
                    if found.is_some() || Instant::now() >= until {
                        return found;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            let mut hand_on = |waiting: &mut Option<(usize, std::path::PathBuf, f64)>| -> bool {
                let Some((index, file, late)) = waiting.take() else { return true };
                let go_on = each(index, count, &file, late);
                std::fs::remove_file(&file).ok();
                go_on
            };
            let (mut last, mut waiting) = (-1i64, None);
            for index in 0..count {
                if index > 0 {
                    let at = format!("{:.3}", index as f64 * every);
                    // A file that can't be sought (a stream with one key frame) ends the run with what it gave.
                    if self.cmd(&["seek", &at, "absolute+keyframes"]) < 0 || self.wait_shown(Duration::from_secs(6)).is_err() {
                        break;
                    }
                }
                let found = newer(last);
                let shown: Option<f64> = self.get("time-pos").and_then(|t| t.parse().ok());
                if !hand_on(&mut waiting) {
                    break;
                }
                if let Some((n, file)) = found {
                    last = n;
                    waiting = Some((index, file, shown.map_or(0.0, |t| (index as f64 * every - t).max(0.0))));
                }
            }
            self.cmd(&["stop"]);
            // The last picture is whole once the file is closed.
            let _ = self.wait_end(Duration::from_secs(5));
            hand_on(&mut waiting);
            Ok(count)
        }

        /// Ends the engine and frees it. For the player's engine `end`: another thread reads its events.
        pub fn close(self) {
            unsafe { (self.terminate)(self.h) };
        }

        pub fn cmd(&self, args: &[&str]) -> c_int {
            let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
            let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
            ptrs.push(std::ptr::null());
            unsafe { (self.command)(self.h, ptrs.as_ptr()) }
        }

        /// Loads a file: playing or paused, from its start or from `start` seconds in (for this file only).
        pub fn load(&self, path: &str, start: Option<f64>, paused: bool) -> c_int {
            if paused {
                self.set("pause", "yes");
            }
            let rc = match start {
                // loadfile <file> <flags> <index> <options>, as mpv 0.38 and later take it
                Some(s) if s > 0.0 => self.cmd(&["loadfile", path, "replace", "-1", &format!("start={s:.3}")]),
                _ => self.cmd(&["loadfile", path]),
            };
            // Only once the new file is asked for: at a file's end mpv keeps it open paused, and pauses it again when
            // told to play, so the next file began paused.
            if !paused {
                self.set("pause", "no");
            }
            rc
        }

        pub fn set(&self, k: &str, v: &str) -> c_int {
            let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default());
            unsafe { (self.set_prop)(self.h, k.as_ptr(), v.as_ptr()) }
        }

        pub fn get(&self, k: &str) -> Option<String> {
            let k = CString::new(k).ok()?;
            unsafe {
                let p = (self.get_prop)(self.h, k.as_ptr());
                if p.is_null() {
                    return None;
                }
                let s = CStr::from_ptr(p).to_string_lossy().into_owned();
                (self.free)(p as *mut c_void);
                Some(s)
            }
        }
    }

    /// mpv makes its own child window when the first video loads; it has to sit behind the WebView.
    pub fn send_to_bottom(parent: isize) -> bool {
        use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, SetWindowPos, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
            let mut buf = [0u16; 16];
            let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "mpv" {
                SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                *(found as *mut bool) = true;
            }
            1
        }
        let mut found = false;
        unsafe { EnumChildWindows(parent as HWND, Some(each), &mut found as *mut bool as LPARAM) };
        found
    }
}

/// The player's engine and the thread that reads its events: they come and go together.
#[cfg(windows)]
struct Player {
    mpv: mpv::Mpv,
    watcher: std::thread::JoinHandle<()>,
}

#[cfg(windows)]
impl std::ops::Deref for Player {
    type Target = mpv::Mpv;

    fn deref(&self) -> &mpv::Mpv {
        &self.mpv
    }
}

#[derive(Default)]
pub struct Engine {
    #[cfg(windows)]
    mpv: Mutex<Option<Player>>,
    #[cfg(not(windows))]
    mpv: Mutex<Option<()>>,
    error: Mutex<Option<String>>,
    /// The file the page asked for last, and the last file that failed to open (it arrives as mpv's event).
    last_path: Arc<Mutex<String>>,
    load_error: Arc<Mutex<Option<LoadError>>>,
    /// The point a file is being picked up at from a key frame, until its first frame shows.
    key_frame_start: Mutex<Option<f64>>,
}

/// One of a file's audio or subtitle tracks, to choose from.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Track {
    /// mpv's number of it, among its kind.
    pub id: u32,
    /// "audio" or "sub".
    pub kind: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<String>,
    pub selected: bool,
    /// A file beside the video, or one the person added.
    pub external: bool,
    /// Only the lines in another language than the audio's.
    pub forced: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Chapter {
    pub start: f64,
    /// Empty when the file does not name it.
    pub title: String,
}

/// The tracks and chapters of the file that is open. `get` answers mpv's properties.
pub fn tracks(get: impl Fn(&str) -> Option<String>) -> (Vec<Track>, Vec<Chapter>) {
    let many = |list: &str| get(&format!("{list}/count")).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let tracks = (0..many("track-list"))
        .filter_map(|i| {
            let of = |name: &str| get(&format!("track-list/{i}/{name}")).filter(|v| !v.is_empty());
            let yes = |name: &str| of(name).as_deref() == Some("yes");
            let kind = of("type").filter(|k| k == "audio" || k == "sub")?;
            Some(Track {
                id: of("id")?.parse().ok()?,
                kind,
                language: of("lang").filter(|l| l != "und"),
                title: of("title"),
                codec: of("codec"),
                channels: of("demux-channels").filter(|c| c != "unknown"),
                selected: yes("selected"),
                external: yes("external"),
                forced: yes("forced"),
            })
        })
        .collect();
    let chapters = (0..many("chapter-list"))
        .filter_map(|i| {
            let start = get(&format!("chapter-list/{i}/time"))?.parse().ok()?;
            Some(Chapter { start, title: get(&format!("chapter-list/{i}/title")).unwrap_or_default() })
        })
        .collect();
    (tracks, chapters)
}

/// A file mpv could not open: a number that grows with each failure (the page shows each one once), the file, and
/// mpv's reason.
#[derive(Clone, serde::Serialize)]
pub struct LoadError {
    pub seq: u64,
    pub path: String,
    pub reason: String,
}

/// Whether two spellings are one file's path. mpv gives a path its own way: without the long-path prefix the library
/// has (`\\?\D:\…`, `\\?\UNC\server\…`), sometimes with other slashes.
fn same_path(a: &str, b: &str) -> bool {
    let plain = |p: &str| {
        let p = p.replace('/', r"\");
        let p = p.strip_prefix(r"\\?\UNC\").map(|rest| format!(r"\\{rest}")).unwrap_or(p);
        p.strip_prefix(r"\\?\").map(String::from).unwrap_or(p).to_lowercase()
    };
    plain(a) == plain(b)
}

/// The path of the file that is open, as the page knows it: the page finds its file (what plays, where it was left) by
/// this path, so it is never mpv's spelling of it.
fn as_asked(from_mpv: String, asked: &str) -> String {
    if same_path(&from_mpv, asked) {
        asked.to_string()
    } else {
        from_mpv
    }
}

/// The next failure after `previous`.
pub fn next_load_error(previous: Option<&LoadError>, path: String, reason: String) -> LoadError {
    LoadError { seq: previous.map_or(1, |e| e.seq + 1), path, reason }
}

/// Where libmpv may be: an override, beside the app (installed, with the DLL as a resource), or the repo's `lib/` in a dev build.
fn dll_candidates(app: &AppHandle) -> Vec<PathBuf> {
    let mut list = vec![];
    if let Ok(p) = std::env::var("PASTEL_MPV_DLL") {
        list.push(PathBuf::from(p));
    }
    if let Ok(dir) = app.path().resource_dir() {
        list.push(dir.join("libmpv-2.dll"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            list.push(dir.join("libmpv-2.dll"));
        }
    }
    if cfg!(debug_assertions) || cfg!(feature = "test-media") {
        list.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll")));
    }
    list
}

/// A second engine that writes frames of videos into `dir` as pictures (`frames.rs`); the player's is untouched.
#[cfg(windows)]
pub(crate) fn frame_engine(app: &AppHandle, dir: &std::path::Path) -> Result<mpv::Mpv, String> {
    let dll = dll_candidates(app).into_iter().find(|p| p.is_file()).ok_or("libmpv-2.dll was not found")?;
    mpv::Mpv::new(&dll, mpv::Output::Images(dir))
}

/// A second engine that writes many small frames of one video into `dir` (`scrub.rs`); the player's is untouched.
#[cfg(windows)]
pub(crate) fn strip_engine(app: &AppHandle, dir: &std::path::Path) -> Result<mpv::Mpv, String> {
    let dll = dll_candidates(app).into_iter().find(|p| p.is_file()).ok_or("libmpv-2.dll was not found")?;
    mpv::Mpv::new(&dll, mpv::Output::Strip(dir, crate::scrub::WIDTH))
}

/// Whether the player has a file open and is not paused.
#[cfg(windows)]
pub(crate) fn is_playing(app: &AppHandle) -> bool {
    let engine = app.state::<Engine>();
    let guard = engine.mpv.lock().unwrap();
    guard.as_ref().is_some_and(|m| m.get("idle-active").as_deref() == Some("no") && m.get("pause").as_deref() == Some("no"))
}

/// Whether a video plays now, on any system (the work behind the pages is held back while one does: `work.rs`).
pub(crate) fn playing(app: &AppHandle) -> bool {
    #[cfg(windows)]
    return is_playing(app);
    #[cfg(not(windows))]
    {
        let _ = app;
        false
    }
}

/// An engine that shows and plays nothing, to read what is in a file.
#[cfg(windows)]
pub(crate) fn reading_engine(app: &AppHandle) -> Result<mpv::Mpv, String> {
    let dll = dll_candidates(app).into_iter().find(|p| p.is_file()).ok_or("libmpv-2.dll was not found")?;
    mpv::Mpv::new(&dll, mpv::Output::Nothing)
}

#[cfg(windows)]
fn ensure(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let mut slot = engine.mpv.lock().unwrap();
    if slot.is_some() {
        return Ok(());
    }
    let dll = dll_candidates(app).into_iter().find(|p| p.is_file()).ok_or("libmpv-2.dll was not found")?;
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let hwnd = win.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let mpv = mpv::Mpv::new(&dll, mpv::Output::Window(hwnd))?;
    let (last, failed) = (engine.last_path.clone(), engine.load_error.clone());
    let marks = app.clone();
    let watcher = mpv.watch_errors(
        move |reason| {
            let mut slot = failed.lock().unwrap();
            *slot = Some(next_load_error(slot.as_ref(), last.lock().unwrap().clone(), reason));
        },
        move |id| on_event(&marks, id),
    );
    *slot = Some(Player { mpv, watcher });
    Ok(())
}

/// One of the player's mpv events, heard on mpv's event thread. A start's first frame is acted on from another
/// thread: this one is the only reader of mpv's events, and a command may be holding the engine.
#[cfg(windows)]
fn on_event(app: &AppHandle, id: i32) {
    if crate::perf::event(app, id) {
        // The file it is the first frame of: the one asked for last, read now, before another can be.
        let path = app.state::<Engine>().last_path.lock().unwrap().clone();
        let app = app.clone();
        std::thread::spawn(move || first_frame(&app, path));
    }
}

/// The file that was asked for shows its first frame: the page is told; a start from a key frame goes back to
/// seeking exactly (and to the point itself, when the key frame was far before it); the speed report learns what
/// the picture is.
#[cfg(windows)]
fn first_frame(app: &AppHandle, path: String) {
    let engine = app.state::<Engine>();
    let _ = app.emit(PICTURE_EVENT, path);
    let picked_up = engine.key_frame_start.lock().unwrap().take();
    let guard = engine.mpv.lock().unwrap();
    let Some(m) = guard.as_ref() else { return };
    if let Some(point) = picked_up {
        m.set("hr-seek", "default");
        let at = m.get("time-pos").and_then(|t| t.parse::<f64>().ok());
        if too_far_back(point, at) {
            m.cmd(&["seek", &format!("{point:.3}"), "absolute+exact"]);
        }
    }
    let g = |k: &str| m.get(k).unwrap_or_default();
    let facts = (g("video-format"), g("width").parse().unwrap_or(0), g("height").parse().unwrap_or(0), g("hwdec-current"));
    drop(guard);
    app.state::<crate::perf::Perf>().marks.lock().unwrap().facts(facts.0, facts.1, facts.2, facts.3);
}

/// Whether the key frame a file started at (`at`, in seconds; unknown when mpv can't say) is too far before the
/// point it was left at.
fn too_far_back(point: f64, at: Option<f64>) -> bool {
    at.is_some_and(|at| point - at > KEY_FRAME_BACK)
}

/// For the debug bridge, which has no window: an engine that shows and plays nothing, so the player can be tried.
#[cfg(debug_assertions)]
pub fn start_unseen(app: &AppHandle) {
    #[cfg(windows)]
    {
        let engine = app.state::<Engine>();
        match reading_engine(app) {
            Ok(m) => {
                // Its events are read too, so a start's steps can be measured from a browser.
                let marks = app.clone();
                let watcher = m.watch_errors(|_| {}, move |id| on_event(&marks, id));
                *engine.mpv.lock().unwrap() = Some(Player { mpv: m, watcher });
            }
            Err(e) => *engine.error.lock().unwrap() = Some(e),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

/// Creates the engine at start, before the window's event loop runs, as spike S1 did: created later, from a
/// command, mpv waited forever on the window thread and never opened a file. Without the DLL the app still runs.
pub fn start(app: &AppHandle) {
    #[cfg(windows)]
    {
        let engine = app.state::<Engine>();
        if let Err(e) = ensure(app, &engine) {
            *engine.error.lock().unwrap() = Some(e);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

/// Takes the player's engine away: its window was closed and the app goes on (host mode), so the next window gets one
/// of its own (`start`). What is left to do ends the engine, and may take a moment.
pub fn take(app: &AppHandle) -> impl FnOnce() + Send {
    let engine = app.state::<Engine>();
    let player = engine.mpv.lock().unwrap().take();
    *engine.error.lock().unwrap() = None;
    engine.last_path.lock().unwrap().clear();
    *engine.load_error.lock().unwrap() = None;
    *engine.key_frame_start.lock().unwrap() = None;
    move || {
        #[cfg(windows)]
        if let Some(Player { mpv, watcher }) = player {
            mpv.end(watcher);
        }
        #[cfg(not(windows))]
        let _ = player;
    }
}

// The commands are async, so they run off the window's thread: mpv's embedded window needs that thread free.

/// Which tracks to start a file with: the languages that come first (nothing: the file's own choice), and whether
/// subtitles show.
#[derive(Default, Debug, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Languages {
    audio: String,
    subtitles: String,
    subtitles_off: bool,
}

/// What the page leaves to the engine to look up, so that it can ask for a file without waiting for anything
/// first (Plan 8, Round P): where the file was left, and the audio and subtitles chosen for it before.
#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Lookup {
    /// Start where it was left, when it was left part-way.
    resume: bool,
    /// The file the choice is kept with (a film in several files keeps it with its first), and the series' key.
    choice_path: Option<String>,
    series: Option<String>,
    /// What Settings say, for what was never chosen.
    languages: Languages,
}

/// What `engine_load` answers: where the file starts, in seconds (0: its beginning), and what was chosen for it
/// before, when that was looked up.
#[derive(Default, Debug, PartialEq, serde::Serialize)]
pub struct Started {
    pub start: f64,
    pub choice: Option<crate::choices::Choice>,
}

/// Where a file was left (0: start at its beginning) and what was chosen for it. Nothing for a file that is not in
/// the library.
fn looked_up(app: &AppHandle, path: &str, look: &Lookup) -> (f64, Option<crate::choices::Choice>) {
    if crate::library::ensure_ready(app).is_err() {
        return (0.0, None);
    }
    let db = app.state::<crate::db::Db>();
    let Ok(conn) = db.conn() else { return (0.0, None) };
    let left = if look.resume { crate::history::resume_point(crate::history::get(&conn, path).ok().flatten().as_ref()) } else { 0.0 };
    let choice = crate::choices::get(&conn, look.choice_path.as_deref().unwrap_or(path), look.series.as_deref()).ok().flatten();
    (left, choice)
}

/// The languages a file starts with: what was chosen for this title, or else what Settings say (`watching.ts`
/// makes `settings` with the same rules, for no choice at all).
fn languages_for(choice: Option<&crate::choices::Choice>, settings: &Languages) -> Languages {
    let language = |v: &Value| v.get("language").and_then(Value::as_str).map(String::from);
    let subtitles = choice.and_then(|c| c.subtitles.as_ref());
    let off = subtitles.map(|s| s.as_str() == Some("off"));
    Languages {
        audio: choice.and_then(|c| c.audio.as_ref()).and_then(language).unwrap_or_else(|| settings.audio.clone()),
        subtitles: match (subtitles, off) {
            (Some(chosen), Some(false)) => language(chosen).unwrap_or_default(),
            _ => settings.subtitles.clone(),
        },
        subtitles_off: off.unwrap_or(settings.subtitles_off),
    }
}

/// Plays a file. Only files the system handed the app (`open::is_allowed`) or in the library
/// (`library::allowed`) may be opened: the page can't name any other path. With `lookup`, where it starts and
/// its languages are looked up here; `start` and `languages` are for a caller that knows them.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn engine_load(
    app: AppHandle,
    engine: State<'_, Engine>,
    opened: State<'_, crate::open::OpenState>,
    path: String,
    start: Option<f64>,
    paused: Option<bool>,
    languages: Option<Languages>,
    lookup: Option<Lookup>,
) -> Result<Started, String> {
    let begun = std::time::Instant::now();
    // A file that moved or sits on a drive that isn't connected: the page offers to find it ("file-missing" is the
    // word it knows this by).
    if !std::path::Path::new(&path).is_file() {
        return Err("file-missing".into());
    }
    if !crate::open::is_allowed(&opened, &path) && !crate::library::allowed(&app, &path) {
        // The library is only opened once a page shows it. The song the player greets with is asked for before
        // that: open the library, then look again.
        if crate::library::ensure_ready(&app).is_err() || !crate::library::allowed(&app, &path) {
            return Err("this file is outside the library".into());
        }
    }
    #[cfg(windows)]
    {
        if let Some(e) = engine.error.lock().unwrap().clone() {
            return Err(e);
        }
        *engine.last_path.lock().unwrap() = path.clone();
        let (start, languages, choice, from_key_frame) = match &lookup {
            Some(look) => {
                let (left, choice) = looked_up(&app, &path, look);
                // A place the caller names is kept to the frame; the place it was left at need not be.
                let picked_up = start.is_none() && left > 0.0;
                (start.or(picked_up.then_some(left)), languages_for(choice.as_ref(), &look.languages), choice, picked_up)
            }
            None => (start, languages.unwrap_or_default(), None, false),
        };
        // The start is marked before mpv is asked, so none of its events is missed (`perf.rs`).
        let perf = app.state::<crate::perf::Perf>();
        perf.marks.lock().unwrap().begin(begun, &path, start.is_some_and(|s| s > 0.0));
        *engine.key_frame_start.lock().unwrap() = if from_key_frame { start } else { None };
        let rc = engine.mpv.lock().unwrap().as_ref().map_or(-1, |m| {
            // A track picked for the file before this one says nothing about this one.
            m.set("aid", "auto");
            m.set("sid", if languages.subtitles_off { "no" } else { "auto" });
            m.set("alang", &languages.audio);
            m.set("slang", &languages.subtitles);
            m.set("sub-delay", "0");
            m.set("audio-delay", "0");
            // Until the first frame (`first_frame` sets it back): the seek to where the file starts.
            m.set("hr-seek", if from_key_frame { "no" } else { "default" });
            m.load(&path, start, paused.unwrap_or(false))
        });
        if rc < 0 {
            perf.marks.lock().unwrap().cancel();
            return Err(format!("loadfile failed ({rc})"));
        }
        perf.marks.lock().unwrap().asked();
        let parent = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map_or(0, |h| h.0 as isize);
        std::thread::spawn(move || {
            for _ in 0..50 {
                if mpv::send_to_bottom(parent) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        Ok(Started { start: start.unwrap_or(0.0).max(0.0), choice })
    }
    #[cfg(not(windows))]
    {
        let _ = (app, engine, opened, start, paused, languages, lookup, begun);
        Err("playback is Windows-only for now".into())
    }
}

/// What can be chosen in the file that is open: its tracks, and its chapters.
#[tauri::command]
pub async fn engine_tracks(engine: State<'_, Engine>) -> Result<Value, String> {
    #[cfg(windows)]
    {
        let guard = engine.mpv.lock().unwrap();
        let Some(m) = guard.as_ref() else { return Ok(json!({ "path": "", "tracks": [], "chapters": [] })) };
        let (tracks, chapters) = tracks(|k| m.get(k));
        Ok(json!({ "path": as_asked(m.get("path").unwrap_or_default(), &engine.last_path.lock().unwrap()), "tracks": tracks, "chapters": chapters }))
    }
    #[cfg(not(windows))]
    {
        let _ = engine;
        Ok(json!({ "path": "", "tracks": [], "chapters": [] }))
    }
}

/// Adds a subtitle file the person picks to the video that plays, and shows it; false when they picked none.
#[tauri::command]
pub async fn engine_pick_subtitle(app: AppHandle, title: String, label: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let file = match crate::import::scripted_pick() {
        Some(lines) => lines.first().map(std::path::PathBuf::from),
        None => app.dialog().file().set_title(title).add_filter(label, SUBTITLES).blocking_pick_file().and_then(|f| f.into_path().ok()),
    };
    let Some(file) = file else { return Ok(false) };
    #[cfg(windows)]
    {
        let engine = app.state::<Engine>();
        let rc = engine.mpv.lock().unwrap().as_ref().map_or(-1, |m| m.cmd(&["sub-add", &file.to_string_lossy(), "select"]));
        Ok(rc >= 0)
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Ok(false)
    }
}

const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "sup", "idx"];

/// An mpv command such as `cycle pause`, `seek 10 relative` or `stop`.
#[tauri::command]
pub async fn engine_command(engine: State<'_, Engine>, args: Vec<String>) -> Result<i32, String> {
    #[cfg(windows)]
    {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(engine.mpv.lock().unwrap().as_ref().map_or(-1, |m| m.cmd(&refs)))
    }
    #[cfg(not(windows))]
    {
        let _ = (engine, args);
        Ok(-1)
    }
}

#[tauri::command]
pub async fn engine_set(engine: State<'_, Engine>, name: String, value: String) -> Result<i32, String> {
    #[cfg(windows)]
    {
        Ok(engine.mpv.lock().unwrap().as_ref().map_or(-1, |m| m.set(&name, &value)))
    }
    #[cfg(not(windows))]
    {
        let _ = (engine, name, value);
        Ok(-1)
    }
}

/// The playback state the page polls; empty strings until something loads.
#[tauri::command]
pub async fn engine_status(engine: State<'_, Engine>) -> Result<Value, String> {
    let error = engine.error.lock().unwrap().clone();
    let load_error = engine.load_error.lock().unwrap().clone();
    #[cfg(windows)]
    {
        let guard = engine.mpv.lock().unwrap();
        let Some(m) = guard.as_ref() else { return Ok(json!({ "ready": false, "error": error })) };
        let g = |k: &str| m.get(k).unwrap_or_default();
        Ok(json!({
            "ready": true, "error": error, "loadError": load_error,
            "path": as_asked(g("path"), &engine.last_path.lock().unwrap()), "pos": g("time-pos"), "dur": g("duration"), "pause": g("pause"),
            "volume": g("volume"), "mute": g("mute"), "speed": g("speed"), "eof": g("eof-reached"),
            // What is chosen, and how many there are: the page asks for the list when these change.
            "aid": g("aid"), "sid": g("sid"), "tracks": g("track-list/count"), "chapters": g("chapters"),
            "subDelay": g("sub-delay"), "audioDelay": g("audio-delay"),
            "idle": g("idle-active"), "buffering": g("paused-for-cache"), "video": g("vid"),
            // Diagnostics: frames really drawn, by which output, at what size.
            "fps": g("estimated-vf-fps"), "vo": g("current-vo"), "hwdec": g("hwdec-current"),
            "width": g("width"), "height": g("height"), "osdWidth": g("osd-width"), "osdHeight": g("osd-height"),
            // The picture as it is shown (aspect and rotation applied), and whether its window is up with a frame in it.
            "dwidth": g("dwidth"), "dheight": g("dheight"), "voReady": g("vo-configured"), "frame": g("estimated-frame-number"),
            // What is drawn where there is no picture (the bars): pure black (Round W).
            "background": g("background"), "backgroundColor": g("background-color"),
        }))
    }
    #[cfg(not(windows))]
    {
        let _ = load_error;
        Ok(json!({ "ready": false, "error": error }))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::mpv::{Mpv, Output};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn a_file_starts_with_what_was_chosen_for_it_or_else_with_what_settings_say() {
        use super::{languages_for, Languages};
        use crate::choices::Choice;
        use serde_json::json;
        let settings = |audio: &str, subtitles: &str, off: bool| Languages { audio: audio.into(), subtitles: subtitles.into(), subtitles_off: off };
        // Nothing chosen: Settings
        assert_eq!(languages_for(None, &settings("ja,jpn", "", true)), settings("ja,jpn", "", true));
        // Both chosen: the choice, whatever Settings say
        let both = Choice { audio: Some(json!({ "language": "eng", "title": null, "index": 0 })), subtitles: Some(json!({ "language": "spa", "title": null, "index": 0 })) };
        assert_eq!(languages_for(Some(&both), &settings("ja,jpn", "", true)), settings("eng", "spa", false));
        // Subtitles chosen off; the audio was never chosen
        let off = Choice { audio: None, subtitles: Some(json!("off")) };
        assert_eq!(languages_for(Some(&off), &settings("", "en,eng", false)), settings("", "en,eng", true));
        // A track chosen by its title alone has no language to ask for
        let titled = Choice { audio: Some(json!({ "title": "Commentary", "index": 2 })), subtitles: Some(json!({ "title": "Signs", "index": 1 })) };
        assert_eq!(languages_for(Some(&titled), &settings("fr,fre,fra", "en,eng", false)), settings("fr,fre,fra", "", false));
    }

    #[test]
    fn a_key_frame_far_before_the_point_is_not_where_a_film_picks_up() {
        assert!(!super::too_far_back(1500.0, Some(1496.2)));
        assert!(!super::too_far_back(1500.0, Some(1500.0)));
        assert!(super::too_far_back(1500.0, Some(1380.0)), "key frames two minutes apart");
        assert!(!super::too_far_back(1500.0, None), "mpv could not say where it is");
    }

    #[test]
    fn a_files_path_is_reported_as_it_was_asked_for() {
        let asked = r"\\?\D:\Media\Trigun\01.mkv";
        assert_eq!(super::as_asked(r"D:\Media\Trigun\01.mkv".into(), asked), asked);
        assert_eq!(super::as_asked("D:/Media/Trigun/01.mkv".into(), asked), asked);
        assert_eq!(super::as_asked(r"\\nas\films\01.mkv".into(), r"\\?\UNC\nas\films\01.mkv"), r"\\?\UNC\nas\films\01.mkv");
        // Still the file before
        assert_eq!(super::as_asked(r"D:\Media\Trigun\02.mkv".into(), asked), r"D:\Media\Trigun\02.mkv");
        assert_eq!(super::as_asked(String::new(), asked), "");
    }

    /// Eight seconds of silence as a WAV file (8 kHz, mono, 8 bit).
    fn silence(name: &str) -> PathBuf {
        let data = vec![0x80u8; 64_000];
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for v in [16u32, 0x0001_0001, 8000, 8000, 0x0008_0001] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let path = std::env::temp_dir().join(format!("pmp-engine-{name}-{}.wav", std::process::id()));
        std::fs::write(&path, wav).unwrap();
        path
    }

    fn wait_for(m: &Mpv, what: impl Fn(&Mpv) -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < until {
            if what(m) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    }
    fn pos(m: &Mpv) -> Option<f64> {
        m.get("time-pos")?.parse().ok()
    }

    /// Everything that is not the picture is pure black, whatever the theme (Round W).
    #[test]
    fn the_bars_beside_the_picture_are_pure_black() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        if !dll.is_file() {
            eprintln!("skipped: no libmpv-2.dll in lib/");
            return;
        }
        let m = Mpv::new(&dll, Output::Nothing).expect("the engine starts without a window");
        assert_eq!(m.get("background").as_deref(), Some("color"));
        // mpv reads a colour back with its alpha first: #AARRGGBB.
        let color = m.get("background-color").unwrap_or_default().to_uppercase();
        assert!(color == "#000000" || color == "#FF000000", "the backdrop is black, was {color}");
    }

    /// The window of a host is closed and opened again: each window has an engine of its own.
    #[test]
    fn an_engine_that_plays_can_be_ended_and_another_one_made() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        if !dll.is_file() {
            eprintln!("skipped: no libmpv-2.dll in lib/");
            return;
        }
        let file = silence("ended");
        for _ in 0..4 {
            let m = Mpv::new(&dll, Output::Nothing).unwrap();
            let (heard, events) = std::sync::mpsc::channel();
            let watcher = m.watch_errors(|_| {}, move |id| {
                let _ = heard.send(id);
            });
            assert!(m.load(&file.to_string_lossy(), None, false) >= 0);
            assert!(wait_for(&m, |m| pos(m).is_some_and(|p| p > 0.1)), "it plays");
            m.end(watcher);
            assert_eq!(events.iter().last(), Some(1), "the last thing heard is that mpv shut down");
        }
        std::fs::remove_file(file).ok();
    }

    /// The real engine, with no window and no sound. Skipped where the DLL isn't (it is not in the repository).
    #[test]
    fn loads_at_a_position_and_paused_when_asked() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        if !dll.is_file() {
            eprintln!("skipped: no libmpv-2.dll in lib/");
            return;
        }
        let m = Mpv::new(&dll, Output::Nothing).expect("the engine starts without a window");
        let file = silence("load");
        let path = file.to_string_lossy().to_string();

        // Paused, three seconds in: it waits there
        assert!(m.load(&path, Some(3.0), true) >= 0);
        assert!(wait_for(&m, |m| pos(m).is_some()), "the file loads");
        std::thread::sleep(Duration::from_millis(400));
        let at = pos(&m).unwrap();
        assert!((2.8..=3.2).contains(&at), "paused at the asked position, was at {at}");
        assert_eq!(m.get("pause").as_deref(), Some("yes"));

        // The next file plays from its start: the position was for that one load
        assert!(m.load(&path, None, false) >= 0);
        assert!(wait_for(&m, |m| pos(m).is_some_and(|p| p > 0.2 && p < 2.5)), "plays from the start, at {:?}", pos(&m));
        assert_eq!(m.get("pause").as_deref(), Some("no"));

        // At a file's end mpv holds it open, paused: the next one plays all the same
        for _ in 0..3 {
            assert!(m.load(&path, Some(7.7), false) >= 0);
            assert!(wait_for(&m, |m| m.get("eof-reached").as_deref() == Some("yes")), "the file ends");
            std::thread::sleep(Duration::from_millis(300));
            m.set("aid", "auto");
            m.set("sid", "auto");
            assert!(m.load(&path, None, false) >= 0);
            assert!(wait_for(&m, |m| pos(m).is_some_and(|p| p > 0.1 && p < 3.0) && m.get("pause").as_deref() == Some("no")), "plays after the end");
        }

        // Playing, from a position
        assert!(m.load(&path, Some(5.0), false) >= 0);
        assert!(wait_for(&m, |m| pos(m).is_some_and(|p| p >= 5.0)), "plays from five seconds, at {:?}", pos(&m));
        m.cmd(&["stop"]);
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn a_files_tracks_and_chapters_can_be_chosen_and_the_next_file_starts_anew() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        let Some(corpus) = corpus().filter(|_| dll.is_file()) else { return };
        let m = Mpv::new(&dll, Output::Nothing).unwrap();
        let open = |name: &str| {
            assert!(m.load(&corpus.join(name).to_string_lossy(), None, true) >= 0);
            let file = std::path::Path::new(name).file_name().unwrap().to_owned();
            assert!(wait_for(&m, |m| m.get("path").is_some_and(|p| std::path::Path::new(&p).file_name() == Some(&file)) && m.get("duration").is_some()));
            super::tracks(|k| m.get(k))
        };
        m.set("slang", "spa");
        let (tracks, _) = open("tracks/multi-track.mkv");
        let of = |kind: &str| tracks.iter().filter(|t| t.kind == kind).cloned().collect::<Vec<_>>();
        assert!(of("audio").len() >= 2 && of("sub").len() >= 2, "{tracks:?}");
        assert!(of("audio").iter().any(|t| t.language.is_some()));
        assert_eq!(of("audio").iter().filter(|t| t.selected).count(), 1);
        let shown = of("sub").into_iter().find(|t| t.selected);
        assert_eq!(shown.and_then(|t| t.language).as_deref(), Some("spa"), "the language asked for: {tracks:?}");
        // Another one is picked, and none
        let other = of("audio").into_iter().find(|t| !t.selected).unwrap();
        m.set("aid", &other.id.to_string());
        m.set("sid", "no");
        assert!(wait_for(&m, |m| super::tracks(|k| m.get(k)).0.iter().any(|t| t.kind == "audio" && t.id == other.id && t.selected)));
        assert!(!super::tracks(|k| m.get(k)).0.iter().any(|t| t.kind == "sub" && t.selected));
        let (_, chapters) = open("tracks/chapters.mkv");
        assert!(chapters.len() > 1 && chapters[0].start < chapters[1].start && !chapters[0].title.is_empty(), "{chapters:?}");
        // The subtitles beside a file are among its tracks, a moment after its own
        open("tracks/external-subs.mp4");
        assert!(wait_for(&m, |m| super::tracks(|k| m.get(k)).0.iter().filter(|t| t.external && t.kind == "sub").count() >= 2));
        m.close();
    }

    /// How long a file takes to start, with mpv's settings as the player has them and with each candidate changed
    /// (Plan 8, Round P: a setting is kept only if these numbers get better). No window and no sound, so the
    /// picture's own setup is not in it. Each row: a new engine, one start that is not counted, then five; the
    /// middle one of each step is printed, in milliseconds from the request.
    /// `PASTEL_START_FILES="<file>;<file>" cargo test --release engine::tests::measure_start -- --ignored --nocapture`
    /// (without it: three of the corpus). `PASTEL_START_AT` is where a resumed start begins ("40%" when not given).
    #[test]
    #[ignore]
    fn measure_start() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        assert!(dll.is_file(), "no libmpv-2.dll in lib/");
        let files: Vec<String> = match std::env::var("PASTEL_START_FILES") {
            Ok(list) => list.split(';').filter(|f| !f.is_empty()).map(String::from).collect(),
            Err(_) => {
                let corpus = corpus().expect("no corpus, and no PASTEL_START_FILES");
                ["h264.mp4", "hevc-10bit.mkv", "h264.ts"].iter().map(|n| corpus.join("video").join(n).to_string_lossy().into_owned()).collect()
            }
        };
        let at = std::env::var("PASTEL_START_AT").unwrap_or_else(|_| "40%".into());
        let resumed = format!("start={at}");
        // mpv's own scripts (the statistics, the console, the menus…), which the app never shows.
        let no_scripts = "load-stats-overlay=no,load-console=no,load-osd-console=no,load-auto-profiles=no,load-select=no,load-positioning=no,load-commands=no,load-context-menu=no";
        // A name, the settings changed for it, the options of each load, and what the engine is made with.
        let rows: Vec<(&str, Vec<(&str, &str)>, &str, &str)> = vec![
            ("as it is", vec![], "", ""),
            ("no cover art looked for", vec![("cover-art-auto", "no")], "", ""),
            ("no subtitles looked for", vec![("sub-auto", "no")], "", ""),
            ("no audio looked for", vec![("audio-file-auto", "no")], "", ""),
            ("nothing looked for beside it", vec![("cover-art-auto", "no"), ("sub-auto", "no"), ("audio-file-auto", "no")], "", ""),
            ("no cache", vec![("cache", "no")], "", ""),
            ("without mpv's own scripts", vec![], "", no_scripts),
            ("decoded by the processor", vec![("hwdec", "no")], "", ""),
            ("resumed, to the exact frame", vec![], &resumed, ""),
            ("resumed, from the key frame", vec![("hr-seek", "no")], &resumed, ""),
        ];
        let middle = |mut v: Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            v[v.len() / 2]
        };
        for file in &files {
            let name = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            println!("\n{name} ({} MB)", std::fs::metadata(file).map(|m| m.len() / 1_048_576).unwrap_or(0));
            println!("{:<34} {:>7} {:>8} {:>7} {:>9}", "", "begun", "headers", "frame", "frame at");
            for (label, settings, options, made_with) in &rows {
                std::env::set_var("PASTEL_MPV_OPTS", made_with);
                let m = Mpv::new(&dll, Output::Nothing).expect("the engine starts");
                for (k, v) in settings {
                    assert!(m.set(k, v) >= 0, "{k}={v} is taken");
                }
                let first = m.timed_start(file, options);
                let mut steps: [Vec<f64>; 3] = Default::default();
                let mut shown = 0.0;
                for _ in 0..5 {
                    m.cmd(&["stop"]);
                    match m.timed_start(file, options) {
                        Ok((at, pos)) => {
                            for i in 0..3 {
                                steps[i].push(at[i]);
                            }
                            shown = pos;
                        }
                        Err(e) => println!("{label}: {e}"),
                    }
                }
                if steps[0].is_empty() {
                    continue;
                }
                let [begun, headers, frame] = steps.map(middle);
                println!("{label:<34} {begun:>7.0} {headers:>8.0} {frame:>7.0} {shown:>8.1}s   (the first: {:.0})", first.map_or(0.0, |(at, _)| at[2]));
                m.close();
            }
        }
    }

    /// The test videos: the repository's `corpus/` (it is not in the repository), or the folder `PASTEL_CORPUS` names.
    fn corpus() -> Option<PathBuf> {
        let dir = std::env::var("PASTEL_CORPUS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../corpus")));
        dir.is_dir().then_some(dir)
    }

    /// A second engine with no window writes one frame of a video as a JPEG, for each kind of file in the corpus.
    #[test]
    fn writes_one_frame_of_a_video() {
        let dll = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../lib/libmpv-2.dll"));
        let (true, Some(corpus)) = (dll.is_file(), corpus()) else {
            eprintln!("skipped: no libmpv-2.dll in lib/, or no corpus");
            return;
        };
        let out = std::env::temp_dir().join(format!("pmp-frames-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let m = Mpv::new(&dll, Output::Images(&out)).expect("the engine starts with pictures as its output");
        let mut report = vec![];
        for name in ["h264.mp4", "hevc.mp4", "h264-10bit.mkv", "hevc-10bit.mkv", "av1.mkv", "vp9.webm", "mpeg4.avi", "h264.ts", "portrait.mp4"] {
            let file = corpus.join("video").join(name);
            if !file.is_file() {
                continue;
            }
            let began = Instant::now();
            let frame = m.frame(&file.to_string_lossy(), 40, &out);
            let size = frame.as_ref().ok().and_then(|f| image::image_dimensions(f).ok());
            report.push(format!("{name}: {size:?}, {} ms", began.elapsed().as_millis()));
            assert!(frame.is_ok(), "{name} gives a frame: {frame:?}");
            assert!(size.is_some_and(|(w, h)| w > 0 && h > 0), "{name}'s picture can be read");
        }
        eprintln!("{}", report.join("\n"));
        assert!(!report.is_empty(), "the corpus has videos");
        m.close();
        std::fs::remove_dir_all(out).ok();
    }
}
