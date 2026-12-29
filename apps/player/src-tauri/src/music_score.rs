//! How sure it is that an album here is an album of MusicBrainz's: points for its title, its artist, its year and
//! how its songs fit an edition's, and the reasons when something doesn't fit. The films' lines (`score.rs`): from
//! `AUTO` up it is taken as it is; from `LEAST` up it is taken and shown to the person ("Needs a look"); under that
//! the album stays without a match.

//!
//! It is asked loosely and judged strictly (Plan 13): a name that is only close (`names.rs`) is never sure by itself.
//! The songs decide: as many, and as long or called the same, and it is.

use crate::musicbrainz::{Album, Edition, Release, Song, VARIOUS};
use crate::names;
use crate::parse;
pub use crate::score::{Score, AUTO, LEAST};

/// A song of an album here, as its file says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MySong {
    pub disc: Option<u32>,
    pub number: Option<u32>,
    pub title: String,
    pub secs: f64,
}

/// How many seconds apart two lengths of one song may be: rips and pressings differ by a few.
pub const APART: f64 = 7.0;

/// What an album here says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mine {
    /// "" for an album by several artists.
    pub artist: String,
    pub title: String,
    pub year: Option<u32>,
    pub songs: Vec<MySong>,
    /// Its names were read from its folder's name, not from tags: whatever is found is a guess.
    pub guessed: bool,
    /// What its folder's name says, when that is something: asked by when its tags find nothing.
    pub folder: Option<names::Folder>,
}

impl Mine {
    /// The album as its folder's name has it: a guess. Nothing when the folder says what the tags say.
    pub fn by_folder(&self) -> Option<Mine> {
        let f = self.folder.as_ref()?;
        let artist = if f.artist.is_empty() { self.artist.clone() } else { f.artist.clone() };
        let told = same(&artist, &self.artist) && same(&names::clean(&f.album).name, &names::clean(&self.title).name);
        (!told && !artist.is_empty()).then(|| Mine { artist, title: f.album.clone(), year: self.year.or(f.year), songs: self.songs.clone(), guessed: true, folder: None })
    }
}

/// A name as it is compared and kept: its words, lower case, without accents or punctuation.
pub(crate) fn folded(s: &str) -> String {
    parse::words(s).join(" ")
}

/// Two names that are one: case, accents and punctuation aside. Unlike a series' name (`parse::series_key`), an
/// album's keeps its year and its number: "1989" and "Led Zeppelin II" are names.
pub fn same(a: &str, b: &str) -> bool {
    let a = folded(a);
    !a.is_empty() && a == folded(b)
}

/// A title without what stands in brackets at its end: "OK Computer (Collector's Edition) [Remastered]".
pub fn plain(title: &str) -> String {
    let mut t = title.trim();
    loop {
        let cut = match t.chars().last() {
            Some(')') => t.rfind('('),
            Some(']') => t.rfind('['),
            _ => None,
        };
        match cut.map(|at| t[..at].trim_end()) {
            Some(shorter) if !shorter.is_empty() => t = shorter,
            _ => return t.to_string(),
        }
    }
}

pub fn name_points(mine: &str, theirs: &str) -> (i32, Option<&'static str>) {
    if same(mine, theirs) {
        return (50, None);
    }
    let (a, b) = (plain(mine), plain(theirs));
    if same(&a, &b) {
        return (45, Some("edition-name"));
    }
    // "Croix De Feu 10'' LP" and "Croix De Feu"
    let (c, d) = (names::clean(mine).name, names::clean(theirs).name);
    let (e, f) = (plain(&c), plain(&d));
    if same(&c, &d) || same(&e, &f) {
        return (40, Some("cleaned"));
    }
    let shared = names::closeness(&c, &d).max(names::closeness(&e, &f));
    if shared >= 0.9 {
        (35, Some("close-name"))
    } else if shared >= 0.75 {
        (20, Some("close-name"))
    } else if names::begins(&c, &d) || names::begins(&e, &f) {
        (15, Some("part-name"))
    } else {
        (0, Some("close-name"))
    }
}

