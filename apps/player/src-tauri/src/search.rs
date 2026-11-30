//! "Find this title online": what a person typed or pasted, as a search at TMDB. A year beside the name helps the
//! search instead of spoiling it; an IMDb or TMDB address or number is the title itself.

use crate::online::Failure;
use crate::tmdb::{Candidate, Kind, Page, Tmdb};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

static IMDB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(tt\d{6,10})\b").unwrap());
static TMDB_ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)themoviedb\.org/(movie|tv)/(\d+)").unwrap());
static TMDB_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*tmdb\s*[:#-]?\s*(\d+)\s*$").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[]?\b((?:19|20)\d{2})\b[)\]]?").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    Imdb(String),
    /// A TMDB number, and which kind its address says it is.
    Tmdb(Option<Kind>, u64),
    Name {
        /// As it was typed.
        whole: String,
        /// Without the year, when there is one beside the name.
        name: String,
        year: Option<u16>,
    },
}

pub fn read(query: &str) -> Typed {
    if let Some(c) = IMDB.captures(query) {
        return Typed::Imdb(c[1].to_lowercase());
    }
    if let Some(c) = TMDB_ADDRESS.captures(query) {
        if let Ok(n) = c[2].parse() {
            return Typed::Tmdb(Some(if c[1].eq_ignore_ascii_case("tv") { Kind::Show } else { Kind::Movie }), n);
        }
    }
    if let Some(n) = TMDB_NUMBER.captures(query).and_then(|c| c[1].parse().ok()) {
        return Typed::Tmdb(None, n);
    }
    let whole = query.split_whitespace().collect::<Vec<_>>().join(" ");
    // The last year in it, unless the year is the whole name ("1917").
    if let Some(m) = YEAR.captures_iter(&whole).last() {
        let at = m.get(0).unwrap();
        let name = format!("{} {}", &whole[..at.start()], &whole[at.end()..]).split_whitespace().collect::<Vec<_>>().join(" ");
        let name = name.trim_matches(|c: char| c.is_whitespace() || "-–,.".contains(c)).to_string();
        if name.chars().any(char::is_alphanumeric) {
            return Typed::Name { name, year: m[1].parse().ok(), whole };
        }
    }
    Typed::Name { name: whole.clone(), whole, year: None }
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    #[serde(flatten)]
    pub page: Page,
    /// Nothing is from the year asked for: these are from any year.
    pub any_year: bool,
    /// What was pasted is a title of the other kind (a series, for a film).
    pub other_kind: bool,
}

/// Lists put together, each title once, the first lists first.
fn together(lists: Vec<Vec<Candidate>>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = vec![];
    for c in lists.into_iter().flatten() {
        if !out.iter().any(|o| o.id == c.id) {
            out.push(c);
        }
    }
    out
}

/// Nothing, when TMDB has no such title.
fn there<T>(answer: Result<T, Failure>) -> Result<Option<T>, Failure> {
    match answer {
        Err(Failure::NotFound) => Ok(None),
        other => other.map(Some),
    }
}

fn one(title: Option<Candidate>) -> Found {
    let results: Vec<Candidate> = title.into_iter().collect();
    Found { page: Page { page: 1, pages: 1, total: results.len() as u32, results }, ..Default::default() }
}

