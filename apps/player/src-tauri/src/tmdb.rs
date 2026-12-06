//! TMDB (The Movie Database) and OMDb, asked the way their documentation says (read 2026-11-27):
//! `api.themoviedb.org/3` with a v3 key as `api_key` or a v4 read token as a Bearer header; pictures from
//! `image.tmdb.org/t/p/<size><path>`; OMDb's `?i=<imdb id>&apikey=` for the IMDb rating.
//!
//! This file only asks and reads answers. Which title a file is, and what is kept of the answer, is `lookup.rs`.
//! TMDB's terms ask for their logo and a line that says TMDB has not endorsed, certified or otherwise approved the
//! app: both are in About (shell/AboutView.tsx).

use crate::online::{Failure, Http};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::Cell;
use std::time::{Duration, Instant};

pub const POSTER: &str = "w780";
pub const BACKDROP: &str = "w1280";
pub const STILL: &str = "w780";
/// The largest size short of the original that TMDB lists for an episode's picture.
pub const STILL_LISTED: &str = "w300";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Show,
}

/// One answer of a search.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: u64,
    pub title: String,
    pub original_title: String,
    pub year: Option<u16>,
    pub overview: String,
    pub poster_path: Option<String>,
    pub popularity: f64,
}

/// A page of a search's answers.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub results: Vec<Candidate>,
    pub page: u32,
    pub pages: u32,
    pub total: u32,
}

/// Someone who plays in a title, or made it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Person {
    pub id: u64,
    pub name: String,
    /// The character, or the job ("Director").
    pub role: Option<String>,
    pub photo: Option<String>,
}

/// A picture TMDB has of a title.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Art {
    pub path: String,
    /// Two letters; nothing for a picture with no words on it.
    pub lang: Option<String>,
    pub width: u32,
    pub height: u32,
    pub votes: f64,
}

/// A season as its series lists it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Season {
    pub number: u32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub poster_path: Option<String>,
    pub air_date: Option<String>,
    pub episodes: u32,
}

/// A film or a series as TMDB describes it, trimmed to what the app uses: this is what is kept (`tmdb_docs`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Title {
    pub id: u64,
    pub title: String,
    pub original_title: Option<String>,
    pub original_language: Option<String>,
    /// TMDB's own "adult" mark.
    pub adult: bool,
    pub year: Option<u16>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub runtime_min: Option<u32>,
    pub genres: Vec<String>,
    /// The same genres by number: they don't change with the language.
    pub genre_ids: Vec<u64>,
    /// TMDB's own score, 0 to 10; nothing when nobody voted.
    pub rating: Option<f64>,
    pub imdb_id: Option<String>,
    /// The age rating where the language is spoken, or else in the United States ("PG-13").
    pub certification: Option<String>,
    /// "Ended", "Returning Series", "Released"…
    pub status: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    /// The collection a film is part of, by number and name.
    pub collection: Option<(u64, String)>,
    pub studios: Vec<String>,
    pub cast: Vec<Person>,
    pub crew: Vec<Person>,
    pub posters: Vec<Art>,
    pub backdrops: Vec<Art>,
    pub logos: Vec<Art>,
    /// Its names in other places, to match a file by.
    pub also_called: Vec<String>,
    /// Titles like it, by number.
    pub similar: Vec<u64>,
    pub seasons: Vec<Season>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Episode {
    pub season: u32,
    pub number: u32,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub still_path: Option<String>,
    pub runtime_min: Option<u32>,
    pub air_date: Option<String>,
    pub rating: Option<f64>,
    /// Who is in this episode and not in every one, and who directed and wrote it. A season kept before these were
    /// read has neither in its JSON (`look::episode` asks for it again then).
    pub guests: Vec<Person>,
    pub crew: Vec<Person>,
}

/// How many of each are kept of an answer.
const GUESTS: usize = 12;
const EPISODE_JOBS: [&str; 4] = ["Director", "Writer", "Teleplay", "Story"];
const CAST: usize = 24;
const CREW: usize = 12;
const ARTS: usize = 24;
const NAMES: usize = 60;
/// The jobs worth naming, in this order.
const JOBS: [&str; 7] = ["Director", "Creator", "Screenplay", "Writer", "Novel", "Original Music Composer", "Director of Photography"];

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// "1999-03-31" → 1999.
fn year_of(v: &Value, key: &str) -> Option<u16> {
    v.get(key)?.as_str()?.get(..4)?.parse().ok().filter(|y| *y > 1800)
}

