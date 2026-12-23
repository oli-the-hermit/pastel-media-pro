//! One album per album and one song per song (ux.md §6, revision 2026-12-11): which albums are the same album,
//! which of an album's files are the same song, which copy of a song shows and plays, and the order of an album's
//! songs. Nothing here reads a file or the database.

use crate::library::LibTrack;
use crate::music_score::folded;
use crate::parse;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;

/// Words that say which edition of an album this is, not which album.
const EDITION: &[&str] = &[
    "deluxe", "remaster", "remastered", "remasterizado", "edition", "expanded", "anniversary", "bonus", "reissue", "special", "collector", "collectors", "legacy", "explicit",
    "clean", "limited", "platinum", "super",
];
/// Words that make what stands with them another thing: a second disc, a concert.
const ANOTHER: &[&str] = &["disc", "disk", "cd", "vol", "volume", "part", "live"];
/// Words that say which transfer of a song this is, not which song: "Live", "Demo", "Acoustic", "Remix", "Mono"
/// are not among them.
const TRANSFER: &[&str] = &["remaster", "remastered", "remasterizado", "digital", "album", "version", "explicit", "clean", "bonus", "track", "anniversary", "edition", "deluxe"];
/// The formats that keep every bit. An ".m4a" may be either: `lossless` asks its bit depth.
const LOSSLESS: &[&str] = &["flac", "wav", "aif", "aiff", "ape", "wv", "tta", "dsf", "dff", "alac"];

fn names_an_edition(tail: &str) -> bool {
    let words = parse::words(tail);
    words.iter().any(|w| EDITION.contains(&w.as_str())) && !words.iter().any(|w| ANOTHER.contains(&w.as_str()))
}

fn names_a_transfer(tail: &str) -> bool {
    // "2011 Remaster", "40th Anniversary Edition": the numbers say nothing
    let words: Vec<String> = parse::words(tail).into_iter().filter(|w| !w.starts_with(|c: char| c.is_ascii_digit())).collect();
    match words.first().map(String::as_str) {
        None => false,
        Some("feat" | "ft" | "featuring") => true,
        Some(_) => words.iter().all(|w| TRANSFER.contains(&w.as_str())),
    }
}

/// A title without what stands at its end in brackets or after a dash, as long as that is `beside` the point.
fn without(title: &str, beside: fn(&str) -> bool) -> String {
    let mut t = title.trim();
    loop {
        let cut = match t.chars().last() {
            Some(')') => t.rfind('(').map(|at| (at, &t[at + 1..t.len() - 1])),
            Some(']') => t.rfind('[').map(|at| (at, &t[at + 1..t.len() - 1])),
            _ => t.rfind(" - ").map(|at| (at, &t[at + 3..])),
        };
        match cut {
            Some((at, tail)) if beside(tail) && !t[..at].trim_end().is_empty() => t = t[..at].trim_end(),
            _ => return t.to_string(),
        }
    }
}

/// An album's title without its edition's words: "OK Computer (Collector's Edition) [Remastered]", "Blue - Deluxe
/// Edition". "Blue (Disc 2)" and "Blue (Live)" stay as they are.
pub fn album_plain(title: &str) -> String {
    without(title, names_an_edition)
}

/// A song's title without its transfer's words: "Carey (2021 Remaster)", "Carey - Remastered", "Carey (feat. X)".
pub fn song_plain(title: &str) -> String {
    without(title, names_a_transfer)
}

/// A name as albums and artists are told apart by: its words, lower case, without accents or punctuation; a name
/// that is nothing but punctuation ("!!!") stays itself.
pub fn name_key(name: &str) -> String {
    Some(folded(name)).filter(|f| !f.is_empty()).unwrap_or_else(|| name.trim().to_lowercase())
}

/// What an album is told apart by: its title without its edition's words.
pub fn album_key(title: &str) -> String {
    Some(folded(&album_plain(title))).filter(|f| !f.is_empty()).unwrap_or_else(|| title.trim().to_lowercase())
}

/// A file's bitrate from its size and length, for a song whose own was not read yet: a little high, since the
/// file holds its tags and cover too.
pub fn estimated_kbps(size: u64, secs: f64) -> u32 {
    if size == 0 || secs <= 0.0 {
        return 0;
    }
    (size as f64 * 8.0 / secs / 1000.0).round() as u32
}