/// An artist's name without its "The", wherever it is filed: "The Beatles", "Beatles, The".
pub(crate) fn artist_name(s: &str) -> String {
    let f = folded(s);
    f.strip_prefix("the ").or(f.strip_suffix(" the")).map(String::from).unwrap_or(f)
}

fn artist_points(mine: &str, album: &Album) -> (i32, Option<&'static str>) {
    if mine.trim().is_empty() {
        // An album by several artists: MusicBrainz files those under "Various Artists".
        let various = album.artists.iter().any(|c| c.id == VARIOUS || same(&c.name, "Various Artists"));
        return if various { (15, None) } else { (0, Some("no-artist")) };
    }
    let (mine, cleaned) = (artist_name(mine), artist_name(&names::clean(mine).name));
    // "Simon & Garfunkel" is one artist; "Lou Reed & Metallica" is two, credited one after the other
    let together = artist_name(&album.artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" and "));
    let named = |mine: &str| together == mine || album.artists.iter().any(|c| artist_name(&c.name) == mine);
    if named(&mine) {
        return (25, None);
    }
    if named(&cleaned) {
        return (25, Some("cleaned"));
    }
    let close = |theirs: &str| names::closeness(theirs, &cleaned) >= 0.75 || names::holds(theirs, &cleaned);
    if close(&together) || album.artists.iter().any(|c| close(&artist_name(&c.name))) {
        (10, Some("close-artist"))
    } else {
        (-30, Some("artist-off"))
    }
}

/// The files' year is often a reissue's, later than the album's own: only an earlier one speaks against it.
fn year_points(mine: Option<u32>, theirs: Option<u32>) -> (i32, Option<&'static str>) {
    match (mine, theirs) {
        (Some(a), Some(b)) if a == b => (10, None),
        (Some(a), Some(b)) if a.abs_diff(b) == 1 => (6, None),
        (Some(a), Some(b)) if a < b => (-10, Some("year-off")),
        _ => (0, None),
    }
}

fn add(score: &mut Score, (points, reason): (i32, Option<&'static str>)) {
    score.points += points;
    if let Some(r) = reason.filter(|r| !score.reasons.contains(r)) {
        score.reasons.push(r);
    }
}

/// What a search's answer is worth by its names and year alone, before its editions are asked for.
pub fn first(mine: &Mine, album: &Album) -> Score {
    let mut score = Score::default();
    add(&mut score, name_points(&mine.title, &album.title));
    add(&mut score, artist_points(&mine.artist, album));
    add(&mut score, year_points(mine.year, album.year()));
    score
}

/// Reasons that say a name is not the one that was asked for, only close to it.
const CLOSE: &[&str] = &["close-name", "part-name", "cleaned", "close-artist"];

/// What a name alone can be worth: the album's own name by its own artist, so nothing needs to be asked more loosely.
pub fn plain_enough(score: &Score) -> bool {
    score.points >= 60 && !score.reasons.iter().any(|r| CLOSE.contains(r) || *r == "artist-off")
}

/// How many songs each disc of the album here holds, in order; songs with no disc are on the first.
fn layout(mine: &Mine) -> Vec<u32> {
    let mut discs: std::collections::BTreeMap<u32, u32> = Default::default();
    for s in &mine.songs {
        *discs.entry(s.disc.unwrap_or(1)).or_default() += 1;
    }
    discs.into_values().collect()
}

/// The edition whose songs fit the files best: as many songs, on as many discs; then an official one, then the
/// earliest.
pub fn pick<'a>(mine: &Mine, editions: &'a [Edition]) -> Option<&'a Edition> {
    let (have, discs) = (mine.songs.len() as u32, layout(mine));
    editions.iter().filter(|e| e.songs() > 0).min_by_key(|e| {
        let status = match e.status.as_deref() {
            Some("Official") => 0,
            None => 1,
            _ => 2,
        };
        (e.songs().abs_diff(have), (e.discs != discs) as u8, status, e.date.clone().unwrap_or_else(|| "9999".into()), e.id.clone())
    })
}

