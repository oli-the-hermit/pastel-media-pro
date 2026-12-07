//! How sure it is that a file is a title: points for its name, its year and its length (a series: whether its
//! episodes fit), and the reasons when something doesn't fit. From `AUTO` up a match is taken as it is; from `LEAST`
//! up it is taken and shown to the person ("Needs a look"); under that the file stays without a match.

use crate::parse;
use crate::tmdb::{same_title, Candidate, Kind, Title};

pub const AUTO: i32 = 75;
pub const LEAST: i32 = 50;

/// What a file (or a series' files) says about itself.
#[derive(Debug, Clone, Default)]
pub struct Local {
    pub name: String,
    /// Parts of the name worth trying when the whole of it finds nothing ("Das Boot - The Director's Cut").
    pub parts: Vec<String>,
    pub year: Option<u16>,
    /// A film's length.
    pub minutes: Option<f64>,
    /// A series' seasons here, each with its highest episode number; season `None` for running numbers.
    pub seasons: Vec<(Option<u32>, u32)>,
    /// Other ways to read what the files say, tried in turn when the name as it reads finds no sure title.
    pub others: Vec<Other>,
}

/// Another way to read a file's name: without what was added at its end ("The Third Man 12345"), or as its folder
/// is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Other {
    pub name: String,
    /// Its own year, when it has one (a folder's); the file's otherwise.
    pub year: Option<u16>,
    /// As good as the name itself: what was cut is no word at all (a long number, an id), or it is the film's own
    /// folder. Otherwise it is a guess (a word was cut): a title found by it is taken and always shown to the person.
    pub sure: bool,
}

