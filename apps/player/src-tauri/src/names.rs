//! How alike two names are, for a search that takes the best answer instead of only the exact one (Plan 13): a name
//! without what was added to it (years, formats, rips), what a folder's name says, and how many of two names' words
//! are the same. The window's search has the same rule for a word with a typo (`near` in `listing.ts`): both are
//! tested against `near-words.json`.

use crate::parse;
use regex::Regex;
use std::sync::LazyLock;

/// Words that say little, in the languages music is named in: they are never asked for alone, and weigh little.
const SMALL: &[&str] = &[
    "the", "a", "an", "of", "and", "in", "on", "at", "to", "for", "by", "with", "or", "de", "la", "le", "les", "l", "d", "el", "los", "las", "du", "des", "et", "en", "un", "une", "y", "o", "e", "il",
    "lo", "gli", "di", "da", "do", "dos", "das", "del", "della", "der", "die", "den", "dem", "und", "von", "zu", "im", "am", "s", "t",
];

/// What stands in brackets without being the name: an edition, a format, a rip. A number or a year is one too.
const ADDED: &[&str] = &[
    "lp", "ep", "cd", "cds", "cdr", "cdm", "mcd", "dvd", "sacd", "vinyl", "flexi", "inch", "tape", "cassette", "digital", "web", "rip", "flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "ape", "wma", "alac",
    "lossless", "v0", "v2", "vbr", "cbr", "kbps", "kbit", "k", "khz", "hz", "bit", "remaster", "remastered", "reissue", "reissued", "repress", "edition", "ed", "deluxe", "limited", "ltd", "expanded", "special",
    "anniversary", "collector", "collectors", "s", "bonus", "track", "tracks", "digipak", "promo", "advance", "disc", "disk", "mono", "stereo", "official", "release", "original", "st", "nd", "rd", "th", "full", "album",
];

/// A format at a name's end, with no brackets around it: "Croix De Feu LP", "Blue + Flexi". "EP" is not one: it is
/// part of many a name.
const TAIL: &[&str] = &["lp", "flexi", "flac", "mp3", "m4a", "ape", "web", "cdr", "kbps", "vbr", "cbr", "v0"];

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()\[\]]*)\)|\[([^()\[\]]*)\]").unwrap());
/// "10''", "7\"", "12 inch".
static INCHES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\b(?:7|10|12)\s*(?:''|’’|"|”|″|-?\s?inch(?:es)?\b)"#).unwrap());
/// "@ 192", "320kbps", "24-bit", "44.1 kHz", "vinyl rip".
static RATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)@\s*\d{2,3}\s*k?(?:bps)?\b|\b\d{3}\s?kb(?:ps|it/?s?)\b|\b(?:16|24|32)[\s-]?bits?\b|\b\d{2,3}(?:\.\d)?\s?khz\b|\b(?:vinyl|cd|web)[\s-]rip\b").unwrap());
static YEAR_FIRST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^((?:19|20)\d\d)\s*[-–—._]\s*(\S.*)$").unwrap());
static YEAR_LAST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*\S)\s+[-–—]\s*((?:19|20)\d\d)$").unwrap());
static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—]\s+").unwrap());

fn year(word: &str) -> Option<u32> {
    word.parse().ok().filter(|y| word.len() == 4 && (1900..2100).contains(y))
}

