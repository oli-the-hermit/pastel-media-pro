//! Speed, measured (Plan 8, Round K): the steps of a video's start, how the pictures are served, how long the
//! library takes to read, and what the computer has. Numbers only: no file name, title or folder leaves this
//! module, so the report can be copied and sent as it is. Cheap enough to stay on in every build.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// How many starts and library reads are kept: the newest ones.
const KEPT: usize = 20;

// mpv's events a start is made of (client.h).
pub const EVENT_START_FILE: i32 = 6;
pub const EVENT_FILE_LOADED: i32 = 8;
pub const EVENT_VIDEO_RECONFIG: i32 = 17;
pub const EVENT_PLAYBACK_RESTART: i32 = 21;

static BORN: OnceLock<Instant> = OnceLock::new();

/// The program's first line: what "since the program started" counts from.
pub fn born() {
    BORN.get_or_init(Instant::now);
}

fn ms(from: Instant) -> f64 {
    (from.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}

/// One file's start, in milliseconds from the first line of `engine_load`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    #[serde(skip)]
    begun: Instant,
    /// The drive the file is on ("D:", or the share of a network path), to say what kind of place it is.
    #[serde(skip)]
    root: String,
    /// When it began, in milliseconds of the clock (since 1970): how the window finds its own starts among these
    /// (the mini player and a reloaded page ask for files too).
    pub at: f64,
    /// The checks before mpv is asked: the file is there and may be opened. A disk that sleeps shows here.
    pub checked: f64,
    /// `loadfile` was sent.
    pub asked: Option<f64>,
    /// mpv began on the file, had read its headers, had set its picture up, showed the first frame.
    pub started: Option<f64>,
    pub loaded: Option<f64>,
    pub picture: Option<f64>,
    pub shown: Option<f64>,
    /// It began part-way: a seek before the first frame.
    pub resumed: bool,
    /// The file's extension, in lower case.
    pub kind: String,
    /// What the place is: "ssd", "hard disk", "usb hard disk", "network"… (filled when the report is made).
    pub drive: String,
    /// Of the picture, once it shows: the codec, its size, and what decodes it ("no": the processor).
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub hwdec: String,
}

/// The newest starts, the last of them still being marked until its first frame shows.
#[derive(Default)]
pub struct Marks {
    starts: VecDeque<Start>,
}

impl Marks {
    /// A file is about to be asked for. `begun` is when `engine_load` was entered; the checks took until now.
    pub fn begin(&mut self, begun: Instant, path: &str, resumed: bool) {
        if self.starts.len() >= KEPT {
            self.starts.pop_front();
        }
        let p = std::path::Path::new(path);
        let checked = ms(begun);
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0);
        self.starts.push_back(Start {
            begun,
            root: root_of(path),
            at: (clock - checked).round(),
            checked,
            asked: None,
            started: None,
            loaded: None,
            picture: None,
            shown: None,
            resumed,
            kind: p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(),
            drive: String::new(),
            codec: String::new(),
            width: 0,
            height: 0,
            hwdec: String::new(),
        });
    }

    /// mpv took the request.
    pub fn asked(&mut self) {
        if let Some(s) = self.starts.back_mut() {
            s.asked = Some(ms(s.begun));
        }
    }

    /// mpv refused the request: it was no start.
    pub fn cancel(&mut self) {
        self.starts.pop_back();
    }

    /// One of mpv's events. True when it was the first frame of the start being marked. What comes before the new
    /// file's own "start" (the end of the file before it, a seek in it) is not this file's.
    pub fn event(&mut self, id: i32) -> bool {
        let Some(s) = self.starts.back_mut() else { return false };
        if s.shown.is_some() {
            return false;
        }
        let at = ms(s.begun);
        match id {
            EVENT_START_FILE => {
                s.started.get_or_insert(at);
            }
            _ if s.started.is_none() => {}
            EVENT_FILE_LOADED => {
                s.loaded.get_or_insert(at);
            }
            EVENT_VIDEO_RECONFIG => {
                s.picture.get_or_insert(at);
            }
            EVENT_PLAYBACK_RESTART => {
                s.shown = Some(at);
                return true;
            }
            _ => {}
        }
        false
    }

    /// What the picture is, once it shows.
    pub fn facts(&mut self, codec: String, width: u32, height: u32, hwdec: String) {
        if let Some(s) = self.starts.back_mut() {
            (s.codec, s.width, s.height, s.hwdec) = (codec, width, height, hwdec);
        }
    }
}

