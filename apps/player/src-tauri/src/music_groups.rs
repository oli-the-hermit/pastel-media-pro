//! Songs into albums (ux.md §6, revisions 2026-12-11 and 2026-12-23): by the album's artist and title read loosely,
//! a set of several discs as one album with its discs in order, a compilation as one album, and what the person
//! wrote themselves (`music_edits.rs`) over what the files say. Nothing here reads a file or the database.
//!
//! What an album is asked about by and kept under (`LibAlbum::key`) is made of the names the files give, never of
//! the person's: an album that is renamed keeps its match, its heart and its place on the screen.

use crate::albums::{album_key, album_plain, name_key, number_in_name, one_of_each, place};
use crate::edits::Was;
use crate::library::{AlbumSaid, LibAlbum, LibTrack};
use crate::music_edits::{MusicEdits, Words};
use crate::music_score::folded;
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const NUMBERS: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
/// "Greatest Hits CD2", "Greatest Hits, Disc 2", "Greatest Hits Disc Two": no brackets and no dash.
static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(.*[^\s,:;_-])[\s,:;_-]+(?:(?:disc|disk|cd)[\s_]*#?(\d{1,2})|(?:disc|disk)\s+(one|two|three|four|five|six|seven|eight|nine|ten))$").unwrap());
/// "Greatest Hits: CD 3 Paris 1937", "Greatest Hits, Disc Two - Live": the disc after a comma or a colon, then a name of its own.
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(.*[^\s,:;_-])\s*[,:;]\s*(?:(?:disc|disk|cd)[\s_]*#?(\d{1,2})|(?:disc|disk)\s+(one|two|three|four|five|six|seven|eight|nine|ten))\b(.+)$").unwrap());
/// What stands after the disc in a text that names one at its start: "CD3 - Paris 1937", "disc two: Live".
static AFTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\W*(?:disco|disc|disk|cd)[\W_]*(?:\d{1,2}|one|two|three|four|five|six|seven|eight|nine|ten)(?:\b|_)(.*)$").unwrap());
/// "2 of 3", "2/3": how many discs there are is no part of a disc's name.
static OF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[\s_]*(?:of|de|/)[\s_]*\d{1,2}\b").unwrap());

fn number_of(word: &str) -> Option<u32> {
    if let Some(at) = NUMBERS.iter().position(|n| *n == word) {
        return Some(at as u32 + 1);
    }
    word.parse().ok().filter(|n| (1..=99).contains(n) && word.len() <= 2)
}

/// The disc a text names when it starts with one: "CD1", "Disc 2", "disc two", "CD 2 of 3", "Disc 2: Live". With
/// `disco`, "Disco 2" too: only where nothing else could be meant ("Disco 2" is an album's name as well).
fn marker(text: &str, disco: bool) -> Option<u32> {
    let text = folded(text);
    let mut words = text.split_whitespace();
    let first = words.next()?;
    let (word, stuck) = first.split_at(first.find(|c: char| c.is_ascii_digit()).unwrap_or(first.len()));
    let names_a_disc = matches!(word, "disc" | "disk" | "cd") || (disco && word == "disco");
    names_a_disc.then(|| number_of(if stuck.is_empty() { words.next()? } else { stuck }))?
}

/// A disc's own name, of what stands after its number: "Paris 1937". Nothing when only an edition's words or a number do.
fn own_name(after: &str) -> Option<String> {
    let edge = |c: char| c.is_whitespace() || "-–—·:;,._()[]".contains(c);
    let after = after.replace('_', " ");
    let name = OF.replace(&after, "").trim_matches(edge).to_string();
    // A bracket that was opened inside the name is closed again
    let name = if name.contains('(') && !name.contains(')') { format!("{name})") } else { name };
    (name.chars().any(char::is_alphabetic) && !crate::names::only_added(&name)).then_some(name)
}

/// The name in a text that starts with a disc ("CD3 - Paris 1937").
fn after_marker(text: &str) -> Option<String> {
    own_name(&AFTER.captures(text)?[1])
}

/// An album's title without the disc it names at its end, and that disc: "Blue (Disc 2)", "Blue [CD2]", "Blue - Disc
/// Two: Live", "Blue CD 2", "Blue: CD 3 Paris". An edition's words after it stay ("Blue (Disc 2) [Remastered]" is "Blue [Remastered]").
pub fn without_disc(title: &str) -> Option<(String, u32)> {
    split_disc(title).map(|(base, disc, _)| (base, disc))
}

/// The same, with the disc's own name when it has one.
fn split_disc(title: &str) -> Option<(String, u32, Option<String>)> {
    let mut t = title.trim();
    let mut after: Vec<&str> = vec![];
    let with = |base: &str, after: &[&str]| std::iter::once(base.trim_end()).chain(after.iter().rev().copied()).collect::<Vec<_>>().join(" ");
    loop {
        if let Some(c) = BARE.captures(t).or_else(|| NAMED.captures(t)) {
            let disc = c.get(2).or(c.get(3)).and_then(|n| number_of(&n.as_str().to_lowercase()))?;
            return Some((with(&c[1], &after), disc, c.get(4).and_then(|n| own_name(n.as_str()))));
        }
        let (at, tail) = match t.chars().last()? {
            ')' => t.rfind('(').map(|at| (at, &t[at + 1..t.len() - 1])),
            ']' => t.rfind('[').map(|at| (at, &t[at + 1..t.len() - 1])),
            _ => t.rfind(" - ").map(|at| (at, &t[at + 3..])),
        }?;
        if t[..at].trim_end().is_empty() {
            return None;
        }
        if let Some(disc) = marker(tail, true) {
            return Some((with(&t[..at], &after), disc, after_marker(tail)));
        }
        // Only an edition's words may stand after the disc
        if album_plain(t) == t {
            return None;
        }
        after.push(t[at..].trim_start());
        t = t[..at].trim_end();
    }
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

/// What a song's folder says: the disc it is ("CD1", "Blue (Disc 2)") with its own name, and the folder the whole set is in.
fn folder_of(path: &str) -> (Option<u32>, Option<String>, String) {
    let Some(dir) = Path::new(path).parent() else { return (None, None, String::new()) };
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let above = || dir.parent().map(lower).unwrap_or_default();
    if let Some(disc) = marker(&name, true) {
        return (Some(disc), after_marker(&name), above());
    }
    match split_disc(&name) {
        Some((base, disc, called)) => (Some(disc), called, format!("{}\\{}", above(), base.to_lowercase())),
        None => (None, None, lower(dir)),
    }
}

/// A song whose album is called nothing but "CD1": the name of the folder that holds the discs, unless that is one
/// of the library's own folders.
fn set_name(path: &str, roots: &HashSet<String>) -> Option<String> {
    let dir = Path::new(path).parent()?;
    let own = dir.file_name().is_some_and(|n| marker(&n.to_string_lossy(), true).is_some());
    let set = if own { dir.parent()? } else { dir };
    if roots.contains(&lower(set)) {
        return None;
    }
    set.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// A folder that is one disc of a set: "CD1", "CD3 - Paris 1937".
pub fn is_disc_folder(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| marker(&n.to_string_lossy(), true).is_some())
}

/// A folder as it is compared with others, whichever way Windows writes its path.
pub fn folder_key(path: &str) -> String {
    lower(Path::new(path.trim_start_matches(r"\\?\")))
}

/// The folder an album's songs are all in, by its name, and the name of the one above it; a disc's own folder ("CD1")
/// is looked through. Nothing when they are in several, or in one of the library's own folders (`roots`), whose name
/// says nothing of an album; nor is such a folder ever the one above.
pub fn album_folder<'a>(paths: impl Iterator<Item = &'a str>, roots: &HashSet<String>) -> Option<(String, Option<String>)> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let mut set: Option<&Path> = None;
    for path in paths {
        let dir = Path::new(path).parent()?;
        let own = name(dir).is_some_and(|n| marker(&n, true).is_some());
        let dir = if own { dir.parent()? } else { dir };
        if set.is_some_and(|s| lower(s) != lower(dir)) {
            return None;
        }
        set = set.or(Some(dir));
    }
    let root = |p: &Path| roots.contains(&folder_key(&p.to_string_lossy()));
    let set = set.filter(|s| !root(s))?;
    Some((name(set)?, set.parent().filter(|p| !root(p)).and_then(name)))
}

struct Song<'a> {
    t: LibTrack,
    /// The album's artist and title as its files give them, or as the person gave them for this very song.
    by: String,
    name: String,
    /// The same, with what the person wrote for the album and for the artist over them.
    shown_by: String,
    /// What the album's own edits are kept under.
    raw: String,
    /// The album's title as the file's tag has it, and the song's artist: what an album was kept under before.
    tag_album: String,
    tag_artist: String,
    year: Option<u32>,
    marked: Option<u32>,
    folder: Option<u32>,
    /// What its album's title and its folder call the disc: "Paris 1937".
    marked_name: Option<String>,
    folder_name: Option<String>,
    /// The disc the person said this whole album is, and the one its songs had before that.
    given: Option<u32>,
    auto_disc: Option<u32>,
    home: String,
    own: Option<&'a Words>,
    was: Was,
}

/// What the album's own edits are kept under: its artist and title as its files give them, a set's disc aside.
fn raw_key(by: &str, title: &str) -> String {
    format!("{}\n{}", name_key(by), album_key(title))
}

fn various(name: &str) -> bool {
    matches!(folded(name).as_str(), "various artists" | "various" | "va" | "varios artistas" | "varios")
}

fn text(n: Option<u32>) -> Option<String> {
    n.map(|n| n.to_string())
}

fn read<'a>(mut t: LibTrack, album_artist: String, edits: &'a MusicEdits, roots: &HashSet<String>) -> Song<'a> {
    // A song whose tags give no number takes the one its file name starts with.
    if t.number.is_none() {
        if let Some((disc, number, _)) = Path::new(&t.path).file_stem().and_then(|s| s.to_str()).and_then(number_in_name) {
            (t.number, t.disc) = (Some(number), t.disc.or(disc));
        }
    }
    let (tag_album, tag_artist, tag_year) = (t.album.clone(), t.artist.clone(), t.year);
    let (folder, folder_name, home) = folder_of(&t.path);
    let (mut name, mut marked, marked_name) = match split_disc(&t.album) {
        Some((base, disc, called)) => (base, Some(disc), called),
        None => match marker(&t.album, false).and_then(|disc| Some((set_name(&t.path, roots)?, disc))) {
            Some((set, disc)) => (set, Some(disc), after_marker(&t.album)),
            None => (t.album.clone(), None, None),
        },
    };
    let own = t.id.strip_prefix('t').and_then(|id| id.parse().ok()).and_then(|id: i64| edits.songs.get(&id));
    let mine = |field: &str| own.and_then(|o| o.get(field)).cloned();
    let mut by = album_artist;
    let mut was = Was::new();
    let album_edits = |by: &str, name: &str| if name.trim().is_empty() { None } else { edits.albums.get(&raw_key(by, name)) };
    // What the song would show by itself, before its own album is laid over
    let before = album_edits(&by, &name);
    let shown_name = |of: Option<&Words>, name: &str| of.and_then(|o| o.get("title")).cloned().unwrap_or_else(|| name.to_string());
    let shown_by = |of: Option<&Words>, by: &str| edits.artist(of.and_then(|o| o.get("artist")).map(String::as_str).unwrap_or(by));
    if let Some(album) = mine("album") {
        was.insert("album".into(), Some(shown_name(before, &name)));
        name = album;
        // The disc its old album named says nothing in the new one
        marked = None;
    }
    if let Some(artist) = mine("album_artist") {
        was.insert("album_artist".into(), Some(shown_by(before, &by)));
        by = artist;
    }
    let raw = raw_key(&by, &name);
    let of = album_edits(&by, &name);
    // A song by the album's own artist goes by the name the person gave that artist.
    let follows = t.artist.trim().is_empty() || name_key(&t.artist) == name_key(&by);
    let artist = edits.artist(of.and_then(|o| o.get("artist")).filter(|_| follows).map(String::as_str).unwrap_or(&t.artist));
    t.artist = match mine("artist") {
        Some(own) => {
            was.insert("artist".into(), Some(artist));
            edits.artist(&own)
        }
        None => artist,
    };
    if let Some(title) = mine("title") {
        was.insert("title".into(), Some(std::mem::replace(&mut t.title, title)));
    }
    let year = of.and_then(|o| o.get("year")).and_then(|y| y.parse().ok()).or(t.year);
    t.year = match mine("year").and_then(|y| y.parse().ok()) {
        Some(own) => {
            was.insert("year".into(), text(year));
            Some(own)
        }
        None => year,
    };
    t.album = shown_name(of, &name);
    let shown_by = shown_by(of, &by);
    let given = of.and_then(|o| o.get("disc")).and_then(|d| d.parse().ok());
    Song { given, auto_disc: None, t, by, name, shown_by, raw, tag_album, tag_artist, year: tag_year, marked, folder, marked_name, folder_name, home, own, was }
}

/// The discs of an album's songs. A disc in the album's title is always the song's ("Blue (Disc 2)", whatever the
/// tag beside it says: ripped one by one, every disc is often tagged "1"). The folders say it when they name several
/// and the tags don't, and so do numbers like 101 and 201. What the person gave a song themselves is over all of it.
fn discs(songs: &mut [Song]) {
    let several = |of: &dyn Fn(&Song) -> Option<u32>, songs: &[Song]| songs.iter().filter_map(of).collect::<HashSet<_>>().len() > 1;
    let tagged = several(&|s| s.t.disc, songs);
    let by_folder = !tagged && several(&|s| s.folder, songs);
    let marked = songs.iter().any(|s| s.marked.is_some());
    for s in songs.iter_mut() {
        s.t.disc = s.marked.or(if by_folder { s.folder.or(s.t.disc) } else { s.t.disc });
    }
    let hundreds: HashSet<u32> = songs.iter().map(|s| s.t.number.filter(|n| n % 100 > 0).map_or(0, |n| n / 100)).collect();
    if !tagged && !by_folder && !marked && hundreds.len() > 1 && hundreds.contains(&1) && !hundreds.contains(&0) && hundreds.iter().all(|h| *h < 100) {
        for s in songs.iter_mut() {
            (s.t.disc, s.t.number) = (s.t.number.map(|n| n / 100), s.t.number.map(|n| n % 100));
        }
    }
    for s in songs.iter_mut() {
        let number = |field: &str| s.own.and_then(|o| o.get(field)).and_then(|n| n.parse::<u32>().ok());
        let (own_number, own_disc) = (number("number"), number("disc"));
        s.auto_disc = s.t.disc;
        s.t.disc = s.given.or(s.t.disc);
        if own_number.is_some() {
            s.was.insert("number".into(), text(std::mem::replace(&mut s.t.number, own_number)));
        }
        if own_disc.is_some() {
            s.was.insert("disc".into(), text(std::mem::replace(&mut s.t.disc, own_disc)));
        }
    }
}

/// The discs' own names, by number: what the album's title calls a disc, else what its folder does. A folder's name
/// counts only for the disc its songs are; a name the discs share, or the album's own, says nothing.
fn disc_names(songs: &[Song], title: &str) -> BTreeMap<u32, String> {
    let discs: std::collections::BTreeSet<u32> = songs.iter().filter_map(|s| s.t.disc).collect();
    let mut out = BTreeMap::new();
    for disc in &discs {
        let of = || songs.iter().filter(|s| s.t.disc == Some(*disc));
        let tags = most(of().filter(|s| s.marked.is_some() && s.marked == s.auto_disc).filter_map(|s| s.marked_name.as_deref()));
        let name = tags.or_else(|| most(of().filter(|s| s.folder.is_some() && s.folder == s.auto_disc).filter_map(|s| s.folder_name.as_deref())));
        if let Some(name) = name.filter(|n| name_key(n) != name_key(title)) {
            out.insert(*disc, name.to_string());
        }
    }
    let one = out.values().map(|n| name_key(n)).collect::<HashSet<_>>().len() == 1;
    if one && out.len() > 1 { BTreeMap::new() } else { out }
}

/// The name most of them say, by its words; the first way it is written.
fn most<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut counts: Vec<(String, &str, usize)> = vec![];
    for n in names.map(str::trim).filter(|n| !n.is_empty()) {
        let key = name_key(n);
        match counts.iter_mut().find(|c| c.0 == key) {
            Some(c) => c.2 += 1,
            None => counts.push((key, n, 1)),
        }
    }
    let top = counts.iter().map(|c| c.2).max()?;
    counts.into_iter().find(|c| c.2 == top).map(|c| c.1)
}

