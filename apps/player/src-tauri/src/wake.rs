//! Waking a disk early (Plan 8, Round P). When a title's page opens, its file is touched: a hard disk or a USB
//! drive that sleeps spins up while the page is read, not after Play. Near the end of a video, the file that
//! comes after it is touched the same way. What is read is the file's first and last piece, which is also what
//! the engine reads first (a film's index is at one end or the other), so Windows has it in memory by then.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How much is read at each end of a file.
const PIECE: usize = 512 * 1024;
/// A file touched this recently is not touched again: its disk is still awake.
const AGAIN_AFTER: Duration = Duration::from_secs(60);
/// How many files one request may name: a page's own file and the one after it, not a whole library.
const AT_ONCE: usize = 4;
/// How many files are remembered as touched.
const REMEMBERED: usize = 200;

/// The files touched lately, and when.
#[derive(Default)]
pub struct Wake {
    touched: Mutex<HashMap<String, Instant>>,
}

/// Whether a file is to be touched now; it is then written down as touched.
fn due(touched: &mut HashMap<String, Instant>, path: &str, now: Instant) -> bool {
    if touched.get(path).is_some_and(|at| now.duration_since(*at) < AGAIN_AFTER) {
        return false;
    }
    if touched.len() >= REMEMBERED {
        touched.retain(|_, at| now.duration_since(*at) < AGAIN_AFTER);
    }
    touched.insert(path.to_string(), now);
    true
}

/// Reads a file's first and last piece, and throws them away.
fn touch(path: &std::path::Path) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut piece = vec![0u8; PIECE];
    let mut read = |file: &mut std::fs::File| -> std::io::Result<()> {
        let mut got = 0;
        while got < PIECE {
            match file.read(&mut piece[got..])? {
                0 => break,
                n => got += n,
            }
        }
        Ok(())
    };
    read(&mut file)?;
    if size > 2 * PIECE as u64 {
        file.seek(SeekFrom::Start(size - PIECE as u64))?;
        read(&mut file)?;
    }
    Ok(())
}

/// Touches files of the library (or files the system handed the app), so that the disk they are on is awake when
/// one of them is played. Answers at once: the reading is done behind it. Any other path is passed over.
#[tauri::command]
pub fn wake_files(app: AppHandle, paths: Vec<String>) {
    let now = Instant::now();
    let wanted: Vec<String> = {
        let wake = app.state::<Wake>();
        let mut touched = wake.touched.lock().unwrap();
        paths.into_iter().take(AT_ONCE).filter(|p| !p.is_empty() && due(&mut touched, p, now)).collect()
    };
    if wanted.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for path in wanted {
            let began = Instant::now();
            // The checks reach the disk too: they are part of what waking it takes.
            if !crate::open::is_allowed(&app.state::<crate::open::OpenState>(), &path) && !crate::library::allowed(&app, &path) {
                continue;
            }
            if touch(std::path::Path::new(&path)).is_ok() {
                crate::perf::woke(&app, began);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_touched_once_while_its_disk_is_awake() {
        let mut touched = HashMap::new();
        let start = Instant::now();
        assert!(due(&mut touched, r"E:\Films\Heat (1995).mkv", start));
        assert!(!due(&mut touched, r"E:\Films\Heat (1995).mkv", start + Duration::from_secs(20)), "its page was opened again");
        assert!(due(&mut touched, r"E:\Films\Ronin (1998).mkv", start + Duration::from_secs(20)), "another file");
        assert!(due(&mut touched, r"E:\Films\Heat (1995).mkv", start + Duration::from_secs(90)), "the disk may sleep again by now");
    }

    #[test]
    fn only_the_files_touched_lately_are_remembered() {
        let mut touched = HashMap::new();
        let start = Instant::now();
        for i in 0..REMEMBERED {
            assert!(due(&mut touched, &format!("{i}.mkv"), start));
        }
        assert!(due(&mut touched, "one more.mkv", start + AGAIN_AFTER));
        assert_eq!(touched.len(), 1);
    }

    #[test]
    fn a_file_is_read_at_both_ends_whatever_its_size() {
        let dir = std::env::temp_dir().join(format!("pastel-wake-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for size in [0, 10, PIECE, 2 * PIECE + 1, 3 * PIECE] {
            let file = dir.join(format!("{size}.bin"));
            std::fs::write(&file, vec![7u8; size]).unwrap();
            assert!(touch(&file).is_ok(), "{size} bytes");
        }
        assert!(touch(&dir.join("not there.bin")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