/// "D:" for a file on a drive, "\\server\share" for one on a network path, nothing for anything else.
fn root_of(path: &str) -> String {
    let p = path.trim_start_matches(r"\\?\");
    let p = p.strip_prefix(r"UNC\").map(|rest| format!(r"\\{rest}")).unwrap_or_else(|| p.to_string());
    if let Some(rest) = p.strip_prefix(r"\\") {
        let mut parts = rest.split('\\');
        return match (parts.next(), parts.next()) {
            (Some(server), Some(share)) if !server.is_empty() => format!(r"\\{server}\{share}"),
            _ => String::new(),
        };
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return p[..2].to_uppercase();
    }
    String::new()
}

/// How the pictures were served through the window's address for them.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pictures {
    pub count: u64,
    /// Of them: the copies for tiles (small, or medium on a TV), the timeline sheets, and those that were not there.
    pub small: u64,
    pub sheets: u64,
    pub missing: u64,
    pub bytes: u64,
    /// From the request reaching the app to its answer being ready, all added up, and the slowest.
    pub total_ms: f64,
    pub slowest_ms: f64,
}

/// One read of the library from the database.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub ms: f64,
    pub songs: usize,
    pub films: usize,
    pub series: usize,
}

#[derive(Default)]
pub struct Perf {
    pub marks: Mutex<Marks>,
    pictures: Mutex<Pictures>,
    reads: Mutex<VecDeque<Read>>,
    /// How often the library was asked for, and how often it was answered from what was kept.
    asks: Mutex<(u64, u64)>,
    /// How many files were touched before they were played (`wake.rs`), and how long the slowest took.
    wakes: Mutex<(u64, f64)>,
    /// Milliseconds from the program's start to the window's first paint.
    painted: Mutex<Option<f64>>,
    drives: Mutex<std::collections::HashMap<String, String>>,
}

/// A picture was answered (`bytes`: none when it was not there). `began` is when the request reached the app.
pub fn picture(app: &AppHandle, path: &str, began: Instant, bytes: Option<usize>) {
    let took = ms(began);
    let perf = app.state::<Perf>();
    let mut p = perf.pictures.lock().unwrap();
    p.count += 1;
    p.total_ms += took;
    p.slowest_ms = p.slowest_ms.max(took);
    match bytes {
        Some(n) => p.bytes += n as u64,
        None => p.missing += 1,
    }
    if path.contains("scrub/") {
        p.sheets += 1;
    } else if path.ends_with("-s") || path.ends_with("-m") {
        p.small += 1;
    }
}

/// The library was read from the database.
pub fn library_read(app: &AppHandle, began: Instant, songs: usize, films: usize, series: usize) {
    let perf = app.state::<Perf>();
    let mut reads = perf.reads.lock().unwrap();
    if reads.len() >= KEPT {
        reads.pop_front();
    }
    reads.push_back(Read { ms: ms(began), songs, films, series });
}

/// The library was asked for; `kept` when what was read before answered.
pub fn library_asked(app: &AppHandle, kept: bool) {
    let perf = app.state::<Perf>();
    let mut asks = perf.asks.lock().unwrap();
    asks.0 += 1;
    asks.1 += u64::from(kept);
}

/// A file was touched so that its disk is awake (`wake.rs`); a disk that slept shows as a slow one.
pub fn woke(app: &AppHandle, began: Instant) {
    let perf = app.state::<Perf>();
    let mut wakes = perf.wakes.lock().unwrap();
    wakes.0 += 1;
    wakes.1 = wakes.1.max(ms(began));
}

/// One of the player's mpv events. True at a start's first frame (`engine.rs` then reads what the picture is, on
/// another thread: this one is mpv's event reader).
pub fn event(app: &AppHandle, id: i32) -> bool {
    app.state::<Perf>().marks.lock().unwrap().event(id)
}

/// The window painted for the first time.
#[tauri::command]
pub fn perf_painted(app: AppHandle) {
    let perf = app.state::<Perf>();
    let mut painted = perf.painted.lock().unwrap();
    if painted.is_none() {
        *painted = BORN.get().map(|b| ms(*b));
    }
}