fn candidate(v: &Value, kind: Kind) -> Option<Candidate> {
    let (title, original, date) = match kind {
        Kind::Movie => ("title", "original_title", "release_date"),
        Kind::Show => ("name", "original_name", "first_air_date"),
    };
    Some(Candidate {
        id: v.get("id")?.as_u64()?,
        title: text(v, title)?,
        original_title: text(v, original).unwrap_or_default(),
        year: year_of(v, date),
        overview: text(v, "overview").unwrap_or_default(),
        poster_path: text(v, "poster_path"),
        popularity: v.get("popularity").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

fn title_of(v: &Value, kind: Kind, language: &str) -> Option<Title> {
    let c = candidate(v, kind)?;
    let votes = v.get("vote_count").and_then(Value::as_u64).unwrap_or(0);
    let runtime = match kind {
        Kind::Movie => v.get("runtime").and_then(Value::as_u64),
        // A series gives its episodes' usual lengths
        Kind::Show => v.get("episode_run_time").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_u64),
    };
    let original_language = text(v, "original_language");
    let (own, english) = (language.get(..2).unwrap_or("en"), translation(v, "en"));
    let words = |key: &str| translation(v, own).and_then(|t| text(t, key));
    // TMDB answers with the original title where the language asked has none: English reads better than that.
    let untitled = own != "en" && original_language.as_deref() != Some(own) && words(if kind == Kind::Movie { "title" } else { "name" }).is_none();
    let in_english = |key: &str| english.and_then(|t| text(t, key));
    let title = if untitled { in_english(if kind == Kind::Movie { "title" } else { "name" }).unwrap_or(c.title) } else { c.title };
    let original = original_language.as_deref().and_then(|l| translation(v, l));
    let filled = |asked: Option<String>, key: &str| asked.filter(|o| !o.is_empty()).or_else(|| in_english(key)).or_else(|| original.and_then(|t| text(t, key)));
    let (cast, crew) = people(v, kind);
    Some(Title {
        id: c.id,
        original_title: Some(c.original_title).filter(|o| !o.is_empty() && *o != title),
        title,
        year: c.year,
        overview: filled(Some(c.overview), "overview"),
        tagline: filled(text(v, "tagline"), "tagline"),
        runtime_min: runtime.map(|r| r as u32).filter(|r| *r > 0),
        genres: list(v, "genres").filter_map(|x| text(x, "name")).collect(),
        genre_ids: list(v, "genres").filter_map(|x| x.get("id")?.as_u64()).collect(),
        rating: v.get("vote_average").and_then(Value::as_f64).filter(|r| votes > 0 && *r > 0.0),
        // A film has it on itself; a series under `external_ids` (asked for with `append_to_response`)
        imdb_id: text(v, "imdb_id").or_else(|| v.get("external_ids").and_then(|e| text(e, "imdb_id"))).filter(|id| id.starts_with("tt")),
        certification: certification(v, kind, language.get(3..).unwrap_or("US")),
        adult: v.get("adult").and_then(Value::as_bool).unwrap_or(false),
        status: text(v, "status"),
        poster_path: c.poster_path,
        backdrop_path: text(v, "backdrop_path"),
        collection: v.get("belongs_to_collection").and_then(|b| Some((b.get("id")?.as_u64()?, text(b, "name")?))),
        studios: list(v, if kind == Kind::Movie { "production_companies" } else { "networks" }).filter_map(|s| text(s, "name")).take(4).collect(),
        cast,
        crew,
        posters: arts(v, "posters"),
        backdrops: arts(v, "backdrops"),
        logos: arts(v, "logos"),
        also_called: also_called(v),
        similar: v.get("recommendations").map(|r| list(r, "results").filter_map(|x| x.get("id")?.as_u64()).take(30).collect()).unwrap_or_default(),
        seasons: list(v, "seasons")
            .filter_map(|s| {
                Some(Season {
                    number: s.get("season_number")?.as_u64()? as u32,
                    name: text(s, "name"),
                    overview: text(s, "overview"),
                    poster_path: text(s, "poster_path"),
                    air_date: text(s, "air_date"),
                    episodes: s.get("episode_count").and_then(Value::as_u64).unwrap_or(0) as u32,
                })
            })
            .collect(),
        original_language,
    })
}

/// The items of a list, or none.
fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or_default().iter()
}

/// What a title is called and says in a language (two letters), where someone wrote it.
fn translation<'a>(v: &'a Value, language: &str) -> Option<&'a Value> {
    list(v.get("translations")?, "translations").find(|t| t.get("iso_639_1").and_then(Value::as_str) == Some(language))?.get("data")
}