/// The title the songs agree on, else the one without an edition's words ("Blue", not "Blue (Deluxe Edition)").
fn title_of<'a>(mut titles: impl Iterator<Item = &'a str> + Clone) -> String {
    let first = titles.clone().next().unwrap_or_default();
    if titles.all(|t| t.eq_ignore_ascii_case(first)) { first.to_string() } else { album_plain(first) }
}

/// Who an album is by: nobody ("") when it is a compilation, or says it is by many and is.
fn artist_of<'a>(by: impl Iterator<Item = &'a str>, artists: Vec<&'a str>, compilation: bool) -> String {
    let first = artists.iter().find(|a| !a.trim().is_empty()).copied().unwrap_or_default();
    let several = artists.iter().any(|a| !a.eq_ignore_ascii_case(artists[0]));
    match most(by) {
        _ if compilation && several => String::new(),
        Some(by) if various(by) => if several { String::new() } else { first.to_string() },
        Some(by) => by.to_string(),
        None => first.to_string(),
    }
}

/// The names an album could be kept under before a set was one album and an album went by its album artist.
fn former(songs: &[Song], compilation: bool, now: (&str, &str)) -> Vec<(String, String)> {
    let mut tags: Vec<&str> = vec![];
    for s in songs {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(&s.tag_album)) {
            tags.push(&s.tag_album);
        }
    }
    let mut out: Vec<(String, String)> = vec![];
    let whole = [None].into_iter().chain(tags.into_iter().map(Some));
    for tag in whole {
        let of: Vec<&str> = songs.iter().filter(|s| tag.is_none_or(|t| t.eq_ignore_ascii_case(&s.tag_album))).map(|s| s.tag_artist.as_str()).collect();
        let several = of.iter().any(|a| !a.eq_ignore_ascii_case(of[0]));
        let artist = if compilation && several { "" } else { of.iter().find(|a| !a.is_empty()).copied().unwrap_or_default() };
        let names = (artist.to_string(), tag.unwrap_or(now.1).to_string());
        if (names.0.as_str(), names.1.as_str()) != now && !out.contains(&names) {
            out.push(names);
        }
    }
    out
}