fn number(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

/// Whether a text says nothing but what is added to a name: "FLAC", "Remastered 2009".
pub fn only_added(text: &str) -> bool {
    parse::folded(text).split_whitespace().all(|w| ADDED.contains(&w) || w.chars().all(|c| c.is_ascii_digit()))
}

fn says_something(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

/// A name without what was added to it, and the year that stood beside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cleaned {
    pub name: String,
    pub year: Option<u32>,
}

/// "(2006) Les Joyaux" is "Les Joyaux", "Croix De Feu 10'' LP" is "Croix De Feu", "Blue [@ 192]" is "Blue". A name that
/// is nothing else stays as it is ("1989", "( )").
pub fn clean(name: &str) -> Cleaned {
    let mut found = None;
    // "Les_Joyaux_-_Absinthe"
    let mut t = if name.contains('_') && !name.trim().contains(' ') { name.replace('_', " ") } else { name.to_string() };
    // Each change is kept only while something is left of the name.
    let keep = |t: &mut String, shorter: String| {
        if says_something(&shorter) {
            *t = shorter;
        }
    };
    let bracketed = BRACKETS.replace_all(&t, |c: &regex::Captures| {
        let inside = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
        let words = parse::folded(inside);
        let words: Vec<&str> = words.split_whitespace().collect();
        if words.is_empty() || !words.iter().all(|w| w.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().is_ok() && w.len() <= 5 || ADDED.contains(w)) {
            return c[0].to_string();
        }
        if let [one] = words.as_slice() {
            found = found.or(year(one));
        }
        " ".into()
    });
    let bracketed = bracketed.into_owned();
    keep(&mut t, bracketed);
    let shorter = INCHES.replace_all(&t, " ").into_owned();
    keep(&mut t, shorter);
    let shorter = RATE.replace_all(&t, " ").into_owned();
    keep(&mut t, shorter);
    let t2 = t.trim().to_string();
    if let Some(c) = YEAR_FIRST.captures(&t2) {
        found = found.or(year(&c[1]));
        keep(&mut t, c[2].to_string());
    } else if let Some(c) = YEAR_LAST.captures(&t2) {
        found = found.or(year(&c[2]));
        keep(&mut t, c[1].to_string());
    }
    let edge = |c: char| c.is_whitespace() || "-–—,:;+&_".contains(c);
    loop {
        let trimmed = t.trim_matches(edge);
        let last = trimmed.rsplit(char::is_whitespace).next().unwrap_or_default();
        let rest = &trimmed[..trimmed.len() - last.len()];
        if !TAIL.contains(&parse::folded(last).trim()) || !says_something(rest) {
            break;
        }
        t = rest.to_string();
    }
    if let Some((without, _)) = crate::music_groups::without_disc(&t) {
        keep(&mut t, without);
    }
    let name = t.trim_matches(edge).split_whitespace().collect::<Vec<_>>().join(" ");
    Cleaned { name: if says_something(&name) { name } else { t.trim().to_string() }, year: found }
}

/// What a program writes when it does not know: "Unknown Artist", "Unknown Album (12/3/2004 5:10:11 PM)". No
/// name to ask by. Whole names only: "Unknown Pleasures" is an album.
pub fn is_filler(name: &str) -> bool {
    static FILLER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(?:unknown|untitled|no) (?:artist|album|title|disc|cd)|unknown|untitled cd|unbekannte[rs]? (?:interpret|kunstler|album)|artiste inconnu|album inconnu|(?:artista|album) desconocido|(?:artista|album) sconosciuto|new artist|new title|album title)(?: \d[\d ]*(?:am|pm)?)?$").unwrap()
    });
    FILLER.is_match(parse::folded(name).split_whitespace().collect::<Vec<_>>().join(" ").as_str())
}

/// What a folder's name says of the album in it. `artist` is empty when it names none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folder {
    pub artist: String,
    pub album: String,
    pub year: Option<u32>,
}

/// The parts of a name between its dashes; a dash in brackets is no such dash.
fn parts(name: &str) -> Vec<&str> {
    let (mut out, mut from) = (vec![], 0);
    for m in DASH.find_iter(name) {
        let before = &name[..m.start()];
        if before.matches(['(', '[']).count() > before.matches([')', ']']).count() {
            continue;
        }
        out.push(name[from..m.start()].trim());
        from = m.end();
    }
    out.push(name[from..].trim());
    out.retain(|p| !p.is_empty());
    out
}

/// "(1998) Artist - Album", "Artist - 1998 - Album", "Artist - Album (1998)" name their artist; "1998 - Album" does not,
/// and its artist is the folder above it (`above`). Any other name says nothing.
pub fn from_folder(name: &str, above: Option<&str>) -> Option<Folder> {
    let name = if name.contains('_') && !name.trim().contains(' ') { name.replace('_', " ") } else { name.to_string() };
    let mut parts = parts(&name);
    // Not the whole name's: the album may be called "1989".
    let mut said = parts.iter().find_map(|p| clean(p).year);
    // A part that is a year alone is the year, while an artist and an album are left ("Taylor Swift - 1989").
    let mut i = 0;
    while i < parts.len() && parts.len() > 2 {
        match year(parts[i].trim_matches(['(', ')', '[', ']'])) {
            Some(y) => {
                said = said.or(Some(y));
                parts.remove(i);
            }
            None => i += 1,
        }
    }
    match parts.as_slice() {
        [] => None,
        [one] => {
            // "(1971) Blue"
            let only = clean(one);
            (said.is_some() && only.name != *one).then(|| Folder { artist: above.map(|a| clean(a).name).unwrap_or_default(), album: only.name, year: said })
        }
        [first, second] if year(first).is_some() => Some(Folder { artist: above.map(|a| clean(a).name).unwrap_or_default(), album: second.to_string(), year: said.or(year(first)) }),
        [artist, album @ ..] => {
            let (artist, album) = (clean(artist).name, album.join(" - "));
            (says_something(&artist) && says_something(&album)).then_some(Folder { artist, album, year: said })
        }
    }
}

