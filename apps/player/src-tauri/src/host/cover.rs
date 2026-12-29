//! An album's cover, asked of a library that can be forgotten at any moment: the work behind the pages does so each
//! time it changed something, and the next one who asks reads it anew. "No cover" is only said when that is known: a
//! browser keeps the answer.

use std::sync::Mutex;

/// How often it is asked again when the library changes under the asking.
const TRIES: usize = 4;

/// The app's library, as far as covers go.
pub trait Shelf {
    /// Grows every time the library is forgotten.
    fn changes(&self) -> u64;
    /// Whether the library is in memory, with this album in it.
    fn has(&self, album: &str) -> bool;
    /// Reads the library, unless it is in memory. Whether this album is in it.
    fn read(&self, album: &str) -> Result<bool, String>;
    /// The cover of an album the library in memory has; also nothing when it was forgotten meanwhile.
    fn cover(&self, album: &str) -> Result<Option<String>, String>;
}

/// `reading` is held while the library is read, so that many who ask at once wait for one reading.
pub fn of(shelf: &impl Shelf, reading: &Mutex<()>, album: &str) -> Result<Option<String>, String> {
    for _ in 0..TRIES {
        if !shelf.has(album) {
            let _one = reading.lock().unwrap();
            if !shelf.has(album) && !shelf.read(album)? {
                return Ok(None);
            }
        }
        let before = shelf.changes();
        // Forgotten again as it was read.
        if !shelf.has(album) {
            continue;
        }
        let cover = shelf.cover(album)?;
        if cover.is_some() || shelf.changes() == before {
            return Ok(cover);
        }
    }
    Err("the library kept changing".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
    use std::time::Duration;

    /// A library with the album "a", which has a cover, and "bare", which has none.
    #[derive(Default)]
    struct Fake {
        changes: AtomicU64,
        kept: AtomicBool,
        reads: AtomicUsize,
        /// How many of the next readings, and of the next looks for a cover, the library is forgotten in.
        forgotten_reading: AtomicUsize,
        forgotten_looking: AtomicUsize,
    }

    impl Fake {
        fn forget(&self, times: &AtomicUsize) -> bool {
            let now = times.load(SeqCst) > 0;
            if now {
                times.fetch_sub(1, SeqCst);
                self.changes.fetch_add(1, SeqCst);
                self.kept.store(false, SeqCst);
            }
            now
        }
    }

    impl Shelf for Fake {
        fn changes(&self) -> u64 {
            self.changes.load(SeqCst)
        }
        fn has(&self, album: &str) -> bool {
            self.kept.load(SeqCst) && album != "gone"
        }
        fn read(&self, album: &str) -> Result<bool, String> {
            if !self.kept.load(SeqCst) {
                self.reads.fetch_add(1, SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                if !self.forget(&self.forgotten_reading) {
                    self.kept.store(true, SeqCst);
                }
            }
            Ok(album != "gone")
        }
        fn cover(&self, album: &str) -> Result<Option<String>, String> {
            let forgotten = self.forget(&self.forgotten_looking);
            Ok((album == "a" && !forgotten).then(|| "hash".into()))
        }
    }

    fn ask(shelf: &Fake, album: &str) -> Result<Option<String>, String> {
        of(shelf, &Mutex::default(), album)
    }

    #[test]
    fn an_album_has_no_cover_only_when_that_is_known() {
        let shelf = Fake::default();
        assert_eq!([ask(&shelf, "a"), ask(&shelf, "bare"), ask(&shelf, "gone")], [Ok(Some("hash".into())), Ok(None), Ok(None)]);
        assert_eq!(shelf.reads.load(SeqCst), 1);
    }

    #[test]
    fn a_library_forgotten_meanwhile_is_read_again_and_never_taken_for_an_album_without_a_cover() {
        for (reading, looking) in [(1, 0), (0, 1), (1, 1), (2, 1)] {
            let shelf = Fake { forgotten_reading: reading.into(), forgotten_looking: looking.into(), ..Fake::default() };
            assert_eq!(ask(&shelf, "a"), Ok(Some("hash".into())), "{reading} {looking}");
        }
        for (reading, looking) in [(9, 0), (0, 9)] {
            let shelf = Fake { forgotten_reading: reading.into(), forgotten_looking: looking.into(), ..Fake::default() };
            assert!(ask(&shelf, "a").is_err(), "it says so, for the browser to ask again");
        }
    }

    #[test]
    fn many_who_ask_at_once_wait_for_one_reading() {
        let (shelf, reading) = (Fake::default(), Mutex::default());
        std::thread::scope(|scope| {
            for _ in 0..12 {
                scope.spawn(|| assert_eq!(of(&shelf, &reading, "a"), Ok(Some("hash".into()))));
            }
        });
        assert_eq!(shelf.reads.load(SeqCst), 1);
    }
}