/// An album's title as two ways of writing it are held against each other: "Witch-Hunt & The Rites" is "WitchHunt &
/// Rites". No spaces, no articles, no "and".
fn run_together(title: &str) -> String {
    const SMALL: [&str; 14] = ["the", "a", "an", "and", "le", "la", "les", "el", "los", "las", "der", "die", "das", "y"];
    folded(&album_plain(title)).split_whitespace().filter(|w| !SMALL.contains(w)).collect()
}

/// One album whose songs write its title in two ways: the same artist, the same folder, titles that differ only in
/// spaces and small words, and song numbers that go on from each other. Two albums the person named themselves stay
/// two, and so does any song without a number or with one that is taken.
fn two_spellings(groups: &mut BTreeMap<(String, String), Vec<Song>>, edits: &MusicEdits) {
    let mut by: HashMap<(String, String, String), Vec<(String, String)>> = HashMap::new();
    for (key, songs) in groups.iter() {
        let title = run_together(&songs[0].t.album);
        let theirs = songs.iter().any(|s| s.was.contains_key("album") || edits.albums.get(&s.raw).is_some_and(|o| o.contains_key("title")));
        if !title.is_empty() && !theirs && songs.iter().all(|s| s.home == songs[0].home) {
            by.entry((key.0.clone(), title, songs[0].home.clone())).or_default().push(key.clone());
        }
    }
    let place = |s: &Song| s.t.number.map(|n| (s.marked.or(s.t.disc).unwrap_or(1), n));
    for keys in by.into_values().filter(|k| k.len() > 1) {
        let (first, rest) = keys.split_first().unwrap();
        for other in rest {
            let taken: HashSet<_> = groups[first].iter().map(place).collect();
            if !taken.contains(&None) && groups[other].iter().map(place).all(|p| p.is_some() && !taken.contains(&p)) {
                let songs = groups.remove(other).unwrap();
                groups.get_mut(first).unwrap().extend(songs);
            }
        }
    }
}