/// Searches for what was typed. `year`: only titles from it, unless there are none.
pub fn search(tmdb: &Tmdb, kind: Kind, query: &str, year: Option<u16>, page: u32) -> Result<Found, Failure> {
    let other = if kind == Kind::Movie { Kind::Show } else { Kind::Movie };
    match read(query) {
        Typed::Imdb(id) => {
            if let Some(c) = there(tmdb.find_imdb(&id, kind))?.flatten() {
                return Ok(one(Some(c)));
            }
            let other_kind = there(tmdb.find_imdb(&id, other))?.flatten().is_some();
            Ok(Found { other_kind, ..one(None) })
        }
        Typed::Tmdb(Some(k), _) if k != kind => Ok(Found { other_kind: true, ..one(None) }),
        Typed::Tmdb(_, id) => {
            let found = there(tmdb.title(kind, id))?;
            Ok(one(found.map(|t| Candidate {
                id: t.id,
                title: t.title,
                original_title: t.original_title.unwrap_or_default(),
                year: t.year,
                overview: t.overview.unwrap_or_default(),
                poster_path: t.poster_path,
                popularity: 0.0,
            })))
        }
        Typed::Name { whole, name, year: typed } => {
            if let Some(y) = year {
                let found = tmdb.search_page(kind, &name, Some(y), page, true)?;
                if found.total > 0 {
                    return Ok(Found { page: found, ..Default::default() });
                }
                return Ok(Found { page: tmdb.search_page(kind, &name, None, page, true)?, any_year: true, ..Default::default() });
            }
            let mut found = tmdb.search_page(kind, &name, None, page, true)?;
            // A year typed beside the name puts that year's titles first; but a year can be the name's own
            // ("Blade Runner 2049"), so the whole of it is looked for too.
            if let (Some(y), 1) = (typed, page) {
                let own_name = tmdb.search_page(kind, &whole, None, 1, true)?.results;
                let that_year = tmdb.search_page(kind, &name, Some(y), 1, true)?.results;
                found.results = together(vec![own_name, that_year, std::mem::take(&mut found.results)]);
                found.total = found.total.max(found.results.len() as u32);
            }
            Ok(Found { page: found, ..Default::default() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::{fake::Fake, Http};

    #[test]
    fn what_was_typed_is_read() {
        let name = |name: &str, year: Option<u16>, whole: &str| Typed::Name { whole: whole.into(), name: name.into(), year };
        assert_eq!(read("  Wild   Orchid 1992 "), name("Wild Orchid", Some(1992), "Wild Orchid 1992"));
        assert_eq!(read("Cheeky (2000)"), name("Cheeky", Some(2000), "Cheeky (2000)"));
        assert_eq!(read("1992 - Wild Orchid"), name("Wild Orchid", Some(1992), "1992 - Wild Orchid"));
        assert_eq!(read("1917"), name("1917", None, "1917"));
        assert_eq!(read("2012 (2009)"), name("2012", Some(2009), "2012 (2009)"));
        assert_eq!(read("Heat"), name("Heat", None, "Heat"));
        assert_eq!(read("tt0078767"), Typed::Imdb("tt0078767".into()));
        assert_eq!(read("https://www.imdb.com/title/tt0078767/?ref_=fn_al_tt_1"), Typed::Imdb("tt0078767".into()));
        assert_eq!(read("https://www.themoviedb.org/movie/11449-the-amityville-horror"), Typed::Tmdb(Some(Kind::Movie), 11449));
        assert_eq!(read("themoviedb.org/tv/70523"), Typed::Tmdb(Some(Kind::Show), 70523));
        assert_eq!(read("tmdb: 603"), Typed::Tmdb(None, 603));
    }

    #[test]
    fn a_search_takes_years_addresses_and_pages() {
        let list = |items: &str, pages: u32, total: u32| format!(r#"{{"results":[{items}],"total_pages":{pages},"total_results":{total}}}"#).into_bytes();
        let film = |id: u64, title: &str, year: u16| format!(r#"{{"id":{id},"title":"{title}","release_date":"{year}-01-01"}}"#);
        let q = |query: &str, rest: &str, page: u32| format!("/search/movie?query={query}&language=en-US&include_adult=true&page={page}{rest}&api_key=k");
        let fake = Fake::start(vec![]);
        fake.set(&q("Heat", "", 1), 200, list(&[film(1, "Heat", 1986), film(2, "Heat", 1995)].join(","), 3, 45));
        fake.set(&q("Heat", "", 2), 200, list(&film(3, "Heat Wave", 2009), 3, 45));
        fake.set(&q("Heat", "&year=1995", 1), 200, list(&film(2, "Heat", 1995), 1, 1));
        fake.set(&q("Heat+1995", "", 1), 200, list("", 1, 0));
        fake.set(&q("Heat", "&year=1950", 1), 200, list("", 1, 0));
        fake.set("/movie/949", 200, film(949, "Heat", 1995).into_bytes());
        fake.set("/find/tt0113277", 200, format!(r#"{{"movie_results":[{}],"tv_results":[]}}"#, film(949, "Heat", 1995)).into_bytes());
        let http = Http::new();
        let tmdb = Tmdb { http: &http, base: fake.url.clone(), images: String::new(), key: "k".into(), language: "en-US".into() };
        let ids = |f: &Found| f.page.results.iter().map(|c| c.id).collect::<Vec<_>>();

        let all = search(&tmdb, Kind::Movie, "Heat", None, 1).unwrap();
        assert_eq!((ids(&all), all.page.pages, all.page.total), (vec![1, 2], 3, 45));
        assert_eq!(ids(&search(&tmdb, Kind::Movie, "Heat", None, 2).unwrap()), [3]);
        // A year beside the name puts that year first, and hides nothing
        assert_eq!(ids(&search(&tmdb, Kind::Movie, "Heat 1995", None, 1).unwrap()), [2, 1]);
        // The year field keeps only that year; with nothing from it, every year, and says so
        assert_eq!(ids(&search(&tmdb, Kind::Movie, "Heat", Some(1995), 1).unwrap()), [2]);
        let any = search(&tmdb, Kind::Movie, "Heat", Some(1950), 1).unwrap();
        assert_eq!((ids(&any), any.any_year), (vec![1, 2], true));
        // Addresses and numbers
        assert_eq!(ids(&search(&tmdb, Kind::Movie, "https://www.imdb.com/title/tt0113277/", None, 1).unwrap()), [949]);
        assert_eq!(ids(&search(&tmdb, Kind::Movie, "https://www.themoviedb.org/movie/949-heat", None, 1).unwrap()), [949]);
        assert!(search(&tmdb, Kind::Show, "tt0113277", None, 1).unwrap().other_kind, "an IMDb number that is a film's");
        assert!(search(&tmdb, Kind::Show, "themoviedb.org/movie/949", None, 1).unwrap().other_kind);
        let none = search(&tmdb, Kind::Movie, "tmdb:1", None, 1).unwrap();
        assert_eq!((ids(&none), none.other_kind), (vec![], false));
    }
}