/// The age rating in a country, or in the United States, or the first there is.
/// A number as IMDb gives its titles: "tt" and digits, nothing else (it goes into an address).
pub fn is_imdb_id(id: &str) -> bool {
    id.strip_prefix("tt").is_some_and(|d| (5..=10).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

fn certification(v: &Value, kind: Kind, country: &str) -> Option<String> {
    let all: Vec<(String, String)> = match kind {
        Kind::Movie => list(v.get("release_dates")?, "results")
            .filter_map(|r| Some((text(r, "iso_3166_1")?, list(r, "release_dates").find_map(|d| text(d, "certification"))?)))
            .collect(),
        Kind::Show => list(v.get("content_ratings")?, "results").filter_map(|r| Some((text(r, "iso_3166_1")?, text(r, "rating")?))).collect(),
    };
    [country, "US"].iter().find_map(|c| all.iter().find(|(where_, _)| where_ == c)).or(all.first()).map(|(_, rating)| rating.clone())
}

/// Who plays in it, in the order TMDB bills them, and who made it.
fn people(v: &Value, kind: Kind) -> (Vec<Person>, Vec<Person>) {
    let Some(credits) = v.get(if kind == Kind::Movie { "credits" } else { "aggregate_credits" }) else { return Default::default() };
    let person = |p: &Value, role: Option<String>| Some(Person { id: p.get("id")?.as_u64()?, name: text(p, "name")?, role, photo: text(p, "profile_path") });
    // A series lists every role someone had, the longest first.
    let role = |p: &Value| text(p, "character").or_else(|| list(p, "roles").find_map(|r| text(r, "character")));
    let cast = list(credits, "cast").filter_map(|p| person(p, role(p))).take(CAST).collect();
    let mut crew: Vec<Person> = list(v, "created_by").filter_map(|p| person(p, Some("Creator".into()))).collect();
    for p in list(credits, "crew") {
        let jobs: Vec<String> = text(p, "job").into_iter().chain(list(p, "jobs").filter_map(|j| text(j, "job"))).collect();
        crew.extend(jobs.into_iter().filter(|j| JOBS.contains(&j.as_str())).filter_map(|j| person(p, Some(j))));
    }
    let rank = |p: &Person| JOBS.iter().position(|j| p.role.as_deref() == Some(j)).unwrap_or(JOBS.len());
    // A series has a director per episode: they are not the title's.
    crew.retain(|p| kind == Kind::Movie || p.role.as_deref() != Some("Director"));
    crew.sort_by_key(rank);
    crew.truncate(CREW);
    (cast, crew)
}

fn arts(v: &Value, key: &str) -> Vec<Art> {
    let Some(images) = v.get("images") else { return vec![] };
    let size = |a: &Value, key: &str| a.get(key).and_then(Value::as_u64).unwrap_or(0) as u32;
    list(images, key)
        .filter_map(|a| {
            Some(Art {
                path: text(a, "file_path")?,
                lang: text(a, "iso_639_1"),
                width: size(a, "width"),
                height: size(a, "height"),
                votes: a.get("vote_average").and_then(Value::as_f64).unwrap_or(0.0),
            })
        })
        .take(ARTS)
        .collect()
}

/// Every other name a title goes by: what TMDB lists as alternatives, and its name in each language.
fn also_called(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let alternatives = v.get("alternative_titles").into_iter().flat_map(|a| list(a, "titles").chain(list(a, "results"))).filter_map(|t| text(t, "title"));
    let translated = v.get("translations").into_iter().flat_map(|t| list(t, "translations")).filter_map(|t| t.get("data")).filter_map(|d| text(d, "title").or_else(|| text(d, "name")));
    for name in alternatives.chain(translated) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out.truncate(NAMES);
    out
}

fn episode(e: &Value, season: u32) -> Option<Episode> {
    let votes = e.get("vote_count").and_then(Value::as_u64).unwrap_or(0);
    let person = |p: &Value, role: Option<String>| Some(Person { id: p.get("id")?.as_u64()?, name: text(p, "name")?, role, photo: text(p, "profile_path") });
    let mut crew: Vec<Person> = list(e, "crew").filter_map(|p| person(p, text(p, "job").filter(|j| EPISODE_JOBS.contains(&j.as_str()))).filter(|p| p.role.is_some())).collect();
    crew.sort_by_key(|p| EPISODE_JOBS.iter().position(|j| p.role.as_deref() == Some(j)));
    crew.truncate(GUESTS / 2);
    Some(Episode {
        guests: list(e, "guest_stars").filter_map(|p| person(p, text(p, "character"))).take(GUESTS).collect(),
        crew,
        season,
        number: e.get("episode_number")?.as_u64()? as u32,
        name: text(e, "name"),
        overview: text(e, "overview"),
        still_path: text(e, "still_path"),
        runtime_min: e.get("runtime").and_then(Value::as_u64).map(|r| r as u32).filter(|r| *r > 0),
        air_date: text(e, "air_date"),
        rating: e.get("vote_average").and_then(Value::as_f64).filter(|r| votes > 0 && *r > 0.0),
    })
}

/// Names compared the way file names need: case, accents and punctuation aside, "&" as "and".
pub fn same_name(a: &str, b: &str) -> bool {
    let key = crate::parse::series_key;
    !a.trim().is_empty() && key(a) == key(b)
}

/// Whether a title is what a file's name says. A film's sequel number is part of its name; a series' season is not.
pub fn same_title(kind: Kind, a: &str, b: &str) -> bool {
    match kind {
        Kind::Movie => !a.trim().is_empty() && crate::parse::name_key(a) == crate::parse::name_key(b),
        Kind::Show => same_name(a, b),
    }
}

/// TMDB, asked with one key in one language.
pub struct Tmdb<'a> {
    pub http: &'a Http,
    pub base: String,
    pub images: String,
    pub key: String,
    pub language: String,
}

impl<'a> Tmdb<'a> {
    pub fn new(http: &'a Http, key: String, language: String) -> Tmdb<'a> {
        Tmdb {
            http,
            base: crate::online::base("TMDB", "https://api.themoviedb.org/3"),
            images: crate::online::base("TMDB_IMAGES", "https://image.tmdb.org/t/p"),
            key,
            language,
        }
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Failure> {
        let url = format!("{}{path}", self.base);
        let mut q: Vec<(&str, &str)> = query.to_vec();
        // A v4 read token is long and has dots (a JWT); a v3 key is 32 letters and digits.
        if self.key.len() > 60 && self.key.contains('.') {
            self.http.json(&url, &q, Some(&self.key))
        } else {
            q.push(("api_key", &self.key));
            self.http.json(&url, &q, None)
        }
    }

    /// Whether the key is accepted.
    pub fn check(&self) -> Result<(), Failure> {
        self.get("/configuration", &[]).map(|_| ())
    }

    pub fn search(&self, kind: Kind, title: &str, year: Option<u16>) -> Result<Vec<Candidate>, Failure> {
        self.search_page(kind, title, year, 1, false).map(|p| p.results)
    }

    /// One page of a search's answers (TMDB gives twenty at a time). `adult`: also titles TMDB marks as adult, which
    /// only a search the person types asks for (their choice, 2026-11-30): a lookup by itself never does.
    pub fn search_page(&self, kind: Kind, title: &str, year: Option<u16>, page: u32, adult: bool) -> Result<Page, Failure> {
        let (path, year_key) = match kind {
            Kind::Movie => ("/search/movie", "year"),
            Kind::Show => ("/search/tv", "first_air_date_year"),
        };
        let (year, page_text) = (year.map(|y| y.to_string()), page.to_string());
        let mut query = vec![("query", title), ("language", self.language.as_str()), ("include_adult", if adult { "true" } else { "false" }), ("page", page_text.as_str())];
        if let Some(y) = &year {
            query.push((year_key, y));
        }
        let answer = self.get(path, &query)?;
        let count = |key: &str| answer.get(key).and_then(Value::as_u64).unwrap_or(0) as u32;
        let results: Vec<Candidate> = answer.get("results").and_then(Value::as_array).map(|r| r.iter().filter_map(|v| candidate(v, kind)).collect()).unwrap_or_default();
        Ok(Page { page, pages: count("total_pages").max(1), total: count("total_results").max(results.len() as u32), results })
    }

    /// The film or series an IMDb id ("tt0133093") belongs to.
    pub fn find_imdb(&self, imdb_id: &str, kind: Kind) -> Result<Option<Candidate>, Failure> {
        let answer = self.get(&format!("/find/{imdb_id}"), &[("external_source", "imdb_id"), ("language", self.language.as_str())])?;
        let list = if kind == Kind::Movie { "movie_results" } else { "tv_results" };
        Ok(answer.get(list).and_then(Value::as_array).and_then(|r| r.first()).and_then(|v| candidate(v, kind)))
    }

    pub fn title(&self, kind: Kind, id: u64) -> Result<Title, Failure> {
        // One question for everything (their limit is twenty parts). Pictures with words on them: in the language asked
        // and in English, besides those with none; a title's own poster falls back by itself.
        let (path, parts) = match kind {
            Kind::Movie => (format!("/movie/{id}"), "credits,release_dates,images,translations,external_ids,alternative_titles,recommendations"),
            Kind::Show => (format!("/tv/{id}"), "aggregate_credits,content_ratings,images,translations,external_ids,alternative_titles,recommendations"),
        };
        let own = self.two_letters();
        let images = if own == "en" { "en,null".to_string() } else { format!("{own},en,null") };
        let answer = self.get(&path, &[("language", self.language.as_str()), ("append_to_response", parts), ("include_image_language", &images)])?;
        title_of(&answer, kind, &self.language).ok_or(Failure::Other("the answer could not be read".into()))
    }

    fn two_letters(&self) -> &str {
        self.language.get(..2).unwrap_or("en")
    }

    /// A season's episodes; a season TMDB doesn't list has none. What has no words in the language asked has them in
    /// English.
    pub fn season(&self, show: u64, season: u32) -> Result<Vec<Episode>, Failure> {
        let mut asked = self.season_in(show, season, &self.language)?;
        if self.two_letters() != "en" && asked.iter().any(|e| e.overview.is_none()) {
            let english = self.season_in(show, season, "en-US")?;
            for e in asked.iter_mut() {
                let Some(other) = english.iter().find(|o| o.number == e.number) else { continue };
                // Where an episode has no words, its name is only "Episode 5" in that language.
                if e.overview.is_none() {
                    e.name = other.name.clone().or(e.name.take());
                    e.overview = other.overview.clone();
                }
            }
        }
        Ok(asked)
    }

    fn season_in(&self, show: u64, season: u32, language: &str) -> Result<Vec<Episode>, Failure> {
        let answer = match self.get(&format!("/tv/{show}/season/{season}"), &[("language", language)]) {
            Err(Failure::NotFound) => return Ok(vec![]),
            other => other?,
        };
        Ok(list(&answer, "episodes").filter_map(|e| episode(e, season)).collect())
    }

    /// A show's episodes in their absolute order, where TMDB has one (its episode groups, type 2).
    pub fn absolute_order(&self, show: u64) -> Result<Vec<Episode>, Failure> {
        let groups = match self.get(&format!("/tv/{show}/episode_groups"), &[]) {
            Err(Failure::NotFound) => return Ok(vec![]),
            other => other?,
        };
        let id = list(&groups, "results")
            .filter(|g| g.get("type").and_then(Value::as_u64) == Some(2))
            .max_by_key(|g| g.get("episode_count").and_then(Value::as_u64).unwrap_or(0))
            .and_then(|g| text(g, "id"));
        // The id goes into an address: TMDB's are letters and digits only.
        let Some(id) = id.filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric())) else { return Ok(vec![]) };
        let answer = self.get(&format!("/tv/episode_group/{id}"), &[("language", self.language.as_str())])?;
        let order = |v: &Value| v.get("order").and_then(Value::as_u64).unwrap_or(0);
        let mut groups: Vec<&Value> = list(&answer, "groups").collect();
        groups.sort_by_key(|g| order(g));
        let mut out = vec![];
        for g in groups {
            let mut episodes: Vec<&Value> = list(g, "episodes").collect();
            episodes.sort_by_key(|e| order(e));
            // Specials have their own season: they are not counted.
            out.extend(episodes.into_iter().filter_map(|e| episode(e, e.get("season_number")?.as_u64()? as u32)).filter(|e| e.season > 0));
        }
        Ok(out)
    }

    /// A title's number at IMDb ("tt0133093"), when TMDB knows one.
    pub fn imdb_id(&self, kind: Kind, id: u64) -> Result<Option<String>, Failure> {
        let word = if kind == Kind::Movie { "movie" } else { "tv" };
        let answer = self.get(&format!("/{word}/{id}/external_ids"), &[])?;
        Ok(text(&answer, "imdb_id").filter(|i| is_imdb_id(i)))
    }

    /// Someone, with everything they did.
    pub fn person(&self, id: u64, language: &str) -> Result<Value, Failure> {
        self.get(&format!("/person/{id}"), &[("language", language), ("append_to_response", "combined_credits")])
    }

    /// A picture's bytes, at one of TMDB's sizes (`POSTER`, `BACKDROP`, `STILL`).
    pub fn picture(&self, path: &str, size: &str) -> Result<Vec<u8>, Failure> {
        self.http.bytes(&format!("{}/{size}{path}", self.images))
    }
}

/// After OMDb said that a day's lookups are used up, how long it is left alone.
const OMDB_REST: Duration = Duration::from_secs(3600);

/// OMDb, asked with one key.
pub struct Omdb {
    pub base: String,
    pub key: String,
    /// When it said that the day's lookups are used up.
    spent: Cell<Option<Instant>>,
}

impl Omdb {
    pub fn new(key: String) -> Omdb {
        Omdb::at(crate::online::base("OMDB", "https://www.omdbapi.com"), key)
    }

    pub fn at(base: String, key: String) -> Omdb {
        Omdb { base, key, spent: Cell::new(None) }
    }

    /// The IMDb rating of a title; nothing when OMDb has none for it.
    pub fn rating(&self, http: &Http, imdb_id: &str) -> Result<Option<f64>, Failure> {
        if self.spent.get().is_some_and(|at| at.elapsed() < OMDB_REST) {
            return Err(Failure::Limit);
        }
        let answer = http.json(&format!("{}/", self.base), &[("i", imdb_id), ("apikey", &self.key)], None).and_then(|answer| {
            if answer.get("Response").and_then(Value::as_str) != Some("False") {
                return Ok(answer.get("imdbRating").and_then(Value::as_str).and_then(|r| r.parse::<f64>().ok()).filter(|r| *r > 0.0));
            }
            // "Invalid API key!" can come as an answer, not as a status
            let why = answer.get("Error").and_then(Value::as_str).unwrap_or_default().to_lowercase();
            match why {
                w if w.contains("limit") => Err(Failure::Limit),
                w if w.contains("key") => Err(Failure::Unauthorized),
                _ => Ok(None),
            }
        });
        if answer == Err(Failure::Limit) {
            self.spent.set(Some(Instant::now()));
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::fake::Fake;

    fn tmdb<'a>(http: &'a Http, fake: &Fake, key: &str) -> Tmdb<'a> {
        Tmdb { http, base: fake.url.clone(), images: format!("{}/img", fake.url), key: key.into(), language: "en-US".into() }
    }

    const SEARCH: &str = r#"{"results":[
        {"id":603,"title":"The Matrix","original_title":"The Matrix","release_date":"1999-03-31","overview":"A hacker.","poster_path":"/m.jpg","popularity":90.5},
        {"id":604,"title":"The Matrix Reloaded","original_title":"The Matrix Reloaded","release_date":"2003-05-15","overview":"","poster_path":null,"popularity":60.0},
        {"id":9,"title":"Matrix","original_title":"Matrix","release_date":"1993-01-01","overview":"","popularity":2.0},
        {"id":10,"title":"The Matrix","original_title":"The Matrix","release_date":"2031-01-01","overview":"A remake.","popularity":99.0}]}"#;

    #[test]
    fn a_search_is_asked_and_read_as_documented() {
        let fake = Fake::start(vec![("/search/movie", 200, SEARCH.as_bytes().to_vec())]);
        let http = Http::new();
        let found = tmdb(&http, &fake, "abc123").search(Kind::Movie, "The Matrix", Some(1999)).unwrap();
        assert_eq!(found.len(), 4);
        assert_eq!((found[0].id, found[0].title.as_str(), found[0].year, found[0].poster_path.as_deref()), (603, "The Matrix", Some(1999), Some("/m.jpg")));
        let asked = fake.asked().pop().unwrap();
        for part in ["query=The+Matrix", "year=1999", "language=en-US", "include_adult=false", "api_key=abc123"] {
            assert!(asked.contains(part) || asked.contains(&part.replace('+', "%20")), "{part} in {asked}");
        }
        // A v4 token goes in a header, and not in the address
        let token = format!("{}.{}.{}", "a".repeat(30), "b".repeat(30), "c".repeat(30));
        tmdb(&http, &fake, &token).search(Kind::Movie, "The Matrix", None).unwrap();
        let asked = fake.asked().pop().unwrap();
        assert!(asked.contains(&format!("Bearer {token}")) && !asked.contains("api_key"), "{asked}");
    }

    #[test]
    fn a_film_a_series_and_a_season_are_read() {
        let fake = Fake::start(vec![
            ("/movie/603", 200, br#"{"id":603,"title":"Matrix","original_title":"The Matrix","release_date":"1999-03-31","overview":"A hacker.","runtime":136,
                "genres":[{"id":28,"name":"Action"},{"id":878,"name":"Science Fiction"}],"vote_average":8.2,"vote_count":25000,"imdb_id":"tt0133093","poster_path":"/m.jpg","backdrop_path":"/b.jpg"}"#.to_vec()),
            ("/tv/70523", 200, br#"{"id":70523,"name":"Dark","original_name":"Dark","first_air_date":"2017-12-01","overview":"","episode_run_time":[60],
                "genres":[{"id":80,"name":"Crime"}],"vote_average":0.0,"vote_count":0,"external_ids":{"imdb_id":"tt5753856"},"poster_path":"/d.jpg","backdrop_path":null}"#.to_vec()),
            ("/tv/70523/season/1", 200, br#"{"episodes":[{"episode_number":1,"name":"Secrets","overview":"A boy.","still_path":"/s1.jpg","runtime":51,
                "guest_stars":[{"id":31,"name":"A Guest","character":"The stranger","profile_path":"/g.jpg"},{"id":32,"name":"Another","character":""},{"name":"Nobody"}],
                "crew":[{"id":41,"name":"A Writer","job":"Writer"},{"id":42,"name":"A Grip","job":"Grip"},{"id":43,"name":"B. Odar","job":"Director"}]},{"episode_number":2,"name":"","overview":"","still_path":null,"runtime":null}]}"#.to_vec()),
            ("/find/tt0133093", 200, br#"{"movie_results":[{"id":603,"title":"The Matrix","release_date":"1999-03-31"}],"tv_results":[]}"#.to_vec()),
            ("/img/w780/m.jpg", 200, b"JPEG".to_vec()),
            ("/configuration", 401, b"{}".to_vec()),
        ]);
        let http = Http::new();
        let t = tmdb(&http, &fake, "k");
        let film = t.title(Kind::Movie, 603).unwrap();
        assert_eq!((film.title.as_str(), film.original_title.as_deref(), film.year, film.runtime_min), ("Matrix", Some("The Matrix"), Some(1999), Some(136)));
        assert_eq!((film.genres.join(", ").as_str(), film.rating, film.imdb_id.as_deref()), ("Action, Science Fiction", Some(8.2), Some("tt0133093")));
        assert_eq!((film.poster_path.as_deref(), film.backdrop_path.as_deref()), (Some("/m.jpg"), Some("/b.jpg")));
        let show = t.title(Kind::Show, 70523).unwrap();
        assert_eq!((show.title.as_str(), show.year, show.runtime_min, show.rating, show.imdb_id.as_deref()), ("Dark", Some(2017), Some(60), None, Some("tt5753856")));
        assert_eq!((show.original_title, show.overview, show.backdrop_path), (None, None, None));
        assert!(fake.asked().iter().any(|a| a.contains("/tv/70523?") && a.contains("append_to_response=aggregate_credits") && a.contains("external_ids")));
        // Asked for again and again it is the same: what is kept reads back whole
        assert_eq!(serde_json::from_str::<Title>(&serde_json::to_string(&film).unwrap()).unwrap(), film);
        let season = t.season(70523, 1).unwrap();
        assert_eq!(season.len(), 2);
        assert_eq!((season[0].number, season[0].name.as_deref(), season[0].still_path.as_deref(), season[0].runtime_min), (1, Some("Secrets"), Some("/s1.jpg"), Some(51)));
        assert_eq!((season[1].name.clone(), season[1].still_path.clone()), (None, None));
        // Who is in an episode, and who directed and wrote it: the director first, no other jobs
        let guests: Vec<(u64, &str, Option<&str>, Option<&str>)> = season[0].guests.iter().map(|p| (p.id, p.name.as_str(), p.role.as_deref(), p.photo.as_deref())).collect();
        assert_eq!(guests, [(31, "A Guest", Some("The stranger"), Some("/g.jpg")), (32, "Another", None, None)]);
        assert_eq!(season[0].crew.iter().map(|p| (p.name.as_str(), p.role.as_deref())).collect::<Vec<_>>(), [("B. Odar", Some("Director")), ("A Writer", Some("Writer"))]);
        assert!(season[1].guests.is_empty() && serde_json::to_string(&season[1]).unwrap().contains("\"guests\":[]"), "kept even when nobody was in it");
        assert_eq!(t.season(70523, 9).unwrap(), vec![], "a season TMDB doesn't list has no episodes");
        assert_eq!(t.find_imdb("tt0133093", Kind::Movie).unwrap().map(|c| c.id), Some(603));
        assert_eq!(t.find_imdb("tt0133093", Kind::Show).unwrap(), None);
        assert_eq!(t.picture("/m.jpg", POSTER).unwrap(), b"JPEG");
        assert_eq!(t.check(), Err(Failure::Unauthorized));
    }

    #[test]
    fn an_imdb_rating_is_read_from_omdb() {
        let fake = Fake::start(vec![
            ("/?i=tt0133093&apikey=k", 200, br#"{"Title":"The Matrix","imdbRating":"8.7","imdbVotes":"2,000,000","Response":"True"}"#.to_vec()),
            ("/?i=tt0000001&apikey=k", 200, br#"{"Response":"False","Error":"Incorrect IMDb ID."}"#.to_vec()),
            ("/?i=tt0000002&apikey=k", 200, br#"{"Title":"New","imdbRating":"N/A","Response":"True"}"#.to_vec()),
            ("/?i=tt0133093&apikey=bad", 200, br#"{"Response":"False","Error":"Invalid API key!"}"#.to_vec()),
        ]);
        let http = Http::new();
        let omdb = Omdb::at(fake.url.clone(), "k".into());
        assert_eq!(omdb.rating(&http, "tt0133093"), Ok(Some(8.7)));
        assert_eq!(omdb.rating(&http, "tt0000001"), Ok(None));
        assert_eq!(omdb.rating(&http, "tt0000002"), Ok(None));
        assert_eq!(Omdb::at(fake.url.clone(), "bad".into()).rating(&http, "tt0133093"), Err(Failure::Unauthorized));
        // The day's lookups are used up: OMDb is left alone for a while
        fake.set("/?i=tt0000002&apikey=k", 401, br#"{"Response":"False","Error":"Request limit reached!"}"#.to_vec());
        assert_eq!(omdb.rating(&http, "tt0000002"), Err(Failure::Limit));
        let asked = fake.asked().len();
        assert_eq!(omdb.rating(&http, "tt0133093"), Err(Failure::Limit));
        assert_eq!(fake.asked().len(), asked);
    }

    #[test]
    fn everything_a_title_page_shows_is_read_from_one_answer() {
        let fake = Fake::start(vec![
            ("/movie/1", 200, br#"{"id":1,"title":"Das Boot","original_title":"Das Boot","original_language":"de","release_date":"1981-09-17","overview":"","tagline":"",
                "genres":[{"id":18,"name":"Drama"}],"belongs_to_collection":{"id":7,"name":"Boats"},"production_companies":[{"name":"Bavaria"}],"status":"Released",
                "credits":{"cast":[{"id":5,"name":"J. Prochnow","character":"The captain","profile_path":"/p.jpg"}],
                    "crew":[{"id":6,"name":"K. Doldinger","job":"Original Music Composer"},{"id":9,"name":"A Grip","job":"Grip"},{"id":8,"name":"W. Petersen","job":"Director"}]},
                "release_dates":{"results":[{"iso_3166_1":"DE","release_dates":[{"certification":""},{"certification":"16"}]},{"iso_3166_1":"US","release_dates":[{"certification":"R"}]}]},
                "images":{"logos":[{"file_path":"/l.png","iso_639_1":"en","width":500,"height":100,"vote_average":5.1}],"posters":[{"file_path":"/a.jpg","iso_639_1":null,"width":2000,"height":3000}],"backdrops":[]},
                "translations":{"translations":[{"iso_639_1":"en","data":{"title":"The Boat","overview":"A submarine.","tagline":"Deep."}},{"iso_639_1":"es","data":{"title":"","overview":""}}]},
                "alternative_titles":{"titles":[{"title":"U-96"}]},"recommendations":{"results":[{"id":3},{"id":4}]}}"#.to_vec()),
            ("/tv/2", 200, br#"{"id":2,"name":"Show","original_name":"Show","original_language":"en","first_air_date":"2017-12-01","overview":"A show.","status":"Returning Series","networks":[{"name":"ZDF"}],
                "created_by":[{"id":1,"name":"A Creator"}],"aggregate_credits":{"cast":[{"id":5,"name":"Someone","roles":[{"character":"Main"},{"character":"Other"}]}],"crew":[{"id":4,"name":"Ep Director","jobs":[{"job":"Director"}]}]},
                "content_ratings":{"results":[{"iso_3166_1":"US","rating":"TV-MA"}]},
                "seasons":[{"season_number":0,"episode_count":2,"name":"Specials"},{"season_number":1,"episode_count":12,"name":"Season 1","poster_path":"/s1.jpg","air_date":"2017-12-01"}]}"#.to_vec()),
            ("/tv/2/season/1", 404, vec![]),
            ("/tv/2/episode_groups", 200, br#"{"results":[{"id":"dvd1","type":3,"episode_count":30},{"id":"abs1","type":2,"episode_count":3}]}"#.to_vec()),
            ("/tv/episode_group/abs1", 200, br#"{"groups":[{"order":1,"episodes":[{"season_number":2,"episode_number":1,"order":0,"name":"Third"}]},
                {"order":0,"episodes":[{"season_number":1,"episode_number":2,"order":1,"name":"Second"},{"season_number":1,"episode_number":1,"order":0,"name":"First"},{"season_number":0,"episode_number":1,"order":2,"name":"Special"}]}]}"#.to_vec()),
        ]);
        let http = Http::new();
        let spanish = Tmdb { language: "es-ES".into(), ..tmdb(&http, &fake, "k") };
        let film = spanish.title(Kind::Movie, 1).unwrap();
        // Nothing in Spanish: English, not German
        assert_eq!((film.title.as_str(), film.original_title.as_deref()), ("The Boat", Some("Das Boot")));
        assert_eq!((film.overview.as_deref(), film.tagline.as_deref()), (Some("A submarine."), Some("Deep.")));
        assert_eq!(film.certification.as_deref(), Some("R"), "none for Spain: the United States'");
        assert_eq!(film.crew.iter().map(|p| (p.name.as_str(), p.role.as_deref().unwrap())).collect::<Vec<_>>(), [("W. Petersen", "Director"), ("K. Doldinger", "Original Music Composer")]);
        assert_eq!((film.cast[0].name.as_str(), film.cast[0].role.as_deref(), film.cast[0].photo.as_deref()), ("J. Prochnow", Some("The captain"), Some("/p.jpg")));
        assert_eq!((film.collection.clone(), film.similar.clone(), film.genre_ids.clone()), (Some((7, "Boats".into())), vec![3, 4], vec![18]));
        assert!(film.also_called.contains(&"U-96".to_string()) && film.also_called.contains(&"The Boat".to_string()));
        assert_eq!((film.logos[0].path.as_str(), film.posters[0].lang.clone()), ("/l.png", None));
        assert!(fake.asked().last().unwrap().contains("include_image_language=es%2Cen%2Cnull"), "{:?}", fake.asked().last());
        // A German asks for its German rating
        let german = Tmdb { language: "de-DE".into(), ..tmdb(&http, &fake, "k") };
        assert_eq!(german.title(Kind::Movie, 1).unwrap().certification.as_deref(), Some("16"));

        let t = tmdb(&http, &fake, "k");
        let show = t.title(Kind::Show, 2).unwrap();
        assert_eq!((show.certification.as_deref(), show.status.as_deref(), show.studios.join(",").as_str()), (Some("TV-MA"), Some("Returning Series"), "ZDF"));
        assert_eq!(show.crew.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A Creator"], "an episode's director is not the show's");
        assert_eq!(show.cast[0].role.as_deref(), Some("Main"));
        assert_eq!((show.seasons.len(), show.seasons[1].episodes, show.seasons[1].poster_path.as_deref()), (2, 12, Some("/s1.jpg")));
        let order: Vec<(u32, u32)> = t.absolute_order(2).unwrap().iter().map(|e| (e.season, e.number)).collect();
        assert_eq!(order, [(1, 1), (1, 2), (2, 1)], "groups and episodes in their order, without specials");
    }

    #[test]
    fn an_episode_with_no_words_in_the_language_asked_has_them_in_english() {
        let fake = Fake::start(vec![
            ("/tv/2/season/1?language=es-ES&api_key=k", 200, br#"{"episodes":[{"episode_number":1,"name":"Episodio 1","overview":""},{"episode_number":2,"name":"Mentiras","overview":"Un chico."}]}"#.to_vec()),
            ("/tv/2/season/1?language=en-US&api_key=k", 200, br#"{"episodes":[{"episode_number":1,"name":"Secrets","overview":"A boy.","air_date":"2017-12-01","vote_average":8.1,"vote_count":3},{"episode_number":2,"name":"Lies","overview":"x"}]}"#.to_vec()),
        ]);
        let http = Http::new();
        let found = Tmdb { language: "es-ES".into(), ..tmdb(&http, &fake, "k") }.season(2, 1).unwrap();
        let words: Vec<(&str, &str)> = found.iter().map(|e| (e.name.as_deref().unwrap(), e.overview.as_deref().unwrap())).collect();
        assert_eq!(words, [("Secrets", "A boy."), ("Mentiras", "Un chico.")]);
        let english = tmdb(&http, &fake, "k").season(2, 1).unwrap();
        assert_eq!((english[0].air_date.as_deref(), english[0].rating), (Some("2017-12-01"), Some(8.1)));
        assert_eq!(fake.asked().len(), 3, "nothing is asked twice in English");
    }
}
