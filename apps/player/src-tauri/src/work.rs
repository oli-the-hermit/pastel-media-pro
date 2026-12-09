//! One budget for the work done behind the pages (Plan 8, Round Q): a film's frames, the timeline's sheets, what is
//! in a file, an import's reads. It says how many pieces run at once (from the processor's cores), lets what a page
//! shows or the playing video needs go first, holds the rest back while a video plays (and off spinning disks, where
//! the film may be), and keeps a spinning disk to one reader at a time for what can wait.
//!
//! It knows nothing of the app (no Tauri, no database, no mpv): Pastel Studio Pro's Rust side can take it as it is.
//! `disk` says what kind of place a file is on, which the budget uses and the speed report shows.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How soon a piece of work is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    /// A page shows it, the video that plays needs it, or the person asked for it (an import).
    Now,
    /// The rest of the library, behind everything else.
    Later,
}

/// What the machine allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// How many pieces of work run at once.
    pub lanes: usize,
    /// How many of those that can wait run while a video plays (what is wanted now always gets a lane).
    pub while_playing: usize,
}

impl Budget {
    /// A quarter of the cores, one to four lanes; on eight cores and more, one piece that can wait goes on while a
    /// video plays.
    pub fn for_cores(cores: usize) -> Budget {
        let cores = cores.max(1);
        Budget { lanes: (cores / 4).clamp(1, 4), while_playing: usize::from(cores >= 8) }
    }

    pub fn of_this_machine() -> Budget {
        Budget::for_cores(std::thread::available_parallelism().map_or(2, |n| n.get()))
    }

    /// How many files an import reads at once on a place of this kind (`disk::kind`'s words): two where every read
    /// moves a disk's head (more of them only make it go back and forth), more on a solid-state drive.
    pub fn readers(&self, place: &str) -> usize {
        if disk::spins(place) {
            2
        } else if place.ends_with("ssd") {
            (self.lanes * 2).clamp(4, 8)
        } else {
            4
        }
    }
}

/// A drive a piece of work reads from: its root ("D:", a share) and whether it spins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub root: String,
    pub spins: bool,
}

/// What was done of one kind of work since the start, for the speed report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub count: u64,
    /// Doing it, all added up, and the longest one.
    pub total_ms: f64,
    pub slowest_ms: f64,
    /// Waiting for a lane, all added up.
    pub waited_ms: f64,
}

#[derive(Default)]
struct State {
    now: usize,
    later: usize,
    /// Pieces wanted now that wait for a lane: what can wait lets them pass.
    waiting_now: usize,
    /// How many pieces read from each drive.
    reading: HashMap<String, usize>,
    done: HashMap<&'static str, Tally>,
}

/// The lanes, shared by every kind of work.
pub struct Scheduler {
    budget: Budget,
    playing: Box<dyn Fn() -> bool + Send + Sync>,
    state: Mutex<State>,
    turn: Condvar,
}

/// A lane, held while one piece of work is done; given back when it is dropped.
pub struct Permit<'a> {
    scheduler: &'a Scheduler,
    kind: &'static str,
    urgency: Urgency,
    place: Option<String>,
    began: Instant,
    waited: Duration,
}

impl Permit<'_> {
    /// How long it waited for its lane.
    pub fn waited(&self) -> Duration {
        self.waited
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let took = self.began.elapsed().as_secs_f64() * 1000.0;
        let mut s = self.scheduler.state.lock().unwrap();
        match self.urgency {
            Urgency::Now => s.now -= 1,
            Urgency::Later => s.later -= 1,
        }
        if let Some(root) = &self.place {
            if let Some(n) = s.reading.get_mut(root) {
                *n -= 1;
                if *n == 0 {
                    s.reading.remove(root);
                }
            }
        }
        let t = s.done.entry(self.kind).or_default();
        t.count += 1;
        t.total_ms += took;
        t.slowest_ms = t.slowest_ms.max(took);
        t.waited_ms += self.waited.as_secs_f64() * 1000.0;
        drop(s);
        // The Logs page of a debug build: each piece of work, by its kind.
        #[cfg(debug_assertions)]
        {
            let area = match self.kind {
                "frames" | "scrub" => "pictures",
                "import" => "library",
                _ => "files",
            };
            dev_span!(area, self.kind, self.began, None);
        }
        self.scheduler.turn.notify_all();
    }
}

/// How often a piece that waits looks again whether a video still plays (nothing tells it when one stops).
const LOOK_AGAIN: Duration = Duration::from_millis(500);

impl Scheduler {
    /// `playing` says whether a video plays now; it is asked without the scheduler's lock held.
    pub fn new(budget: Budget, playing: impl Fn() -> bool + Send + Sync + 'static) -> Scheduler {
        Scheduler { budget, playing: Box::new(playing), state: Mutex::new(State::default()), turn: Condvar::new() }
    }

    pub fn budget(&self) -> Budget {
        self.budget
    }