pub struct Grouped {
    pub albums: Vec<LibAlbum>,
    pub tracks: Vec<LibTrack>,
    /// What the songs a person edited were before, by the song's id and field.
    pub was: HashMap<String, Was>,
    /// Album id → the files its cover may come from.
    pub sources: HashMap<String, Vec<PathBuf>>,
}

pub fn group(roots: &[String], audio: Vec<(LibTrack, String)>, edits: &MusicEdits) -> Grouped {
    let roots: HashSet<String> = roots.iter().map(|r| lower(Path::new(r))).collect();
    let mut groups: BTreeMap<(String, String), Vec<Song>> = BTreeMap::new();
    for (t, album_artist) in audio {
        let s = read(t, album_artist, edits, &roots);
        groups.entry((name_key(&s.shown_by), album_key(&s.t.album))).or_default().push(s);
    }
    two_spellings(&mut groups, edits);
    // A compilation's songs carry their own artists and often no album artist, which made one album per artist.
    // Groups that share a title and a folder are one album (a set's folder is the one its discs are in); it has no
    // artist of its own (the page says "Various artists").
    let mut merged: Vec<(Vec<Song>, bool)> = vec![];
    let mut home: HashMap<(String, String), usize> = HashMap::new();
    for ((_, title), songs) in groups {
        let dirs: HashSet<String> = songs.iter().map(|s| s.home.clone()).collect();
        let found = if title.is_empty() { None } else { dirs.iter().filter_map(|d| home.get(&(title.clone(), d.clone())).copied()).min() };
        let at = match found {
            Some(at) => {
                merged[at].0.extend(songs);
                merged[at].1 = true;
                at
            }
            None => {
                merged.push((songs, false));
                merged.len() - 1
            }
        };
        for d in dirs {
            home.entry((title.clone(), d)).or_insert(at);
        }
    }
    let mut out = Grouped { albums: vec![], tracks: vec![], was: HashMap::new(), sources: HashMap::new() };
    let mut ids: HashMap<u64, u32> = HashMap::new();
    for (mut songs, compilation) in merged {
        let untitled = songs[0].t.album.trim().is_empty();
        if !untitled {
            discs(&mut songs);
        } else {
            songs.iter_mut().for_each(|s| discs(std::slice::from_mut(s)));
        }
        songs.sort_by_cached_key(|s| place(&s.t));
        let title = title_of(songs.iter().map(|s| s.t.album.as_str()));
        let artist = artist_of(songs.iter().map(|s| s.shown_by.as_str()), songs.iter().map(|s| s.t.artist.as_str()).collect(), compilation);
        // By itself: the names of its files. Of two albums the person made one, those of the one with more songs.
        let mut titles: Vec<(String, usize)> = vec![];
        for s in &songs {
            let key = album_key(&s.name);
            match titles.iter_mut().find(|t| t.0 == key) {
                Some(t) => t.1 += 1,
                None => titles.push((key, 1)),
            }
        }
        let largest = titles.iter().map(|t| t.1).max().and_then(|top| titles.iter().find(|t| t.1 == top)).map(|t| t.0.clone()).unwrap_or_default();
        let theirs: Vec<&Song> = songs.iter().filter(|s| titles.len() == 1 || album_key(&s.name) == largest).collect();
        let auto_title = title_of(theirs.iter().map(|s| s.name.as_str()));
        let auto_artist = artist_of(theirs.iter().map(|s| s.by.as_str()), theirs.iter().map(|s| s.tag_artist.as_str()).collect(), compilation);
        let auto_year = theirs.iter().find_map(|s| s.year);
        let former = if untitled { vec![] } else { former(&songs, compilation, (&auto_artist, &auto_title)) };

        let mut raw: Vec<String> = vec![];
        let mut own = Words::new();
        for s in songs.iter().filter(|_| !untitled) {
            if !raw.contains(&s.raw) {
                raw.push(s.raw.clone());
                for (field, value) in edits.albums.get(&s.raw).into_iter().flatten() {
                    own.entry(field.clone()).or_insert_with(|| value.clone());
                }
            }
        }
        let mut was = Was::new();
        for (field, before) in [("title", Some(auto_title.clone())), ("artist", Some(auto_artist.clone())), ("year", text(auto_year)), ("disc", text(songs[0].auto_disc))] {
            if own.contains_key(field) {
                was.insert(field.into(), before);
            }
        }
        let key = crate::music_lookup::key(&auto_artist, &auto_title);
        let mut h = std::hash::DefaultHasher::new();
        key.hash(&mut h);
        let seen = ids.entry(h.finish()).or_insert(0);
        *seen += 1;
        let id = if *seen == 1 { format!("a{:016x}", h.finish()) } else { format!("a{:016x}-{seen}", h.finish()) };
        for (j, s) in songs.iter_mut().enumerate().filter(|(_, s)| s.t.id.is_empty()) {
            s.t.id = format!("{id}t{j}");
        }
        let track_ids = one_of_each(&mut songs.iter_mut().map(|s| &mut s.t).collect::<Vec<_>>(), untitled);
        let year = own.get("year").and_then(|y| y.parse().ok()).or_else(|| songs.iter().filter(|s| s.t.copy_of.is_none()).find_map(|s| s.t.year));
        let disc_names = if untitled { BTreeMap::new() } else { disc_names(&songs, &title) };
        out.sources.insert(id.clone(), songs.iter().map(|s| PathBuf::from(&s.t.path)).collect());
        let said = (title != auto_title || artist != auto_artist).then_some(AlbumSaid { title: auto_title, artist: auto_artist });
        out.albums.push(LibAlbum { id, key, title, artist, year, track_ids, said, raw, was, own, former, disc_names, ..Default::default() });
        for s in songs {
            if !s.was.is_empty() {
                out.was.insert(s.t.id.clone(), s.was);
            }
            out.tracks.push(s.t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, album: &str, number: u32, disc: Option<u32>, path: &str) -> (LibTrack, String) {
        (LibTrack { title: title.into(), artist: artist.into(), album: album.into(), number: Some(number), disc, duration: 200.0, path: path.into(), ..Default::default() }, artist.into())
    }
    fn grouped(audio: Vec<(LibTrack, String)>) -> Grouped {
        group(&[r"D:\Music".to_string()], audio, &MusicEdits::default())
    }
    /// Each album: its title, its artist, and its songs as "disc-number title".
    fn shown(g: &Grouped) -> Vec<(String, String, Vec<String>)> {
        let of = |id: &String| g.tracks.iter().find(|t| &t.id == id).unwrap();
        g.albums.iter().map(|a| (a.title.clone(), a.artist.clone(), a.track_ids.iter().map(of).map(|t| format!("{}-{} {}", t.disc.unwrap_or(0), t.number.unwrap_or(0), t.title)).collect())).collect()
    }
    fn set(title: &str, artist: &str, songs: &[&str]) -> Vec<(String, String, Vec<String>)> {
        vec![(title.into(), artist.into(), songs.iter().map(|s| s.to_string()).collect())]
    }

    #[test]
    fn a_disc_is_read_from_the_end_of_an_albums_title() {
        for (title, base, disc) in [
            ("Blue (Disc 2)", "Blue", 2), ("Blue [CD2]", "Blue", 2), ("Blue (CD 3 of 3)", "Blue", 3), ("Blue - Disc Two", "Blue", 2), ("Blue (Disc 1: The Hits)", "Blue", 1),
            ("Blue CD1", "Blue", 1), ("Blue, Disc 2", "Blue", 2), ("Blue Disc Three", "Blue", 3), ("Blue (Disco 2)", "Blue", 2), ("Blue (Disc 2) [Remastered]", "Blue [Remastered]", 2),
            ("Blue: CD 3 Paris 1937", "Blue", 3), ("Blue, Disc Two - Live", "Blue", 2),
        ] {
            assert_eq!(without_disc(title), Some((base.to_string(), disc)), "{title}");
        }
        for whole in ["Blue", "Blue (Live)", "Disc 1", "Blue (Vol. 2)", "Italo Disco 2", "Disco 3", "Blue (Deluxe Edition)", "ABCD 2", "Blue (Discography)", "Best of CD 100", "Blue: CD 1999 Sessions", "Blue: Discs of Gold"] {
            assert_eq!(without_disc(whole), None, "{whole}");
        }
    }

    #[test]
    fn a_disc_keeps_its_own_name_from_the_tag_or_the_folder() {
        for (title, name) in [
            ("Blue: CD 3 Paris 1937", Some("Paris 1937")), ("Blue (Disc 1: The Hits)", Some("The Hits")), ("Blue, Disc Two - Live", Some("Live")), ("Blue (Disc 2) [Remastered]", None),
            ("Blue (CD 3 of 3)", None), ("Blue (CD 3 of 3: Live)", Some("Live")), ("Blue CD1", None), ("Blue (Disc 2 FLAC)", None), ("Blue (Disc 2 - 1998)", None),
        ] {
            assert_eq!(split_disc(title).unwrap().2.as_deref(), name, "{title}");
        }
        assert_eq!((after_marker("CD3 - Paris1937").as_deref(), after_marker("CD2_Live_in_Rome").as_deref(), after_marker("CD1")), (Some("Paris1937"), Some("Live in Rome"), None));
        let names = |g: &Grouped| g.albums.iter().map(|a| a.disc_names.iter().map(|(d, n)| format!("{d} {n}")).collect::<Vec<_>>()).collect::<Vec<_>>();
        let at = |folder: &str| format!(r"D:\Music\Expo\{folder}\01.mp3");
        // The tag's name is over the folder's; a disc without one has none
        let expo = grouped(vec![song("A", "Ella", "Expo CD1", 1, None, &at("CD1")), song("B", "Ella", "Expo CD2", 1, None, &at("CD2 - Live")), song("C", "Ella", "Expo: CD 3 Paris 1937", 1, None, &at("CD3 - Paris1937"))]);
        assert_eq!(names(&expo), [["2 Live", "3 Paris 1937"]]);
        // The folder of a disc the songs are not says nothing, nor does the album's own name or one all discs share
        assert_eq!(names(&grouped(vec![song("A", "Ella", "Expo", 1, Some(1), &at("CD2 - Live")), song("B", "Ella", "Expo", 1, Some(2), &at("CD1 - Studio"))])), [Vec::<String>::new()]);
        assert_eq!(names(&grouped(vec![song("A", "Ella", "Expo", 1, None, &at("CD1 - Expo")), song("B", "Ella", "Expo", 1, None, &at("CD2 - Rome"))])), [["2 Rome"]]);
        assert_eq!(names(&grouped(vec![song("A", "Ella", "Expo", 1, None, &at("CD1 - Ella Box")), song("B", "Ella", "Expo", 1, None, &at("CD2 - Ella Box"))])), [Vec::<String>::new()]);
    }

    #[test]
    fn an_albums_folder_is_the_one_all_its_songs_are_in_and_never_the_librarys_own() {
        let roots = HashSet::from([folder_key(r"\\?\D:\Music")]);
        let of = |paths: &[&str]| album_folder(paths.iter().copied(), &roots);
        let is = |name: &str, above: Option<&str>| Some((name.to_string(), above.map(String::from)));
        assert_eq!(of(&[r"D:\Music\Joni Mitchell\1971 - Blue\01.mp3", r"D:\Music\Joni Mitchell\1971 - blue\02.mp3"]), is("1971 - Blue", Some("Joni Mitchell")));
        assert_eq!(of(&[r"D:\Music\The Box\CD1\01.mp3", r"D:\Music\The Box\CD2 - Live\01.mp3"]), is("The Box", None), "the library's own folder is no artist");
        assert_eq!(of(&[r"D:\Music\A\01.mp3", r"D:\Music\B\01.mp3"]), None);
        assert_eq!(of(&[r"\\?\D:\Music\01.mp3"]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn a_set_of_discs_is_one_album_however_it_is_tagged() {
        let whole = set("The Box", "Ella", &["1-1 A", "1-2 B", "2-1 C", "3-1 D"]);
        // The disc in the album's title, every disc tagged as the first
        let by_title = grouped(vec![
            song("A", "Ella", "The Box (Disc 1)", 1, Some(1), r"D:\Music\Box 1\01.mp3"), song("B", "Ella", "The Box (Disc 1)", 2, Some(1), r"D:\Music\Box 1\02.mp3"),
            song("C", "Ella", "The Box (Disc 2)", 1, Some(1), r"D:\Music\Box 2\01.mp3"), song("D", "Ella", "The Box [CD3]", 1, None, r"D:\Music\Box 3\01.mp3"),
        ]);
        assert_eq!(shown(&by_title), whole);
        assert_eq!(by_title.albums[0].key, "ella|the box");
        assert!(by_title.tracks.iter().all(|t| t.album == "The Box"));
        // One title, and the discs in the folders' names
        let by_folder = |disc| grouped(vec![
            song("A", "Ella", "The Box", 1, disc, r"D:\Music\The Box\CD1\01.mp3"), song("B", "Ella", "The Box", 2, disc, r"D:\Music\The Box\CD1\02.mp3"),
            song("C", "Ella", "The Box", 1, disc, r"D:\Music\The Box\CD2\01.mp3"), song("D", "Ella", "The Box", 1, disc, r"D:\Music\The Box\CD3\01.mp3"),
        ]);
        assert_eq!((shown(&by_folder(None)), shown(&by_folder(Some(1)))), (whole.clone(), whole.clone()));
        // The discs in the tags stay as they are, whatever the folders are called
        let by_tag = grouped(vec![
            song("A", "Ella", "The Box", 1, Some(1), r"D:\Music\Box\1.mp3"), song("B", "Ella", "The Box", 2, Some(1), r"D:\Music\Box\2.mp3"),
            song("C", "Ella", "The Box", 1, Some(2), r"D:\Music\Box\3.mp3"), song("D", "Ella", "The Box", 1, Some(3), r"D:\Music\Box\4.mp3"),
        ]);
        assert_eq!(shown(&by_tag), whole);
        // And in the numbers
        let by_number = grouped(vec![
            song("A", "Ella", "The Box", 101, None, r"D:\Music\Box\1.mp3"), song("B", "Ella", "The Box", 102, None, r"D:\Music\Box\2.mp3"),
            song("C", "Ella", "The Box", 201, None, r"D:\Music\Box\3.mp3"), song("D", "Ella", "The Box", 301, None, r"D:\Music\Box\4.mp3"),
        ]);
        assert_eq!(shown(&by_number), whole);
        // Files with no tags are named after their folder: the set after the folder over it
        let by_name = grouped(vec![song("A", "", "CD1", 1, None, r"D:\Music\The Box\CD1\01 - A.mp3"), song("C", "", "CD2", 1, None, r"D:\Music\The Box\CD2\01 - C.mp3")]);
        assert_eq!(shown(&by_name), set("The Box", "", &["1-1 A", "2-1 C"]));
        // Not after the library's own folder
        assert_eq!(grouped(vec![song("A", "", "CD1", 1, None, r"D:\Music\CD1\01 - A.mp3")]).albums[0].title, "CD1");
    }

    #[test]
    fn a_set_whose_last_disc_has_a_name_is_one_album_and_other_pressings_stay_apart() {
        // As a set was found tagged: no disc numbers, and the third disc called after itself too
        let at = |disc: &str| format!(r"D:\Music\(1998) Exposition\{disc}\01.mp3");
        let whole = grouped(vec![
            song("A", "Les Joyaux", "Exposition Internationale CD1", 1, None, &at("CD1")), song("B", "Les Joyaux", "Exposition Internationale CD2", 1, None, &at("CD2")),
            song("C", "Les Joyaux", "Exposition Internationale: CD 3 Paris 1937", 1, None, &at("CD3 - Paris1937")),
        ]);
        assert_eq!(shown(&whole), set("Exposition Internationale", "Les Joyaux", &["1-1 A", "2-1 B", "3-1 C"]));
        let pressings = grouped(["Croix De Bois - Croix De Feu (10 '') + Flexi", "Croix De Bois, Croix De Feu 10'' LP", "Croix De Bois - Croix De Feu (10'')"].iter().enumerate()
            .map(|(i, album)| song("A", "Les Joyaux", album, 1, None, &format!(r"D:\Music\{i}\01.mp3"))).collect());
        assert_eq!(pressings.albums.len(), 3);
    }

    #[test]
    fn one_folders_album_written_in_two_ways_is_one() {
        let at = |n: u32| format!(r"D:\Music\Witchhunt\{n:02}.mp3");
        let (one, two) = ("WitchHunt & Rites Of Samhain", "Witch-Hunt & The Rites Of Samhain");
        let by = "Blood Axis & In Gowan Ring";
        let g = grouped(vec![song("H", by, two, 8, None, &at(8)), song("A", by, one, 1, None, &at(1)), song("B", by, one, 2, None, &at(2))]);
        assert_eq!(shown(&g), set(one, by, &["0-1 A", "0-2 B", "0-8 H"]));
        // In two folders, or with a number twice, they may be two pressings
        let apart = grouped(vec![song("A", by, one, 1, None, &at(1)), song("H", by, two, 8, None, r"D:\Music\Other\08.mp3")]);
        let twice = grouped(vec![song("A", by, one, 1, None, &at(1)), song("A (Live)", by, two, 1, None, &at(8))]);
        assert_eq!((apart.albums.len(), twice.albums.len()), (2, 2));
    }

    #[test]
    fn a_set_by_many_is_one_album_and_two_discs_may_hold_the_same_song() {
        // No album artist: each song's own stands for it, and each disc has a folder
        let many = grouped(vec![
            song("A", "Ella", "Jazz (CD1)", 1, None, r"D:\Music\Jazz\CD1\01.mp3"), song("B", "Louis", "Jazz (CD1)", 2, None, r"D:\Music\Jazz\CD1\02.mp3"),
            song("C", "Nina", "Jazz (CD2)", 1, None, r"D:\Music\Jazz\CD2\01.mp3"), song("D", "Louis", "Jazz (CD3)", 1, None, r"D:\Music\Jazz\CD3\01.mp3"),
        ]);
        assert_eq!(shown(&many), set("Jazz", "", &["1-1 A", "1-2 B", "2-1 C", "3-1 D"]));
        // "Various Artists" as the album's artist, in folders side by side
        let named = |title: &str, artist: &str, album: &str, path: &str| (song(title, artist, album, 1, None, path).0, "Various Artists".to_string());
        let tagged = grouped(vec![named("A", "Ella", "Jazz (Disc 1)", r"D:\Music\Jazz 1\01.mp3"), named("B", "Louis", "Jazz (Disc 2)", r"D:\Music\Jazz 2\01.mp3")]);
        assert_eq!(shown(&tagged), set("Jazz", "", &["1-1 A", "2-1 B"]));
        // The stereo disc and the mono one: the same songs, as long, on two discs
        let twice = grouped(vec![song("A", "Ella", "Box (Disc 1)", 1, None, r"D:\Music\a\01.mp3"), song("A", "Ella", "Box (Disc 2)", 1, None, r"D:\Music\b\01.mp3")]);
        assert_eq!(shown(&twice), set("Box", "Ella", &["1-1 A", "2-1 A"]));
        // An album goes by its album artist, not by its first song's guest
        let guest = grouped(vec![(song("A", "Ella feat. Louis", "Box", 1, None, r"D:\Music\Box\01.mp3").0, "Ella".into()), (song("B", "Ella", "Box", 2, None, r"D:\Music\Box\02.mp3").0, "Ella".into())]);
        assert_eq!(guest.albums[0].artist, "Ella");
        assert_eq!(guest.albums[0].former, [("Ella feat. Louis".to_string(), "Box".to_string())]);
    }
}
