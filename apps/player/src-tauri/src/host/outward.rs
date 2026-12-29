//! The library as it may leave this computer: another device gets what the window shows while hidden titles are
//! locked, and never where a file is.

use crate::library::{LibPart, LibVideo, Library};
use crate::privacy;

/// The address a file will be played from. It stands where the file's path was: the same for the same file every
/// time, since the page keeps what it remembers of a file under it.
fn song(id: &str) -> String {
    format!("/api/media/t/{id}")
}

fn film(id: &str) -> String {
    format!("/api/media/v/{id}")
}

/// Without what is hidden, whatever the window shows right now, and with no path of this computer. A path added to
/// the library's types has to be replaced here too.
pub fn for_browser(lib: Library) -> Library {
    let mut lib = privacy::without_hidden(lib);
    lib.roots = (1..=lib.roots.len()).map(|n| n.to_string()).collect();
    for t in &mut lib.tracks {
        t.path = song(&t.id);
    }
    lib.movies.iter_mut().for_each(video);
    for s in &mut lib.series {
        s.episodes.iter_mut().chain(&mut s.extras).for_each(video);
    }
    lib
}

fn video(v: &mut LibVideo) {
    v.path = film(&v.id);
    parts(&mut v.parts);
    for version in &mut v.versions {
        version.path = film(&version.id);
        parts(&mut version.parts);
    }
    v.extras.iter_mut().for_each(video);
}

fn parts(list: &mut [LibPart]) {
    for p in list {
        p.path = film(&p.id);
    }
}