/// Whether a file keeps every bit: by its format; an ".m4a" by its bit depth (only Apple Lossless names one), or
/// by a bitrate no AAC file reaches while that was not read yet.
pub fn lossless(path: &str, bit_depth: u8, kbps: u32) -> bool {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    LOSSLESS.contains(&ext.as_str()) || (matches!(ext.as_str(), "m4a" | "mp4") && (bit_depth > 0 || kbps > 500))
}

/// How good a copy of a song a file is: one that can be played before one that can't, lossless before lossy (and
/// among lossless the finer one), then the higher bitrate, then the one added first.
fn worth(t: &LibTrack) -> (bool, bool, u8, u32, u32, Reverse<i64>, Reverse<String>) {
    let fine = if t.lossless { (t.bit_depth, t.sample_rate) } else { (0, 0) };
    (!t.missing && !t.unplayable, t.lossless, fine.0, fine.1, t.kbps, Reverse(t.added_at), Reverse(t.path.to_lowercase()))
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// A name as it is put in order: lower case, its numbers read as numbers ("2 Song" before "10 Song").
pub fn natural(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let mut digits = String::new();
    for c in name.to_lowercase().chars().chain(std::iter::once('\0')) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{:0>8}", digits.trim_start_matches('0')));
            digits.clear();
        }
        if c != '\0' {
            out.push(c);
        }
    }
    out
}

/// A song's place in its album: by disc and number; one with no number comes after those that have one, by its
/// file's name.
pub fn place(t: &LibTrack) -> (u32, bool, u32, String) {
    (t.disc.unwrap_or(1), t.number.is_none(), t.number.unwrap_or(0), natural(&file_name(&t.path)))
}

/// The number a song's file name starts with, its disc when the name gives one, and the rest of the name:
/// "07 - Title", "07. Title", "07 Title", "1-07 Title". Not "99 Luftballons" or "1979".
pub fn number_in_name(stem: &str) -> Option<(Option<u32>, u32, &str)> {
    let digits = stem.chars().take_while(|c| c.is_ascii_digit()).count();
    let after = &stem[digits..];
    fn rest_of(s: &str) -> &str {
        s.trim_start_matches([' ', '-', '.', '_'])
    }
    // "1-07 Title", "2.03 - Title": a disc, then a number of two digits
    if digits == 1 && after.starts_with(['-', '.']) {
        let second = after[1..].chars().take_while(|c| c.is_ascii_digit()).count();
        let (number, tail) = after[1..].split_at(second);
        if second == 2 && tail.starts_with([' ', '-', '.', '_']) && !rest_of(tail).is_empty() {
            return Some((stem[..1].parse().ok().filter(|d| *d > 0), number.parse().ok()?, rest_of(tail)));
        }
    }
    let rest = rest_of(after);
    let marked = after.trim_start().starts_with(['-', '.', '_']) || (stem.starts_with('0') && after.starts_with(' '));
    ((1..=3).contains(&digits) && marked && !rest.is_empty()).then(|| stem[..digits].parse().ok().map(|n| (None, n, rest)))?
}

/// Two files of one album that carry the same title are the same song when their numbers agree or their lengths
/// are within ten seconds (a length that is not known fits any). Two files of one folder with two numbers are two
/// songs, whatever their lengths: an album may have three interludes. So are two files on two discs: a set may hold
/// the stereo songs and the mono ones.
fn same_song(a: &LibTrack, b: &LibTrack) -> bool {
    let dir = |t: &LibTrack| Path::new(&t.path).parent().map(|d| d.to_string_lossy().to_lowercase()).unwrap_or_default();
    if a.disc.zip(b.disc).is_some_and(|(a, b)| a != b) {
        return false;
    }
    let numbered = a.number.is_some() && b.number.is_some();
    let same_place = numbered && a.number == b.number && a.disc.unwrap_or(1) == b.disc.unwrap_or(1);
    if numbered && !same_place && dir(a) == dir(b) {
        return false;
    }
    same_place || a.duration <= 0.0 || b.duration <= 0.0 || (a.duration - b.duration).abs() <= 10.0
}