    fn may_run(&self, s: &State, urgency: Urgency, place: Option<&Place>, playing: bool) -> bool {
        let running = s.now + s.later;
        match urgency {
            // What is wanted now never waits for what can wait: it always has a lane of its own.
            Urgency::Now => s.now == 0 || running < self.budget.lanes,
            Urgency::Later => {
                let limit = if playing { self.budget.while_playing } else { self.budget.lanes };
                // While a video plays, a spinning disk is left to it (the film may be on it): what can wait reads
                // only from the others.
                let disk_free = place.is_none_or(|p| !p.spins || (!playing && !s.reading.contains_key(&p.root)));
                s.waiting_now == 0 && running < limit && disk_free
            }
        }
    }

    /// Waits for a lane. `give_up` is asked while it waits: when it says yes, nothing is taken (something more
    /// urgent came for the one who asked).
    pub fn take_unless(&self, kind: &'static str, urgency: Urgency, place: Option<&Place>, give_up: impl Fn() -> bool) -> Option<Permit<'_>> {
        let began = Instant::now();
        let mut counted = false;
        loop {
            let playing = urgency == Urgency::Later && (self.playing)();
            let mut s = self.state.lock().unwrap();
            if self.may_run(&s, urgency, place, playing) {
                if counted {
                    s.waiting_now -= 1;
                }
                match urgency {
                    Urgency::Now => s.now += 1,
                    Urgency::Later => s.later += 1,
                }
                if let Some(p) = place {
                    *s.reading.entry(p.root.clone()).or_default() += 1;
                }
                return Some(Permit { scheduler: self, kind, urgency, place: place.map(|p| p.root.clone()), began: Instant::now(), waited: began.elapsed() });
            }
            if urgency == Urgency::Now && !counted {
                s.waiting_now += 1;
                counted = true;
            }
            let (s, _) = self.turn.wait_timeout(s, LOOK_AGAIN).unwrap();
            drop(s);
            if give_up() {
                if counted {
                    self.state.lock().unwrap().waiting_now -= 1;
                    self.turn.notify_all();
                }
                return None;
            }
        }
    }

    /// Waits for a lane, however long it takes.
    pub fn take(&self, kind: &'static str, urgency: Urgency, place: Option<&Place>) -> Permit<'_> {
        self.take_unless(kind, urgency, place, || false).expect("never given up")
    }

    /// Wakes those that wait, so they look again (a video stopped, something more urgent came).
    pub fn nudge(&self) {
        self.turn.notify_all();
    }

    /// What was done of each kind of work, by kind.
    pub fn tallies(&self) -> Vec<(&'static str, Tally)> {
        let mut out: Vec<_> = self.state.lock().unwrap().done.iter().map(|(k, t)| (*k, t.clone())).collect();
        out.sort_by_key(|(k, _)| *k);
        out
    }
}

/// What kind of place a drive is.
pub mod disk {
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// "D:" for a file on a drive, "\\server\share" for one on a network path, nothing for anything else.
    pub fn root_of(path: &str) -> String {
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

    /// Whether every read on a place of this kind moves something: a disk's head, a disc, a slow stick.
    pub fn spins(kind: &str) -> bool {
        matches!(kind, "hard disk" | "usb hard disk" | "usb drive" | "disc" | "removable")
    }

    /// What kind of place a file is on (`kind`'s words), asked of the drive once per root and then kept.
    pub fn kind_of(path: &str) -> Option<String> {
        static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
        let root = root_of(path);
        if root.is_empty() {
            return None;
        }
        Some(KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).entry(root.clone()).or_insert_with(|| kind(&root)).clone())
    }

    /// The place a file is on.
    pub fn place_of(path: &str) -> Option<super::Place> {
        let kind = kind_of(path)?;
        Some(super::Place { spins: spins(&kind), root: root_of(path) })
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    fn quiet(lanes: usize, while_playing: usize) -> Scheduler {
        Scheduler::new(Budget { lanes, while_playing }, || false)
    }

    #[test]
    fn the_budget_follows_the_cores() {
        assert_eq!(Budget::for_cores(1), Budget { lanes: 1, while_playing: 0 });
        assert_eq!(Budget::for_cores(4), Budget { lanes: 1, while_playing: 0 });
        assert_eq!(Budget::for_cores(8), Budget { lanes: 2, while_playing: 1 });
        assert_eq!(Budget::for_cores(16), Budget { lanes: 4, while_playing: 1 });
        assert_eq!(Budget::for_cores(64), Budget { lanes: 4, while_playing: 1 });
        let b = Budget::for_cores(16);
        assert_eq!((b.readers("hard disk"), b.readers("usb hard disk"), b.readers("ssd"), b.readers("usb ssd"), b.readers("network")), (2, 2, 8, 8, 4));
        assert_eq!(Budget::for_cores(4).readers("ssd"), 4);
    }

    #[test]
    fn no_more_run_at_once_than_there_are_lanes() {
        let s = quiet(2, 1);
        let (running, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _lane = s.take("frames", Urgency::Later, None);
                    let n = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(n, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(20));
                    running.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(most.load(Ordering::SeqCst), 2);
        let t = s.tallies();
        assert_eq!((t[0].0, t[0].1.count), ("frames", 8));
        assert!(t[0].1.waited_ms > 0.0 && t[0].1.slowest_ms >= 20.0);
    }

    #[test]
    fn what_is_wanted_now_always_has_a_lane_and_goes_first() {
        let s = quiet(1, 0);
        let later = s.take("tech", Urgency::Later, None);
        // Every lane is taken by what can wait: what is wanted now runs all the same.
        let now = s.take("frames", Urgency::Now, None);
        // A second one wanted now waits for the first, and what can wait lets it pass.
        let order = Mutex::new(vec![]);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _l = s.take("frames", Urgency::Now, None);
                order.lock().unwrap().push("now");
            });
            std::thread::sleep(Duration::from_millis(30));
            scope.spawn(|| {
                let _l = s.take("tech", Urgency::Later, None);
                order.lock().unwrap().push("later");
            });
            std::thread::sleep(Duration::from_millis(30));
            drop(later);
            std::thread::sleep(Duration::from_millis(30));
            drop(now);
        });
        assert_eq!(*order.lock().unwrap(), ["now", "later"]);
    }