/// A name's words as they are compared: "Vol. II" is "volume 2".
fn words(name: &str) -> Vec<String> {
    parse::words(name)
        .into_iter()
        .map(|w| match w.as_str() {
            "vol" => "volume".into(),
            "pt" => "part".into(),
            _ => w,
        })
        .collect()
}

/// How much a word says: a long one more than a short one, "de" and "the" nearly nothing.
fn weight(word: &str) -> f64 {
    if SMALL.contains(&word) {
        0.25
    } else {
        0.6 + 0.1 * word.chars().count().min(8) as f64
    }
}

/// How many letters are to be changed, added, left out or swapped with their neighbour to make one word the other.
fn apart(a: &[char], b: &[char]) -> usize {
    let mut rows: [Vec<usize>; 3] = [vec![], (0..=b.len()).collect(), vec![0; b.len() + 1]];
    for i in 1..=a.len() {
        rows[2][0] = i;
        for j in 1..=b.len() {
            let same = (a[i - 1] != b[j - 1]) as usize;
            let mut least = (rows[1][j] + 1).min(rows[2][j - 1] + 1).min(rows[1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[0][j - 2] + 1);
            }
            rows[2][j] = least;
        }
        rows.rotate_left(1);
        rows[2] = vec![0; b.len() + 1];
    }
    rows[1][b.len()]
}