/// Whether the files could be this edition's songs: as many is the strongest sign there is; fewer says nothing (an
/// album that is here in part); more than the edition holds speaks against it.
fn count_points(have: usize, edition: &Edition) -> (i32, Option<&'static str>) {
    let theirs = edition.songs() as usize;
    if theirs == 0 || have == 0 {
        (0, None)
    } else if have == theirs {
        (15, None)
    } else if have < theirs {
        (0, None)
    } else {
        (-20, Some("tracks-off"))
    }
}

/// A search's answer with its best edition counted in.
pub fn with_edition(first: &Score, mine: &Mine, edition: Option<&Edition>) -> Score {
    let mut score = first.clone();
    if let Some(e) = edition {
        add(&mut score, count_points(mine.songs.len(), e));
    }
    score
}

/// The songs here beside the edition's, by disc and number: lengths that agree add a little, lengths that are all
/// different say it is another album.
fn length_points(mine: &Mine, release: &Release) -> (i32, Option<&'static str>) {
    let (mut pairs, mut near) = (0, 0);
    for s in mine.songs.iter().filter(|s| s.secs > 0.0) {
        let Some(number) = s.number else { continue };
        let Some(theirs) = release.songs.iter().find(|t| t.disc == s.disc.unwrap_or(1) && t.position == number).and_then(|t| t.length) else { continue };
        pairs += 1;
        near += ((theirs as f64 / 1000.0 - s.secs).abs() <= APART) as usize;
    }
    if pairs < 3 {
        return (0, None);
    }
    let share = near as f64 / pairs as f64;
    if share >= 0.8 {
        (5, None)
    } else if share < 0.3 {
        (-15, Some("lengths-off"))
    } else {
        (0, None)
    }
}

/// The files are this edition's songs: as many as it holds, three at least, and at their places they are as long as its
/// songs, or called the same. That is what makes an album sure when its name is only close.
fn songs_agree(mine: &Mine, release: &Release) -> bool {
    let have = mine.songs.len();
    if have < 3 || have != release.songs.len() {
        return false;
    }
    let (mut long, mut called) = (0, 0);
    for s in &mine.songs {
        let Some(theirs) = s.number.and_then(|n| release.songs.iter().find(|t| t.disc == s.disc.unwrap_or(1) && t.position == n)) else { continue };
        long += near(s, theirs) as usize;
        called += (names::closeness(&s.title, &theirs.title) >= 0.75) as usize;
    }
    long.max(called) * 5 >= have * 4
}

/// Lengths that agree, for a song's place in an edition: seven seconds apart at most, as `length_points` counts.
fn near(mine: &MySong, theirs: &Song) -> bool {
    mine.secs > 0.0 && theirs.length.is_some_and(|l| (l as f64 / 1000.0 - mine.secs).abs() <= APART)
}