/// Makes one song of the files of an album that are the same song: the best copy stays (`worth`), with the number,
/// disc and year another copy names when its own tags name none; the others are marked as its copies. The ids of
/// the songs that show, in the album's order. `by_artist`: the songs that have no album are told apart by their
/// artist too.
pub fn one_of_each(songs: &mut [&mut LibTrack], by_artist: bool) -> Vec<String> {
    for s in songs.iter_mut() {
        (s.copy_of, s.copies) = (None, 0);
    }
    let name = |t: &LibTrack| {
        let title = Some(folded(&song_plain(&t.title))).filter(|f| !f.is_empty()).unwrap_or_else(|| t.title.trim().to_lowercase());
        if by_artist {
            format!("{title}\u{1}{}", name_key(&t.artist))
        } else {
            title
        }
    };
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut named: HashMap<String, Vec<usize>> = HashMap::new();
    for i in 0..songs.len() {
        let of = named.entry(name(songs[i])).or_default();
        match of.iter().copied().find(|g| groups[*g].iter().any(|j| same_song(songs[*j], songs[i]))) {
            Some(g) => groups[g].push(i),
            None => {
                of.push(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    let mut shown = vec![];
    for group in groups {
        let best = group.iter().copied().max_by_key(|i| worth(songs[*i])).unwrap_or(group[0]);
        let others: Vec<usize> = group.into_iter().filter(|i| *i != best).collect();
        let (id, number, disc, year) = (
            songs[best].id.clone(),
            others.iter().find_map(|i| songs[*i].number),
            others.iter().find_map(|i| songs[*i].disc),
            others.iter().find_map(|i| songs[*i].year),
        );
        let kept = &mut *songs[best];
        (kept.number, kept.disc, kept.year, kept.copies) = (kept.number.or(number), kept.disc.or(disc), kept.year.or(year), others.len() as u32);
        for i in others {
            songs[i].copy_of = Some(id.clone());
        }
        shown.push(best);
    }
    shown.sort_by_cached_key(|i| place(songs[*i]));
    shown.into_iter().map(|i| songs[i].id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, number: Option<u32>, secs: f64, path: &str, kbps: u32) -> LibTrack {
        LibTrack { id: id.into(), title: title.into(), number, duration: secs, path: path.into(), kbps, lossless: lossless(path, 0, kbps), ..Default::default() }
    }

    #[test]
    fn an_editions_words_are_not_the_albums_name_and_a_transfers_are_not_the_songs() {
        assert_eq!(album_plain("OK Computer (Collector's Edition) [Remastered]"), "OK Computer");
        assert_eq!(album_plain("Blue - Deluxe Edition"), "Blue");
        assert_eq!(album_plain("Blue (2021 Remaster)"), "Blue");
        // Another disc, a concert and a name of its own stay
        assert_eq!(album_plain("Blue (Disc 2)"), "Blue (Disc 2)");
        assert_eq!(album_plain("Blue (Live)"), "Blue (Live)");
        assert_eq!(album_plain("(Deluxe)"), "(Deluxe)");
        assert_eq!(album_key("Blue (Deluxe Edition)"), album_key("BLUE"));
        assert_ne!(album_key("Led Zeppelin II"), album_key("Led Zeppelin"));
        assert_eq!(name_key("!!!"), "!!!");
        assert_eq!(song_plain("Carey (2021 Remaster)"), "Carey");
        assert_eq!(song_plain("Carey - Remastered 2011"), "Carey");
        assert_eq!(song_plain("Carey (feat. Someone) [Album Version]"), "Carey");
        for own in ["Carey (Live)", "Carey (Demo)", "Carey (Acoustic Version)", "Carey - Live at the BBC", "Carey (Mono)"] {
            assert_eq!(song_plain(own), own);
        }
    }

    #[test]
    fn a_number_is_read_from_a_file_name_and_names_are_put_in_order_as_numbers() {
        assert_eq!(number_in_name("07 - Marche Funebre"), Some((None, 7, "Marche Funebre")));
        assert_eq!(number_in_name("07. Untitled"), Some((None, 7, "Untitled")));
        assert_eq!(number_in_name("07 Untitled"), Some((None, 7, "Untitled")));
        assert_eq!(number_in_name("1-07 Carey"), Some((Some(1), 7, "Carey")));
        assert_eq!(number_in_name("2.03 - Carey"), Some((Some(2), 3, "Carey")));
        for none in ["99 Luftballons", "1979", "7 Rings", "Carey", "07"] {
            assert_eq!(number_in_name(none), None, "{none}");
        }
        let mut names = vec!["10 song.mp3", "2 song.mp3", "Song 12.mp3", "song 3.mp3"];
        names.sort_by_key(|n| natural(n));
        assert_eq!(names, ["2 song.mp3", "10 song.mp3", "song 3.mp3", "Song 12.mp3"]);
    }

    #[test]
    fn the_same_song_twice_is_one_song_and_its_best_copy_stays() {
        let mut songs = vec![
            song("mp3", "Carey", None, 182.0, r"D:\a\Blue\carey.mp3", 320),
            song("flac", "Carey (2021 Remaster)", Some(4), 183.5, r"D:\b\Blue\04 Carey.flac", 900),
            song("low", "Carey", Some(4), 182.0, r"D:\c\Blue\04 Carey.mp3", 128),
            song("live", "Carey (Live)", Some(11), 190.0, r"D:\b\Blue\11 Carey (Live).flac", 900),
            // An album's interludes: one folder, two numbers
            song("i1", "Interlude", Some(2), 30.0, r"D:\b\Blue\02 Interlude.flac", 900),
            song("i2", "Interlude", Some(7), 33.0, r"D:\b\Blue\07 Interlude.flac", 900),
            // The same title at another length is another recording
            song("long", "Blue", None, 400.0, r"D:\a\Blue\blue long.mp3", 320),
            song("blue", "Blue", Some(5), 180.0, r"D:\b\Blue\05 Blue.flac", 900),
        ];
        let shown = one_of_each(&mut songs.iter_mut().collect::<Vec<_>>(), false);
        assert_eq!(shown, ["i1", "flac", "blue", "i2", "live", "long"]);
        let of = |id: &str| songs.iter().find(|s| s.id == id).unwrap();
        assert_eq!((of("flac").copies, of("mp3").copy_of.as_deref(), of("low").copy_of.as_deref()), (2, Some("flac"), Some("flac")));
        assert_eq!((of("i1").copies, of("long").copy_of.as_deref()), (0, None));

        // A copy that can't be played, or whose file is gone, is the last one taken; a number comes from any copy
        let mut two = vec![song("flac", "Carey", None, 182.0, r"D:\b\carey.flac", 900), song("mp3", "Carey", Some(4), 182.0, r"D:\a\04 carey.mp3", 192)];
        two[0].missing = true;
        assert_eq!(one_of_each(&mut two.iter_mut().collect::<Vec<_>>(), false), ["mp3"]);
        two[0].missing = false;
        assert_eq!(one_of_each(&mut two.iter_mut().collect::<Vec<_>>(), false), ["flac"]);
        assert_eq!((two[0].number, two[0].copies, two[1].copy_of.as_deref()), (Some(4), 1, Some("flac")));

        // Songs without an album: the same title by two artists is two songs
        let mut loose = vec![song("a", "Intro", None, 60.0, r"D:\x\intro.mp3", 192), song("b", "Intro", None, 60.0, r"D:\y\intro.mp3", 192)];
        (loose[0].artist, loose[1].artist) = ("One".into(), "Two".into());
        assert_eq!(one_of_each(&mut loose.iter_mut().collect::<Vec<_>>(), true).len(), 2);
        assert_eq!(one_of_each(&mut loose.iter_mut().collect::<Vec<_>>(), false).len(), 1);
    }

    #[test]
    fn lossless_is_told_by_the_format_and_an_m4a_by_its_bit_depth() {
        assert!(lossless(r"D:\a\song.FLAC", 0, 0) && lossless(r"D:\a\song.m4a", 16, 0) && lossless(r"D:\a\song.m4a", 0, 800));
        assert!(!lossless(r"D:\a\song.m4a", 0, 256) && !lossless(r"D:\a\song.mp3", 0, 320) && !lossless(r"D:\a\song.ogg", 0, 500));
        assert_eq!((estimated_kbps(4_000_000, 100.0), estimated_kbps(0, 100.0), estimated_kbps(5, 0.0)), (320, 0, 0));
    }
}