/// Everything measured since the app started, and what the computer has.
#[tauri::command]
pub fn perf_report(app: AppHandle) -> Value {
    let perf = app.state::<Perf>();
    let mut starts: Vec<Start> = perf.marks.lock().unwrap().starts.iter().cloned().collect();
    {
        let mut drives = perf.drives.lock().unwrap();
        for s in &mut starts {
            s.drive = drives.entry(s.root.clone()).or_insert_with(|| drive::kind(&s.root)).clone();
        }
    }
    let (asks, kept) = *perf.asks.lock().unwrap();
    let (wakes, slowest_wake) = *perf.wakes.lock().unwrap();
    json!({
        "cores": std::thread::available_parallelism().map_or(0, |n| n.get()),
        "memoryMb": drive::memory_mb(),
        "paintedMs": *perf.painted.lock().unwrap(),
        "starts": starts,
        "pictures": perf.pictures.lock().unwrap().clone(),
        "reads": perf.reads.lock().unwrap().iter().cloned().collect::<Vec<_>>(),
        "libraryAsks": asks,
        "libraryKept": kept,
        "wakes": wakes,
        "wakeSlowestMs": slowest_wake,
    })
}

/// What kind of place a drive is, and how much memory the computer has.
mod drive {
    #[cfg(windows)]
    pub fn memory_mb() -> u64 {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return 0;
        }
        m.ullTotalPhys / (1024 * 1024)
    }

    #[cfg(not(windows))]
    pub fn memory_mb() -> u64 {
        0
    }

    /// "ssd", "hard disk", "usb ssd", "usb hard disk", "usb drive", "network", "removable", "disc", "disk" (a
    /// drive that would not say more), or "unknown".
    #[cfg(windows)]
    pub fn kind(root: &str) -> String {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        if root.starts_with(r"\\") {
            return "network".into();
        }
        if root.len() != 2 {
            return "unknown".into();
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        // DRIVE_REMOVABLE 2, DRIVE_FIXED 3, DRIVE_REMOTE 4, DRIVE_CDROM 5, DRIVE_RAMDISK 6
        match unsafe { GetDriveTypeW(wide(&format!(r"{root}\")).as_ptr()) } {
            4 => return "network".into(),
            5 => return "disc".into(),
            2 | 3 => {}
            _ => return "unknown".into(),
        }
        let (usb, seeks) = device(&wide(&format!(r"\\.\{root}")));
        match (usb, seeks) {
            (Some(true), Some(true)) => "usb hard disk",
            (Some(true), Some(false)) => "usb ssd",
            (Some(true), None) => "usb drive",
            (_, Some(true)) => "hard disk",
            (_, Some(false)) => "ssd",
            _ => "disk",
        }
        .into()
    }

    #[cfg(not(windows))]
    pub fn kind(_root: &str) -> String {
        "unknown".into()
    }

    /// Asks the volume's device two things, with no right to read it: whether it sits on USB, and whether seeking
    /// costs it time (a spinning disk). Either may go unanswered.
    #[cfg(windows)]
    fn device(volume: &[u16]) -> (Option<bool>, Option<bool>) {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
        use windows_sys::Win32::System::IO::DeviceIoControl;
        // winioctl.h: IOCTL_STORAGE_QUERY_PROPERTY, and the two properties asked for.
        const QUERY_PROPERTY: u32 = 0x002D_1400;
        const DEVICE_PROPERTY: u32 = 0;
        const SEEK_PENALTY_PROPERTY: u32 = 7;
        const BUS_USB: u32 = 7;
        #[repr(C)]
        struct Query {
            property: u32,
            query_type: u32,
            more: [u8; 4],
        }
        // STORAGE_DEVICE_DESCRIPTOR up to its BusType (offset 28), and DEVICE_SEEK_PENALTY_DESCRIPTOR.
        #[repr(C)]
        struct Device {
            version: u32,
            size: u32,
            device_type: u8,
            modifier: u8,
            removable: u8,
            queueing: u8,
            vendor: u32,
            product: u32,
            revision: u32,
            serial: u32,
            bus: u32,
            rest: [u8; 480],
        }
        #[repr(C)]
        struct Seek {
            version: u32,
            size: u32,
            penalty: u8,
        }
        unsafe {
            let h = CreateFileW(volume.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
            if h == INVALID_HANDLE_VALUE {
                return (None, None);
            }
            let ask = |property: u32, out: *mut std::ffi::c_void, size: usize| {
                let query = Query { property, query_type: 0, more: [0; 4] };
                let mut got = 0u32;
                DeviceIoControl(h, QUERY_PROPERTY, &query as *const Query as *const _, std::mem::size_of::<Query>() as u32, out, size as u32, &mut got, std::ptr::null_mut()) != 0
            };
            let mut d: Device = std::mem::zeroed();
            let usb = ask(DEVICE_PROPERTY, &mut d as *mut Device as *mut _, std::mem::size_of::<Device>()).then_some(d.bus == BUS_USB);
            let mut s: Seek = std::mem::zeroed();
            let seeks = ask(SEEK_PENALTY_PROPERTY, &mut s as *mut Seek as *mut _, std::mem::size_of::<Seek>()).then_some(s.penalty != 0);
            CloseHandle(h);
            (usb, seeks)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begun() -> Marks {
        let mut m = Marks::default();
        m.begin(Instant::now(), r"D:\films\Solaris (1972).MKV", true);
        m.asked();
        m
    }

    #[test]
    fn a_start_is_marked_step_by_step_until_its_first_frame() {
        let mut m = begun();
        assert!(!m.event(EVENT_START_FILE));
        assert!(!m.event(EVENT_FILE_LOADED));
        assert!(!m.event(EVENT_VIDEO_RECONFIG));
        assert!(m.event(EVENT_PLAYBACK_RESTART), "the first frame ends it");
        let s = m.starts.back().unwrap();
        assert!(s.asked.is_some() && s.started.is_some() && s.loaded.is_some() && s.picture.is_some() && s.shown.is_some());
        assert!(s.started <= s.loaded && s.loaded <= s.picture && s.picture <= s.shown);
        assert_eq!((s.kind.as_str(), s.resumed), ("mkv", true));
        // A seek later in the same file is not a start.
        assert!(!m.event(EVENT_PLAYBACK_RESTART));
    }

    #[test]
    fn what_the_file_before_it_still_sends_is_not_the_new_files() {
        let mut m = begun();
        // The file before it had a seek under way: its frame comes before the new file starts.
        assert!(!m.event(EVENT_PLAYBACK_RESTART));
        assert!(m.starts.back().unwrap().shown.is_none());
        m.event(EVENT_START_FILE);
        assert!(m.event(EVENT_PLAYBACK_RESTART));
    }

    #[test]
    fn a_refused_file_is_no_start_and_only_the_newest_are_kept() {
        let mut m = Marks::default();
        m.begin(Instant::now(), "a.mp4", false);
        m.cancel();
        assert!(m.starts.is_empty());
        for _ in 0..KEPT + 5 {
            m.begin(Instant::now(), "a.mp4", false);
        }
        assert_eq!(m.starts.len(), KEPT);
    }

    #[test]
    fn a_files_place_is_its_drive_or_its_share_never_its_folder() {
        assert_eq!(root_of(r"d:\films\a.mkv"), "D:");
        assert_eq!(root_of(r"\\?\E:\a.mkv"), "E:");
        assert_eq!(root_of(r"\\nas\media\films\a.mkv"), r"\\nas\media");
        assert_eq!(root_of(r"\\?\UNC\nas\media\a.mkv"), r"\\nas\media");
        assert_eq!(root_of("a.mkv"), "");
    }

    #[test]
    fn a_report_names_no_file() {
        let m = begun();
        let text = serde_json::to_string(m.starts.back().unwrap()).unwrap();
        assert!(!text.contains("Solaris") && !text.contains("films"), "{text}");
    }

    /// What this computer's drives say they are; run with `--nocapture` to read it.
    #[cfg(windows)]
    #[test]
    fn this_computers_drives_answer() {
        for root in ["C:", "D:"] {
            let kind = drive::kind(root);
            println!("{root} is: {kind}");
            assert!(!kind.is_empty());
        }
        assert_eq!(drive::kind(r"\\nas\media"), "network");
        assert!(drive::memory_mb() > 0);
    }
}