/// Which of the edition's songs each song here is (Round T), by its index in `release.songs`. Titles come first:
/// a song with a number is the one at its disc and number when their titles agree; then any song is the one of its
/// title (the nearest length first, when the edition has it twice); then a song whose name holds a song's title
/// ("Joni Mitchell - Carey (Official Audio)", a file's name where its tags name no title) is that song, the
/// longest title first; last, a song with a number whose title is found nowhere ("Track 03") is the one at its
/// place when their lengths agree. Each of the edition's songs is taken once; a song that fits none has nothing.
pub fn fit(songs: &[MySong], release: &Release) -> Vec<Option<usize>> {
    let one_disc = release.songs.iter().all(|s| s.disc == release.songs.first().map_or(1, |f| f.disc));
    let titled = |mine: &MySong, theirs: &Song| same(&plain(&mine.title), &plain(&theirs.title));
    let place = |mine: &MySong| mine.number.and_then(|n| release.songs.iter().position(|t| t.position == n && (one_disc || t.disc == mine.disc.unwrap_or(1))));
    let mut taken = vec![false; release.songs.len()];
    let mut out: Vec<Option<usize>> = vec![None; songs.len()];
    // A title of one short word ("Us") is in too many names to say anything.
    let held = |mine: &str, theirs: &Song| Some(folded(&plain(&theirs.title))).filter(|t| t.len() >= 4 && format!(" {mine} ").contains(&format!(" {t} "))).map(|t| t.len());
    for step in 0..4 {
        for (i, mine) in songs.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let found = match step {
                0 => place(mine).filter(|at| !taken[*at] && titled(mine, &release.songs[*at])),
                1 => {
                    let length = |at: &usize| release.songs[*at].length.map_or(f64::MAX, |l| (l as f64 / 1000.0 - mine.secs).abs());
                    (0..release.songs.len()).filter(|at| !taken[*at] && titled(mine, &release.songs[*at])).min_by(|a, b| length(a).total_cmp(&length(b)))
                }
                2 => {
                    let name = folded(&mine.title);
                    (0..release.songs.len()).filter(|at| !taken[*at]).filter_map(|at| Some((held(&name, &release.songs[at])?, at))).max_by_key(|(length, at)| (*length, std::cmp::Reverse(*at))).map(|(_, at)| at)
                }
                _ => place(mine).filter(|at| !taken[*at] && near(mine, &release.songs[*at])),
            };
            if let Some(at) = found {
                taken[at] = true;
                out[i] = Some(at);
            }
        }
    }
    out
}