/// One word with a typo in it: a letter off in a word of five or more, two in one of nine or more. Numbers have no
/// typos: "1975" is not "1976".
pub fn near(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if number(a) || number(b) {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let allowed = match a.len().min(b.len()) {
        0..=4 => return false,
        5..=8 => 1,
        _ => 2,
    };
    a.len().abs_diff(b.len()) <= allowed && apart(&a, &b) <= allowed
}

/// A typo's word is nearly the word.
const NEARLY: f64 = 0.85;

/// The weight of the words that are two in `many` and one in `one`: "Witch-Hunt" and "WitchHunt".
fn joined(many: &[String], one: &[String], taken_many: &mut [bool], taken_one: &mut [bool]) -> f64 {
    let mut shared = 0.0;
    for i in 1..many.len() {
        if taken_many[i - 1] || taken_many[i] {
            continue;
        }
        let both = format!("{}{}", many[i - 1], many[i]);
        if let Some(j) = (0..one.len()).find(|j| !taken_one[*j] && one[*j] == both) {
            (taken_many[i - 1], taken_many[i], taken_one[j]) = (true, true, true);
            shared += weight(&many[i - 1]) + weight(&many[i]) + weight(&one[j]);
        }
    }
    shared
}

/// How alike two names are, 0 to 1: the weight of the words they share over the weight of all their words. A word
/// that is missing on either side counts against it. Another number is another name ("Volume 1", "Volume 2"; "Led
/// Zeppelin", "Led Zeppelin II"), and so is another year.
pub fn closeness(a: &str, b: &str) -> f64 {
    let (a, b) = (words(a), words(b));
    let all: f64 = a.iter().chain(&b).map(|w| weight(w)).sum();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (mut left, mut right) = (vec![false; a.len()], vec![false; b.len()]);
    let mut shared = 0.0;
    for exact in [true, false] {
        for i in 0..a.len() {
            let fits = |j: &usize| !right[*j] && if exact { a[i] == b[*j] } else { near(&a[i], &b[*j]) };
            if left[i] {
                continue;
            }
            if let Some(j) = (0..b.len()).find(fits) {
                (left[i], right[j]) = (true, true);
                shared += (weight(&a[i]) + weight(&b[j])) * if exact { 1.0 } else { NEARLY };
            }
        }
        shared += joined(&a, &b, &mut left, &mut right) + joined(&b, &a, &mut right, &mut left);
    }
    let over = |words: &[String], taken: &[bool]| words.iter().zip(taken).filter(|(w, t)| !**t && number(w)).map(|(w, _)| year(w).is_some()).collect::<Vec<bool>>();
    let (x, y) = (over(&a, &left), over(&b, &right));
    if x.iter().chain(&y).any(|is_year| !is_year) || (!x.is_empty() && !y.is_empty()) {
        return 0.0;
    }
    shared / all
}

/// One name is the start of the other, which goes on: "Exposition Internationale" and "Exposition Internationale des
/// Arts et Techniques". At least two words that say something, and what follows is no number of a series.
pub fn begins(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.iter().filter(|w| !SMALL.contains(&w.as_str())).count() >= 2
        && short.iter().zip(&long).all(|(x, y)| near(x, y))
        && long.get(short.len()).is_some_and(|next| !(number(next) && year(next).is_none()) && !matches!(next.as_str(), "volume" | "part" | "live"))
}

/// One name stands whole in the other: "Nick Cave" in "Nick Cave & The Bad Seeds". It has at least two words that say
/// something.
pub fn holds(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.iter().filter(|w| !SMALL.contains(&w.as_str())).count() >= 2 && long.windows(short.len()).any(|part| part.iter().zip(&short).all(|(x, y)| near(x, y)))
}

/// The words a name is asked by when no name fits exactly: folded as a search service folds them (a Roman numeral
/// stays one), without the ones that say little unless there are no others; eight at most.
pub fn asked(name: &str) -> Vec<String> {
    let folded = parse::folded(&clean(name).name);
    let mut out: Vec<String> = vec![];
    let all: Vec<&str> = folded.split_whitespace().collect();
    let any = all.iter().any(|w| !SMALL.contains(w));
    for w in all {
        if (!any || !SMALL.contains(&w)) && !out.iter().any(|x| x == w) {
            out.push(w.to_string());
        }
    }
    out.truncate(8);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_loses_what_was_added_to_it_and_never_itself() {
        let of = |name: &str| {
            let c = clean(name);
            (c.name, c.year)
        };
        for (name, plain, year) in [
            ("(2006) Les Joyaux De La Princesse", "Les Joyaux De La Princesse", Some(2006)),
            ("Les Joyaux De La Princesse [1998]", "Les Joyaux De La Princesse", Some(1998)),
            ("1998 - Exposition Internationale", "Exposition Internationale", Some(1998)),
            ("Blue - 1971", "Blue", Some(1971)),
            ("Croix De Bois, Croix De Feu 10'' LP", "Croix De Bois, Croix De Feu", None),
            ("Croix De Bois - Croix De Feu (10 '') + Flexi", "Croix De Bois - Croix De Feu", None),
            ("Croix De Bois - Croix De Feu (10'' LP) [@ 192]", "Croix De Bois - Croix De Feu", None),
            ("Exposition Internationale CD1", "Exposition Internationale", None),
            ("OK Computer (Collector's Edition) [Remastered 2009]", "OK Computer", None),
            ("Blue [FLAC 24-bit]", "Blue", None),
            ("Les_Joyaux_De_La_Princesse", "Les Joyaux De La Princesse", None),
            // Names that are a year, a format or brackets; words that say something; a year inside a name
            ("1989", "1989", None),
            ("( )", "( )", None),
            ("LP", "LP", None),
            ("Blue (Live)", "Blue (Live)", None),
            ("(What's the Story) Morning Glory?", "(What's the Story) Morning Glory?", None),
            ("Paris 1937", "Paris 1937", None),
            ("Blink-182", "Blink-182", None),
            ("Absinthe EP", "Absinthe EP", None),
        ] {
            assert_eq!(of(name), (plain.to_string(), year), "{name}");
        }
    }

    #[test]
    fn what_a_program_writes_when_it_does_not_know_is_no_name() {
        for name in ["Unknown Artist", "unknown album", "Unknown Album (12/3/2004 5:10:11 PM)", "Unbekannter Künstler", "Unknown"] {
            assert!(is_filler(name), "{name}");
        }
        for name in ["Unknown Pleasures", "Untitled", "The Unknown Artist Speaks", "Unknown Mortal Orchestra", ""] {
            assert!(!is_filler(name), "{name}");
        }
    }

    #[test]
    fn a_folders_name_says_its_artist_its_album_and_its_year_in_any_order() {
        let of = |name: &str, above: Option<&str>| from_folder(name, above).map(|f| (f.artist, f.album, f.year));
        let is = |artist: &str, album: &str, year: Option<u32>| Some((artist.to_string(), album.to_string(), year));
        assert_eq!(of("(1998) Les Joyaux De La Princesse - Exposition Internationale (Arts Et Techniques - Paris 1937)", None), is("Les Joyaux De La Princesse", "Exposition Internationale (Arts Et Techniques - Paris 1937)", Some(1998)));
        assert_eq!(of("Joni Mitchell - 1971 - Blue", None), is("Joni Mitchell", "Blue", Some(1971)));
        assert_eq!(of("1971 - Joni Mitchell - Blue", None), is("Joni Mitchell", "Blue", Some(1971)));
        assert_eq!(of("Joni Mitchell - Blue (1971)", None), is("Joni Mitchell", "Blue (1971)", Some(1971)));
        assert_eq!(of("Joni Mitchell - Blue", None), is("Joni Mitchell", "Blue", None));
        assert_eq!(of("blood axis &  les joyaux de la princesse - absinthe - la folie verte", None), is("blood axis & les joyaux de la princesse", "absinthe - la folie verte", None));
        assert_eq!(of("Taylor Swift - 1989", None), is("Taylor Swift", "1989", None));
        // The artist is the folder above
        assert_eq!(of("1971 - Blue", Some("Joni Mitchell")), is("Joni Mitchell", "Blue", Some(1971)));
        assert_eq!(of("(1971) Blue", Some("Joni Mitchell")), is("Joni Mitchell", "Blue", Some(1971)));
        assert_eq!(of("1971 - Blue", None), is("", "Blue", Some(1971)));
        // Nothing to read
        assert_eq!(of("Recordings", Some("Music")), None);
        assert_eq!(of("1989", Some("Taylor Swift")), None);
    }

    #[test]
    fn a_typo_is_nearly_the_word_as_the_windows_search_has_it() {
        let table: serde_json::Value = serde_json::from_str(include_str!("../../src/media/near-words.json")).unwrap();
        for (list, expected) in [("near", true), ("far", false)] {
            let pairs = table[list].as_array().unwrap();
            assert!(!pairs.is_empty());
            for pair in pairs {
                let (a, b) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
                assert_eq!((near(a, b), near(b, a)), (expected, expected), "{a} / {b}");
            }
        }
    }

    #[test]
    fn names_are_as_alike_as_the_words_they_share() {
        for (a, b) in [("Joni Mitchel", "Joni Mitchell"), ("WitchHunt & Rites Of Samhain", "Witch-Hunt & The Rites Of Samhain"), ("Les Joyeaux de la Princesse", "Les Joyaux De La Princesse"), ("Greatest Hits Vol. 2", "Greatest Hits, Volume II"), ("Sigur Rós", "Sigur Ros")] {
            assert!(closeness(a, b) >= 0.9, "{a} / {b}: {}", closeness(a, b));
        }
        // The small words weigh little, on either side
        assert!(closeness("Joyaux Princesse", "Les Joyaux De La Princesse") >= 0.75);
        // Another number or year is another name, however long the rest
        for (a, b) in [("Greatest Hits Volume 1", "Greatest Hits Volume 2"), ("Led Zeppelin", "Led Zeppelin II"), ("Live in Paris 1975", "Live in Paris 1976"), ("Blue", "Blue Train"), ("Blue", "Kind of Blue"), ("", "Blue")] {
            assert!(closeness(a, b) < 0.75, "{a} / {b}: {}", closeness(a, b));
        }
        assert!(begins("Exposition Internationale", "Exposition Internationale des Arts et Techniques - Paris 1937"));
        assert!(holds("Nick Cave & The Bad Seeds", "Nick Cave") && holds("Les Joyaux De La Princesse", "Blood Axis & Les Joyaux de la Princesse"));
        assert!(!holds("Sting & Shaggy", "Sting") && !holds("The The", "The The Band"));
        for (a, b) in [("Blue", "Blue Train"), ("The Blue", "The Blue Album"), ("Greatest Hits", "Greatest Hits Volume 2"), ("Led Zeppelin", "Led Zeppelin II"), ("Joni Mitchell", "Joni Mitchell")] {
            assert!(!begins(a, b), "{a} / {b}");
        }
    }

    #[test]
    fn a_name_is_asked_by_the_words_that_say_something() {
        assert_eq!(asked("(2006) Les Joyaux De La Princesse"), ["joyaux", "princesse"]);
        assert_eq!(asked("Led Zeppelin II"), ["led", "zeppelin", "ii"]);
        assert_eq!(asked("The The"), ["the"]);
        assert_eq!(asked("Croix De Bois, Croix De Feu 10'' LP"), ["croix", "bois", "feu"]);
    }
}