    #[test]
    fn what_can_wait_is_held_back_while_a_video_plays() {
        let playing = Arc::new(AtomicBool::new(true));
        let p = playing.clone();
        let s = Scheduler::new(Budget { lanes: 4, while_playing: 1 }, move || p.load(Ordering::SeqCst));
        let one = s.take("frames", Urgency::Later, None);
        let started = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _l = s.take("frames", Urgency::Later, None);
                started.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(!started.load(Ordering::SeqCst), "one piece at most while a video plays");
            // What the video that plays needs is not held back.
            drop(s.take("scrub", Urgency::Now, None));
            playing.store(false, Ordering::SeqCst);
            // Nothing tells it the video stopped: it looks again by itself.
        });
        assert!(started.load(Ordering::SeqCst));
        drop(one);
        // With no lane for what can wait while playing, nothing of it runs.
        let none = Scheduler::new(Budget { lanes: 4, while_playing: 0 }, || true);
        assert!(none.take_unless("tech", Urgency::Later, None, || true).is_none());
        assert!(none.take_unless("scrub", Urgency::Now, None, || true).is_some());
        // A spinning disk is the playing film's: what can wait reads from the others only.
        let some = Scheduler::new(Budget { lanes: 4, while_playing: 1 }, || true);
        let hdd = Place { root: "E:".into(), spins: true };
        let ssd = Place { root: "C:".into(), spins: false };
        assert!(some.take_unless("tech", Urgency::Later, Some(&hdd), || true).is_none());
        assert!(some.take_unless("tech", Urgency::Later, Some(&ssd), || true).is_some());
    }

    #[test]
    fn a_spinning_disk_has_one_reader_for_what_can_wait() {
        let s = quiet(4, 1);
        let hdd = Place { root: "E:".into(), spins: true };
        let ssd = Place { root: "C:".into(), spins: false };
        let first = s.take("frames", Urgency::Later, Some(&hdd));
        assert!(s.take_unless("frames", Urgency::Later, Some(&hdd), || true).is_none(), "the disk is read already");
        assert!(s.take_unless("frames", Urgency::Later, Some(&ssd), || true).is_some(), "another drive is free");
        {
            let _two = s.take_unless("frames", Urgency::Later, Some(&ssd), || true);
            assert!(s.take_unless("frames", Urgency::Later, Some(&ssd), || true).is_some(), "a solid-state drive has many");
        }
        assert!(s.take_unless("frames", Urgency::Now, Some(&hdd), || true).is_some(), "what is wanted now goes on");
        drop(first);
        assert!(s.take_unless("frames", Urgency::Later, Some(&hdd), || true).is_some());
    }

    #[test]
    fn a_wait_can_be_given_up_and_leaves_nothing_behind() {
        let s = quiet(1, 0);
        let held = s.take("frames", Urgency::Now, None);
        let tries = AtomicUsize::new(0);
        assert!(s.take_unless("frames", Urgency::Now, None, || tries.fetch_add(1, Ordering::SeqCst) >= 1).is_none());
        drop(held);
        // The one that gave up is not counted as waiting: what can wait runs.
        assert!(s.take_unless("tech", Urgency::Later, None, || true).is_some());
    }

    #[test]
    fn a_files_place_is_its_drive_or_its_share_never_its_folder() {
        assert_eq!(disk::root_of(r"d:\films\a.mkv"), "D:");
        assert_eq!(disk::root_of(r"\\?\E:\a.mkv"), "E:");
        assert_eq!(disk::root_of(r"\\nas\media\films\a.mkv"), r"\\nas\media");
        assert_eq!(disk::root_of(r"\\?\UNC\nas\media\a.mkv"), r"\\nas\media");
        assert_eq!(disk::root_of("a.mkv"), "");
        assert!(disk::spins("usb hard disk") && !disk::spins("ssd") && !disk::spins("network"));
        assert_eq!(disk::place_of("a.mkv"), None);
    }
}