/// The last word: the edition's songs' lengths, a rival that is as good (`second`: the next best answer's points), and
/// a name that is only close or was guessed: sure when the songs agree, and never without that.
pub fn settle(mut score: Score, mine: &Mine, release: Option<&Release>, second: Option<i32>) -> Score {
    if let Some(r) = release {
        add(&mut score, length_points(mine, r));
    }
    match second {
        Some(other) if score.points - other < 10 => add(&mut score, (-10, Some("several"))),
        _ => score.points += 5,
    }
    score.points = score.points.clamp(0, 100);
    if mine.guessed {
        add(&mut score, (0, Some("guess")));
    }
    if mine.guessed || score.reasons.iter().any(|r| CLOSE.contains(r)) {
        let against = score.reasons.iter().any(|r| matches!(*r, "several" | "artist-off" | "lengths-off"));
        score.points = if !against && release.is_some_and(|r| songs_agree(mine, r)) { score.points.max(AUTO) } else { score.points.min(AUTO - 1) };
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::musicbrainz::{Credit, Song};

    fn album(title: &str, artist: &str, first: &str) -> Album {
        Album { id: "g".into(), title: title.into(), artists: vec![Credit { id: "a".into(), name: artist.into() }], first: Some(first.into()), ..Default::default() }
    }

    fn mine(artist: &str, title: &str, year: Option<u32>, songs: usize) -> Mine {
        Mine { artist: artist.into(), title: title.into(), year, songs: (1..=songs as u32).map(|n| MySong { disc: None, number: Some(n), title: format!("Song {n}"), secs: 200.0 }).collect(), guessed: false, folder: None }
    }

    fn edition(id: &str, discs: &[u32], status: Option<&str>, date: &str) -> Edition {
        Edition { id: id.into(), discs: discs.to_vec(), status: status.map(String::from), date: Some(date.into()), ..Default::default() }
    }

    #[test]
    fn an_albums_name_keeps_its_number_and_its_year_and_loses_only_its_brackets() {
        assert!(same("Led Zeppelin II", "led zeppelin 2"));
        assert!(!same("Led Zeppelin II", "Led Zeppelin"));
        assert!(!same("1989", "1989 (Taylor's Version)"));
        assert!(same("Sigur Rós", "sigur ros") && same("Law & Order", "Law and Order"));
        assert_eq!(plain("OK Computer (Collector's Edition) [Remastered]"), "OK Computer");
        assert_eq!(plain("(What's the Story) Morning Glory?"), "(What's the Story) Morning Glory?");
        assert_eq!(plain("( )"), "( )");
    }

    #[test]
    fn the_title_and_the_artist_make_it_sure_and_another_artist_makes_it_nothing() {
        let blue = album("Blue", "Joni Mitchell", "1971-06-22");
        let s = first(&mine("Joni Mitchell", "Blue", Some(1971), 10), &blue);
        assert_eq!((s.points, s.reasons.len()), (85, 0));
        // A reissue's year costs nothing; "The" is no part of an artist's name
        assert_eq!(first(&mine("Joni Mitchell", "Blue", Some(2007), 10), &blue).points, 75);
        assert_eq!(first(&mine("Beatles", "Help!", None, 14), &album("Help!", "The Beatles", "1965")).points, 75);
        // Another artist's album of the same name
        let other = first(&mine("Somebody Else", "Blue", None, 10), &blue);
        assert!(other.points < LEAST && other.reasons.contains(&"artist-off"), "{other:?}");
        // The files say a year before the album came out
        let early = first(&mine("Joni Mitchell", "Blue", Some(1965), 10), &blue);
        assert_eq!((early.points, early.reasons.as_slice()), (65, &["year-off"][..]));
        // Brackets on the files' title: nearly the name
        let deluxe = first(&mine("Radiohead", "OK Computer (Collector's Edition)", None, 12), &album("OK Computer", "Radiohead", "1997"));
        assert_eq!((deluxe.points, deluxe.reasons.as_slice()), (70, &["edition-name"][..]));
        // Two artists credited one after the other
        let two = Album { artists: vec![Credit { id: "a".into(), name: "Lou Reed".into() }, Credit { id: "b".into(), name: "Metallica".into() }], ..album("Lulu", "", "2011") };
        assert_eq!(first(&mine("Lou Reed & Metallica", "Lulu", None, 10), &two).points, 75);
    }

    #[test]
    fn an_album_by_many_is_sure_only_by_its_songs() {
        let various = Album { artists: vec![Credit { id: VARIOUS.into(), name: "Various Artists".into() }], ..album("English Folk", "", "2001") };
        let me = mine("", "English Folk", None, 12);
        let by_name = first(&me, &various);
        assert_eq!(by_name.points, 65);
        let whole = edition("e1", &[12], Some("Official"), "2001");
        assert_eq!(settle(with_edition(&by_name, &me, Some(&whole)), &me, None, None).points, 85);
        // Fewer songs than the edition holds: it may be this album in part, and it wants a look
        let part = settle(with_edition(&by_name, &me, Some(&edition("e2", &[20], Some("Official"), "2001"))), &me, None, None);
        assert!(part.points >= LEAST && part.points < AUTO, "{part:?}");
        // An album of that name by one artist is not this one
        let single = first(&me, &album("English Folk", "Bella Hardy", "2001"));
        assert!(single.reasons.contains(&"no-artist") && single.points == 50, "{single:?}");
    }

    #[test]
    fn the_edition_is_the_one_whose_songs_fit_and_more_songs_than_it_holds_speak_against_it() {
        let me = Mine { songs: (1..=14u32).map(|n| MySong { disc: Some(if n <= 8 { 1 } else { 2 }), number: Some(n), ..Default::default() }).collect(), ..mine("A", "B", None, 0) };
        let editions = [edition("one-disc", &[14], Some("Official"), "1990"), edition("two-discs", &[8, 6], Some("Official"), "1995"), edition("bootleg", &[8, 6], Some("Bootleg"), "1980"), edition("short", &[10], Some("Official"), "1970"), edition("empty", &[], None, "1960")];
        assert_eq!(pick(&me, &editions).map(|e| e.id.as_str()), Some("two-discs"));
        assert_eq!(pick(&mine("A", "B", None, 10), &editions).map(|e| e.id.as_str()), Some("short"));
        assert_eq!(pick(&me, &[]), None);
        let base = Score { points: 75, reasons: vec![] };
        assert_eq!(with_edition(&base, &me, Some(&editions[1])).points, 90);
        let over = with_edition(&base, &me, Some(&editions[3]));
        assert_eq!((over.points, over.reasons.as_slice()), (55, &["tracks-off"][..]));
    }

    #[test]
    fn lengths_a_rival_and_a_guess_have_the_last_word() {
        let me = mine("A", "B", None, 4);
        let songs = |secs: u64| (1..=4u32).map(|n| Song { disc: 1, position: n, length: Some(secs * 1000), ..Default::default() }).collect::<Vec<_>>();
        let fits = Release { songs: songs(203), ..Default::default() };
        let other = Release { songs: songs(95), ..Default::default() };
        let base = Score { points: 75, reasons: vec![] };
        assert_eq!(settle(base.clone(), &me, Some(&fits), None).points, 85);
        let off = settle(base.clone(), &me, Some(&other), None);
        assert_eq!((off.points, off.reasons.as_slice()), (65, &["lengths-off"][..]));
        // Another answer as good: both want a look
        let rival = settle(base.clone(), &me, None, Some(70));
        assert_eq!((rival.points, rival.reasons.as_slice()), (65, &["several"][..]));
        assert_eq!(settle(base.clone(), &me, None, Some(60)).points, 80);
        // Names read from a folder, or only close: sure when the songs agree, and never without that
        let folder = Mine { guessed: true, ..me.clone() };
        let high = Score { points: 95, reasons: vec![] };
        let guessed = settle(high.clone(), &folder, None, None);
        assert_eq!((guessed.points, guessed.reasons.as_slice()), (AUTO - 1, &["guess"][..]));
        assert!(settle(high.clone(), &folder, Some(&fits), None).points >= AUTO);
        for close in ["close-name", "part-name", "cleaned", "close-artist"] {
            let low = Score { points: 55, reasons: vec![close] };
            assert_eq!(settle(low.clone(), &me, Some(&fits), None).points, AUTO, "{close}");
            assert_eq!(settle(low.clone(), &me, Some(&other), None).points, 45, "songs of another length");
            assert_eq!(settle(low, &me, Some(&fits), Some(55)).points, 50, "two that are as good");
            assert_eq!(settle(Score { reasons: vec![close], ..high.clone() }, &me, None, None).points, AUTO - 1);
        }
        // One song more or less, or fewer than three to compare, proves nothing
        let few = Release { songs: songs(203)[..2].to_vec(), ..Default::default() };
        let low = Score { points: 70, reasons: vec!["close-name"] };
        assert!(settle(low.clone(), &mine("A", "B", None, 2), Some(&few), None).points < AUTO);
        assert!(settle(low.clone(), &mine("A", "B", None, 3), Some(&fits), None).points < AUTO);
        // MusicBrainz often has no lengths: then the songs' names
        let called = |word: &str| Release { songs: (1..=4u32).map(|n| Song { disc: 1, position: n, title: format!("{word} {n}"), ..Default::default() }).collect(), ..Default::default() };
        assert_eq!(settle(low.clone(), &me, Some(&called("Song")), None).points, AUTO);
        assert_eq!(settle(low, &me, Some(&called("Other")), None).points, AUTO - 1);
    }

    #[test]
    fn a_close_name_is_worth_less_the_further_it_is() {
        let of = |artist: &str, title: &str, theirs: &Album| {
            let s = first(&mine(artist, title, None, 0), theirs);
            (s.points, s.reasons)
        };
        let paris = album("Exposition Internationale des Arts et Techniques - Paris 1937", "Les Joyaux De La Princesse", "1998");
        assert_eq!(of("Les Joyaux De La Princesse", "Exposition Internationale", &paris), (40, vec!["part-name"]));
        let feu = album("Croix de Bois - Croix de Feu", "Les Joyaux de la Princesse", "2000");
        assert_eq!(of("(2006) Les Joyaux De La Princesse", "Croix De Bois, Croix De Feu 10'' LP", &feu), (65, vec!["cleaned"]));
        assert_eq!(of("Les Joyeaux De La Princesse", "Croix De Bois - Croix De Feu", &feu), (60, vec!["close-artist"]));
        let blue = album("Blue", "Joni Mitchell", "1971");
        assert_eq!(of("Joni Mitchel", "Blue", &blue), (60, vec!["close-artist"]));
        // All of a short name's words in a longer one say nothing; nor do two numbers of a series
        assert_eq!(of("John Coltrane", "Blue", &album("Blue Train", "John Coltrane", "1957")).0, 25);
        assert_eq!(of("Queen", "Greatest Hits", &album("Greatest Hits II", "Queen", "1991")).0, 25);
        assert_eq!(of("Beatles, The", "Help!", &album("Help!", "The Beatles", "1965")), (75, vec![]));
        assert_eq!(of("Nick Cave", "The Boatman's Call", &album("The Boatman's Call", "Nick Cave & The Bad Seeds", "1997")), (60, vec!["close-artist"]));
        assert_eq!(of("Sting & Shaggy", "44/876", &album("44/876", "Sting", "2018")).0, 20);
    }

    #[test]
    fn a_song_is_found_by_its_place_checked_by_title_or_length_else_by_its_title() {
        let song = |disc: u32, position: u32, title: &str, secs: u64| Song { disc, position, title: title.into(), length: Some(secs * 1000), ..Default::default() };
        let mine = |disc: Option<u32>, number: Option<u32>, title: &str, secs: f64| MySong { disc, number, title: title.into(), secs };
        let two_discs = Release { songs: vec![song(1, 1, "Dawn", 200), song(1, 2, "Noon", 180), song(2, 1, "Dusk", 240), song(2, 2, "Night", 300)], ..Default::default() };
        let here = [
            // By its place, its title alike
            mine(Some(1), Some(1), "Dawn (Remastered)", 0.0),
            // By its place, its length alike though its title is another
            mine(Some(2), Some(1), "Track 3", 241.0),
            // A number whose song is neither: then by its title, which is on the other disc
            mine(Some(1), Some(2), "Night", 299.0),
            // No number: by its title
            mine(None, None, "noon", 0.0),
            // Nothing alike
            mine(None, None, "Hidden track", 60.0),
        ];
        assert_eq!(fit(&here, &two_discs), vec![Some(0), Some(2), Some(3), Some(1), None]);
        // Files with no disc tags, all as long: the second disc's first song is never taken for the first disc's,
        // whichever comes first
        let even = Release { songs: two_discs.songs.iter().map(|s| Song { length: Some(200_000), ..s.clone() }).collect(), ..Default::default() };
        let untagged = [mine(None, Some(1), "Dusk", 200.0), mine(None, Some(1), "Dawn", 200.0), mine(None, Some(2), "Track 2", 200.0)];
        assert_eq!(fit(&untagged, &even), vec![Some(2), Some(0), Some(1)]);
        // One disc: a disc number in the tags says nothing; each of the edition's songs is taken once.
        let one = Release { songs: vec![song(1, 1, "Same", 100), song(1, 2, "Same", 200)], ..Default::default() };
        assert_eq!(fit(&[mine(Some(3), Some(2), "Same", 0.0), mine(None, None, "Same", 101.0), mine(None, None, "Same", 101.0)], &one), vec![Some(1), Some(0), None]);
    }

    #[test]
    fn a_name_that_holds_a_songs_title_is_that_song() {
        let song = |position: u32, title: &str| Song { disc: 1, position, title: title.into(), length: Some(200_000), ..Default::default() };
        let release = Release { songs: vec![song(1, "All I Want"), song(2, "Love"), song(3, "Love Song (Reprise)"), song(4, "Us")], ..Default::default() };
        // A file's name where its tags name no title: the longest title it holds; a song's own title comes first,
        // and a title of one short word says nothing
        let mine = |title: &str| MySong { title: title.into(), secs: 200.0, ..Default::default() };
        let here = [mine("Joni Mitchell - Love Song (Official Audio)"), mine("joni mitchell-all i want"), mine("Love"), mine("Joni and us")];
        assert_eq!(fit(&here, &release), vec![Some(2), Some(0), Some(1), None]);
    }
}