impl Local {
    /// The same files, read that other way.
    pub fn read_as(&self, other: &Other) -> Local {
        Local { parts: parts(&other.name), name: other.name.clone(), year: other.year.or(self.year), minutes: self.minutes, seasons: self.seasons.clone(), others: vec![] }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Score {
    pub points: i32,
    /// Words the window knows (`strings.look.reasons`).
    pub reasons: Vec<&'static str>,
}

/// How much two names have in common, 0 to 1: their shared words, twice, over all their words.
pub(crate) fn overlap(a: &str, b: &str) -> f64 {
    let (a, mut b) = (parse::words(a), parse::words(b));
    let all = a.len() + b.len();
    if all == 0 {
        return 0.0;
    }
    let mut shared = 0;
    for w in &a {
        if let Some(i) = b.iter().position(|x| x == w) {
            b.swap_remove(i);
            shared += 1;
        }
    }
    2.0 * shared as f64 / all as f64
}

fn name_points<'a>(kind: Kind, local: &Local, names: impl Iterator<Item = &'a str> + Clone, others: impl Iterator<Item = &'a str>) -> (i32, Option<&'static str>) {
    if names.clone().any(|n| same_title(kind, n, &local.name)) {
        return (50, None);
    }
    if others.into_iter().any(|n| same_title(kind, n, &local.name)) {
        return (45, Some("other-name"));
    }
    let best = names.clone().map(|n| overlap(n, &local.name)).fold(0.0, f64::max);
    if best >= 0.9 {
        return (35, Some("close-name"));
    }
    if local.parts.iter().any(|p| names.clone().any(|n| same_title(kind, n, p))) {
        return (28, Some("close-name"));
    }
    if best >= 0.75 {
        return (20, Some("close-name"));
    }
    (0, Some("close-name"))
}

fn year_points(file: Option<u16>, title: Option<u16>) -> (i32, Option<&'static str>) {
    match (file, title) {
        (Some(a), Some(b)) if a == b => (25, None),
        (Some(a), Some(b)) if a.abs_diff(b) == 1 => (18, Some("year-near")),
        (Some(_), Some(_)) => (-30, Some("year-off")),
        _ => (8, Some("no-year")),
    }
}

/// What a search's answer is worth before its details are asked for; 0 when its name is another one.
pub fn first(kind: Kind, local: &Local, c: &Candidate) -> i32 {
    let names = [c.title.as_str(), c.original_title.as_str()];
    let (name, _) = name_points(kind, local, names.into_iter().filter(|n| !n.is_empty()), std::iter::empty());
    if name == 0 {
        return 0;
    }
    (name + year_points(local.year, c.year).0).max(1)
}

/// A title's points, with everything that is known of it.
pub fn full(kind: Kind, local: &Local, t: &Title) -> Score {
    let mut score = Score::default();
    let mut add = |(points, reason): (i32, Option<&'static str>)| {
        score.points += points;
        score.reasons.extend(reason);
    };
    let names = [Some(t.title.as_str()), t.original_title.as_deref()];
    let (name, why) = name_points(kind, local, names.into_iter().flatten(), t.also_called.iter().map(String::as_str));
    if name == 0 {
        return Score { points: 0, reasons: vec!["close-name"] };
    }
    add((name, why));
    add(year_points(local.year, t.year));
    match kind {
        Kind::Movie => {
            if let (Some(file), Some(title)) = (local.minutes.filter(|m| *m > 0.0), t.runtime_min) {
                let off = (file - title as f64).abs();
                let part = off / title as f64;
                add(match () {
                    _ if part <= 0.05 || off <= 3.0 => (15, None),
                    _ if part <= 0.15 => (8, None),
                    _ if part <= 0.35 => (0, None),
                    // Another cut is a few minutes longer; a clip, or another film, is far off.
                    _ => (-20, Some("length-off")),
                });
            }
        }
        Kind::Show => {
            if !t.seasons.is_empty() && !local.seasons.is_empty() {
                let regular = |n: u32| t.seasons.iter().find(|s| s.number == n).map(|s| s.episodes);
                let total: u32 = t.seasons.iter().filter(|s| s.number > 0).map(|s| s.episodes).sum();
                // A season may be ahead of TMDB's list by an episode or two.
                let fits = local.seasons.iter().all(|(season, last)| match season {
                    Some(0) => true,
                    Some(n) => regular(*n).is_some_and(|count| *last <= count + 2) || (*n == 1 && *last <= total + 2),
                    None => *last <= total + 2,
                });
                add(if fits { (15, None) } else { (-10, Some("episodes-off")) });
            }
        }
    }
    score
}

/// A title found by a guess is never sure by itself: it is shown to the person as a name that is close.
pub fn guessed(mut score: Score) -> Score {
    score.points = score.points.min(AUTO - 1);
    if !score.reasons.contains(&"close-name") {
        score.reasons.push("close-name");
    }
    score
}

/// A title's points when it is asked again by its number, whichever way the files are read: the best of them. It is
/// the only title in question, so it counts as `best` counts one with no rival: a film that was sure when it was
/// found stays sure.
pub fn again(kind: Kind, local: &Local, t: &Title) -> Score {
    let alone = |local: &Local| {
        let mut score = full(kind, local, t);
        if score.points > 0 {
            score.points += 5;
        }
        score
    };
    local.others.iter().fold(alone(local), |best, other| {
        let read = alone(&local.read_as(other));
        let read = if other.sure { read } else { guessed(read) };
        if read.points > best.points {
            read
        } else {
            best
        }
    })
}

/// The best of several titles, or nothing when none is close enough. Two that are nearly as good make it unsure.
pub fn best(kind: Kind, local: &Local, titles: Vec<Title>) -> Option<(Title, Score)> {
    let mut scored: Vec<(Title, Score)> = titles.into_iter().map(|t| (full(kind, local, &t), t)).map(|(s, t)| (t, s)).collect();
    // In the order they came where they tie: the best known first.
    scored.sort_by_key(|(_, s)| -s.points);
    let rival = scored.get(1).map(|(_, s)| s.points);
    let (title, mut score) = scored.into_iter().next()?;
    if rival.is_some_and(|r| r > 0 && r + 10 >= score.points) {
        // Still the likeliest of them: shown to the person, not dropped.
        score.points = (score.points - 10).max(score.points.min(LEAST));
        score.reasons.push("several");
    } else if score.points > 0 {
        score.points += 5;
    }
    (score.points >= LEAST).then_some((title, score))
}

/// The parts of a name worth a search of their own.
pub fn parts(name: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for separator in [" - ", ": ", " – ", "("] {
        if let Some((a, b)) = name.split_once(separator) {
            for part in [a, b] {
                let part = part.trim_matches(|c: char| c.is_whitespace() || "()[]-–:".contains(c)).to_string();
                if part.chars().count() >= 4 && part != name && !out.contains(&part) {
                    out.push(part);
                }
            }
        }
    }
    out.truncate(2);
    out
}

/// A word that is no word of a title: a number of five digits or more, or letters and digits mixed over six or more
/// (an id, a hash). "2049", "13" and "Se7en" are words of titles.
fn no_word(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    let all = word.chars().count();
    word.chars().all(|c| c.is_ascii_alphanumeric()) && ((digits == all && all >= 5) || (digits > 0 && digits < all && all >= 6))
}

/// A name without what was added to it, best first: without the ids at its ends (as good as the name itself), then
/// without its last word, and its last two (guesses). At least two words stay, or one of four letters before a number.
pub fn cuts(name: &str) -> Vec<Other> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let mut kept = &words[..];
    while kept.len() > 1 && no_word(kept[kept.len() - 1]) {
        kept = &kept[..kept.len() - 1];
    }
    while kept.len() > 1 && no_word(kept[0]) {
        kept = &kept[1..];
    }
    let mut out = vec![];
    if kept.len() < words.len() {
        out.push(Other { name: kept.join(" "), year: None, sure: true });
    }
    for _ in 0..2 {
        let Some((last, rest)) = kept.split_last() else { break };
        let number = last.chars().all(|c| c.is_ascii_digit());
        let enough = rest.len() >= 2 || (rest.len() == 1 && number && rest[0].chars().count() >= 4);
        if !enough {
            break;
        }
        kept = rest;
        out.push(Other { name: kept.join(" "), year: None, sure: false });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmdb::Season;

    fn file(name: &str, year: Option<u16>, minutes: Option<f64>) -> Local {
        Local { name: name.into(), parts: parts(name), year, minutes, ..Default::default() }
    }

    fn film(title: &str, year: u16, minutes: u32) -> Title {
        Title { title: title.into(), year: Some(year), runtime_min: Some(minutes), ..Default::default() }
    }

    fn verdict(local: &Local, titles: Vec<Title>) -> (&'static str, Option<u16>) {
        match best(Kind::Movie, local, titles) {
            None => ("none", None),
            Some((t, s)) => (if s.points >= AUTO { "sure" } else { "unsure" }, t.year),
        }
    }

    /// Names as files give them, and what should come of each.
    #[test]
    fn a_labelled_list_of_files() {
        let heat = || vec![film("Heat", 1995, 170), film("Heat", 1986, 101), film("Heat", 2013, 117)];
        // The name and the year, whatever else there is
        assert_eq!(verdict(&file("Heat", Some(1995), Some(170.0)), heat()), ("sure", Some(1995)));
        assert_eq!(verdict(&file("Heat", Some(1995), None), vec![film("Heat", 1995, 170)]), ("sure", Some(1995)));
        // No year: its length says which; two titles of a name are worth a look
        assert_eq!(verdict(&file("Heat", None, Some(101.0)), heat()).1, Some(1986));
        assert_eq!(verdict(&file("Heat", None, None), heat()), ("unsure", Some(1995)));
        // No year, but the only title of that name and of that length
        assert_eq!(verdict(&file("Ninja Scroll", None, Some(94.0)), vec![film("Ninja Scroll", 1993, 94)]), ("sure", Some(1993)));
        // A home video that shares a film's name is far too short for it
        assert_eq!(verdict(&file("Birthday", None, Some(4.0)), vec![film("Birthday", 2009, 104)]), ("none", None));
        // A sequel is not the film it follows
        assert_eq!(verdict(&file("Rocky II", Some(1979), Some(119.0)), vec![film("Rocky", 1976, 120)]), ("none", None));
        assert_eq!(verdict(&file("Blade Runner 2049", Some(2017), Some(164.0)), vec![film("Blade Runner 2049", 2017, 164)]), ("sure", Some(2017)));
        // A year off by one, as release dates go; further off is another film
        assert_eq!(verdict(&file("Amelie", Some(2002), Some(122.0)), vec![Title { original_title: Some("Amélie".into()), ..film("Amelie from Montmartre", 2001, 122) }]), ("sure", Some(2001)));
        assert_eq!(verdict(&file("Solaris", Some(1972), Some(166.0)), vec![film("Solaris", 2002, 99)]), ("none", None));
        // A name TMDB knows it by elsewhere, and one that is nearly it
        let also = Title { also_called: vec!["Das Bumerang Projekt".into()], ..film("Boomerang", 1992, 117) };
        assert_eq!(verdict(&file("Das Bumerang Projekt", Some(1992), Some(117.0)), vec![also]), ("sure", Some(1992)));
        assert_eq!(verdict(&file("Vampire Hunter D - Bloodlust", Some(2000), Some(103.0)), vec![film("Vampire Hunter D: Bloodlust", 2000, 103)]), ("sure", Some(2000)));
        assert_eq!(verdict(&file("The Adventures of Baron Munchausen Restored", Some(1988), Some(126.0)), vec![film("The Adventures of Baron Munchausen", 1988, 126)]), ("sure", Some(1988)));
        // Only part of the name: taken, and shown
        assert_eq!(verdict(&file("Kill Bill - The Whole Bloody Affair", Some(2003), Some(111.0)), vec![film("Kill Bill", 2003, 111)]), ("unsure", Some(2003)));
        // Nothing in common
        assert_eq!(verdict(&file("Holiday 2019 GoPro", Some(2019), Some(30.0)), vec![film("Another Round", 2019, 117)]), ("none", None));
    }

    #[test]
    fn a_series_is_sure_when_its_episodes_fit() {
        let season = |number: u32, episodes: u32| Season { number, episodes, ..Default::default() };
        let show = |year: u16, seasons: Vec<Season>| Title { title: "Doctor Who".into(), year: Some(year), seasons, ..Default::default() };
        let local = |year: Option<u16>, seasons: Vec<(Option<u32>, u32)>| Local { name: "Doctor Who".into(), year, seasons, ..Default::default() };
        let old = || show(1963, vec![season(1, 42), season(2, 39)]);
        let new = || show(2005, (1..=13).map(|n| season(n, 13)).collect());
        let of = |l: Local, t: Vec<Title>| best(Kind::Show, &l, t).map(|(t, s)| (t.year, s.points >= AUTO));
        assert_eq!(of(local(None, vec![(Some(10), 12)]), vec![old(), new()]), Some((Some(2005), true)), "the old one has no season 10");
        assert_eq!(of(local(Some(2005), vec![(Some(1), 12)]), vec![old(), new()]), Some((Some(2005), true)));
        assert_eq!(of(local(None, vec![(Some(1), 12)]), vec![old(), new()]), Some((Some(1963), false)), "either fits: worth a look");
        assert_eq!(of(local(None, vec![(Some(0), 3), (None, 70)]), vec![old()]), Some((Some(1963), true)), "running numbers fit the whole of it");
    }

    #[test]
    fn a_name_is_read_again_without_what_was_added_to_it() {
        let names = |name: &str| cuts(name).into_iter().map(|o| (o.name, o.sure)).collect::<Vec<_>>();
        let (sure, guess) = (true, false);
        // An id is no word of a title: without it the name is as good as any
        assert_eq!(names("The Third Man 12345"), [("The Third Man".to_string(), sure), ("The Third".to_string(), guess)]);
        assert_eq!(names("3fa9c1d2 The Third Man"), [("The Third Man".to_string(), sure), ("The Third".to_string(), guess)]);
        // A short number may be the title's own ("Apollo 13"): cutting it is a guess, and so is cutting a word
        assert_eq!(names("Apollo 13"), [("Apollo".to_string(), guess)]);
        assert_eq!(names("The Third Man Restored Edition"), [("The Third Man Restored".to_string(), guess), ("The Third Man".to_string(), guess)]);
        // Too little would stay
        assert_eq!(names("Heat"), []);
        assert_eq!(names("Heat Remastered"), []);
        assert_eq!(names("Up 2"), []);
        assert_eq!(names("12345"), []);

        // The title is sure by the name without its id, and by nothing less
        let third = || vec![film("The Third Man", 1949, 104)];
        let third_man = Local { others: cuts("The Third Man 12345"), ..file("The Third Man 12345", None, Some(104.0)) };
        assert_eq!(verdict(&third_man, third()), ("none", None), "as it reads, the name is another one");
        assert_eq!(verdict(&third_man.read_as(&third_man.others[0]), third()), ("sure", Some(1949)));
        assert!(again(Kind::Movie, &third_man, &third()[0]).points >= AUTO, "asked again by its number, it is as sure as when it was found");
        // So is a film found by its plain name and its length (it fell under "sure" at its first refresh until 2026-12-06)
        assert!(again(Kind::Movie, &file("Ninja Scroll", None, Some(94.0)), &film("Ninja Scroll", 1993, 94)).points >= AUTO);
        // A guess is taken, and never sure
        let apollo = Local { others: cuts("Apollo 13"), ..file("Apollo 13", Some(1995), Some(140.0)) };
        let score = again(Kind::Movie, &apollo, &film("Apollo", 1995, 140));
        assert!((LEAST..AUTO).contains(&score.points) && score.reasons.contains(&"close-name"), "{score:?}");
    }

    #[test]
    fn a_names_parts() {
        assert_eq!(parts("Kill Bill - The Whole Bloody Affair"), ["Kill Bill", "The Whole Bloody Affair"]);
        assert_eq!(parts("Heat"), Vec::<String>::new());
    }
}
