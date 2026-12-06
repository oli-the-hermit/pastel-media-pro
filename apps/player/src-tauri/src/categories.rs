//! The categories films and series are grouped by: TMDB's genres, as keys that don't change with the language its
//! words come in, and Anime, which TMDB has no genre for. What is not matched goes by the genres beside it (`.nfo`),
//! and any title by a folder that says it ("Anime").

use crate::library::{saga_name, LibSaga, Library};
use rusqlite::Connection;
use std::collections::HashMap;

const ANIMATION: u64 = 16;

/// TMDB's genres by number, films' and series'.
fn by_number(id: u64) -> Option<&'static str> {
    Some(match id {
        28 => "action",
        12 => "adventure",
        10759 => "action-adventure",
        ANIMATION => "animation",
        35 => "comedy",
        80 => "crime",
        99 => "documentary",
        18 | 10766 => "drama",
        10751 | 10762 => "family",
        14 => "fantasy",
        36 => "history",
        27 => "horror",
        10402 => "music",
        9648 => "mystery",
        10749 => "romance",
        878 => "science-fiction",
        10765 => "scifi-fantasy",
        53 => "thriller",
        10752 => "war",
        10768 => "war-politics",
        37 => "western",
        10764 => "reality",
        10767 => "talk",
        10763 => "news",
        _ => return None,
    })
}

/// A genre's name in English, as `.nfo` files and TMDB write it.
fn by_name(name: &str) -> Option<&'static str> {
    Some(match name.trim().to_lowercase().as_str() {
        "anime" => "anime",
        "action" => "action",
        "adventure" => "adventure",
        "action & adventure" => "action-adventure",
        "animation" => "animation",
        "comedy" => "comedy",
        "crime" => "crime",
        "documentary" => "documentary",
        "drama" | "soap" => "drama",
        "family" | "kids" | "children" => "family",
        "fantasy" => "fantasy",
        "history" => "history",
        "horror" => "horror",
        "music" | "musical" => "music",
        "mystery" => "mystery",
        "romance" => "romance",
        "science fiction" | "sci-fi" | "scifi" => "science-fiction",
        "sci-fi & fantasy" => "scifi-fantasy",
        "thriller" | "suspense" => "thriller",
        "war" => "war",
        "war & politics" => "war-politics",
        "western" => "western",
        "reality" => "reality",
        "talk" => "talk",
        "news" => "news",
        _ => return None,
    })
}

/// A folder anywhere above the file that says what is in it.
fn by_folder(path: &str) -> Option<&'static str> {
    let mut parts: Vec<&str> = path.split(['\\', '/']).collect();
    parts.pop();
    parts.into_iter().find_map(|p| match p.trim().to_lowercase().as_str() {
        "anime" | "animes" => Some("anime"),
        "documentary" | "documentaries" | "documentales" => Some("documentary"),
        _ => None,
    })
}

/// TMDB pairs some of a series' genres that it keeps apart for films: whatever says one, a series has one of each.
fn for_series(key: &'static str) -> &'static str {
    match key {
        "action" | "adventure" => "action-adventure",
        "science-fiction" | "fantasy" => "scifi-fantasy",
        "war" => "war-politics",
        other => other,
    }
}

/// Every category a film can be put in by hand, or a series (which has TMDB's pairs in place of their halves).
pub fn all(series: bool) -> Vec<&'static str> {
    const FILMS: [&str; 19] = [
        "action", "adventure", "animation", "anime", "comedy", "crime", "documentary", "drama", "family", "fantasy", "history", "horror", "music", "mystery", "romance", "science-fiction", "thriller", "war", "western",
    ];
    if !series {
        return FILMS.to_vec();
    }
    let mut keys: Vec<&'static str> = FILMS.into_iter().map(for_series).chain(["reality", "talk", "news"]).collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// What TMDB says of a title: its genres by number, the language it was made in and its name there, its age rating,
/// and the saga a film is of.
#[derive(Default)]
struct Facts {
    genres: Vec<u64>,
    language: Option<String>,
    certification: Option<String>,
    saga: Option<LibSaga>,
    original_title: Option<String>,
    adult: bool,
}

fn of(facts: Option<&Facts>, names: &[String], path: &str, series: bool) -> Vec<String> {
    let mut keys: Vec<&'static str> = facts.map(|f| f.genres.iter().copied().filter_map(by_number).collect()).unwrap_or_default();
    keys.extend(names.iter().filter_map(|n| by_name(n)));
    keys.extend(by_folder(path));
    // Japanese animation, which is not said twice.
    if keys.contains(&"animation") && facts.is_some_and(|f| f.language.as_deref() == Some("ja")) {
        keys.push("anime");
    }
    if keys.contains(&"anime") {
        keys.retain(|k| *k != "animation");
    }
    if series {
        keys.iter_mut().for_each(|k| *k = for_series(k));
    }
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter().map(String::from).collect()
}

/// The facts of each matched title: films by their file's number, series by their key.
fn facts(conn: &Connection, kind: &str, doc: &str) -> rusqlite::Result<HashMap<String, Facts>> {
    conn.prepare(
        "SELECT l.key, f.genres, f.language, f.certification, f.collection, f.collection_name, f.original_title, f.adult
         FROM lookups l JOIN title_facts f ON f.kind = ?2 AND l.external_id = 'tmdb:' || f.id
         WHERE l.kind = ?1 AND l.state IN ('matched', 'chosen')",
    )?
    .query_map([kind, doc], |r| {
        let genres = r.get::<_, Option<String>>(1)?.and_then(|g| serde_json::from_str(&g).ok()).unwrap_or_default();
        let certification = r.get::<_, Option<String>>(3)?.filter(|c| !c.trim().is_empty());
        let saga = match (r.get::<_, Option<i64>>(4)?, r.get::<_, Option<String>>(5)?) {
            (Some(id), Some(name)) if id > 0 => Some(LibSaga { id: id as u64, name: saga_name(&name) }),
            _ => None,
        };
        let original_title = r.get::<_, Option<String>>(6)?.filter(|o| !o.trim().is_empty());
        Ok((r.get(0)?, Facts { genres, language: r.get(2)?, certification, saga, original_title, adult: r.get::<_, Option<bool>>(7)?.unwrap_or(false) }))
    })?
    .collect()
}

/// Puts every film and series of a library in its categories, and says what else the shelves go by: its age rating,
/// its name where it was made, and the saga a film is of.
pub fn describe(conn: &Connection, lib: &mut Library) -> rusqlite::Result<()> {
    let (films, shows) = (facts(conn, "movie", "movie")?, facts(conn, "show", "tv")?);
    for m in &mut lib.movies {
        // Any of a film's files may be the one that was matched.
        let known = films.get(m.id.trim_start_matches('v')).or_else(|| m.versions.iter().find_map(|v| films.get(v.id.trim_start_matches('v'))));
        m.categories = of(known, &m.genres, &m.path, false);
        m.certification = known.and_then(|f| f.certification.clone());
        m.saga = known.and_then(|f| f.saga.clone());
        m.original_title = known.and_then(|f| f.original_title.clone());
        m.adult = known.is_some_and(|f| f.adult);
    }
    for s in &mut lib.series {
        let known = shows.get(&s.key);
        s.categories = of(known, &s.genres, s.episodes.first().map_or("", |e| e.path.as_str()), true);
        s.certification = known.and_then(|f| f.certification.clone());
        s.original_title = known.and_then(|f| f.original_title.clone());
        s.adult = known.is_some_and(|f| f.adult);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{LibSeries, LibVideo};

    fn film(id: &str, path: &str, genres: &[&str]) -> LibVideo {
        LibVideo { id: id.into(), path: path.into(), genres: genres.iter().map(|g| g.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn titles_go_by_tmdbs_genres_or_by_what_is_beside_them() {
        let conn = crate::db::memory();
        conn.execute_batch(
            r#"INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES
                 ('movie', 10, '', 'es-ES', '{"id":10,"genreIds":[16,28,99999],"originalLanguage":"ja"}', 1),
                 ('movie', 11, '', 'es-ES', '{"id":11,"genreIds":[16,10751],"originalLanguage":"en"}', 1),
                 ('movie', 10, 'x', 'en', 'not json', 1),
                 ('tv', 20, '', 'es-ES', '{"id":20,"genreIds":[10759,10765,18],"originalLanguage":"en"}', 1);
               INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:10', 1), ('movie', '2', 'chosen', 'tmdb:11', 1),
                 ('movie', '4', 'removed', 'tmdb:10', 1), ('show', 'dark', 'matched', 'tmdb:20', 1);"#,
        )
        .unwrap();
        let mut lib = Library {
            movies: vec![
                film("v1", r"D:\Films\Akira.mkv", &["Animación", "Acción"]),
                film("v2", r"D:\Films\Up.mkv", &[]),
                film("v3", r"D:\Films\Heat.mkv", &["Crime", "Drama", "Something"]),
                film("v4", r"D:\Films\Removed.mkv", &[]),
                film("v5", r"D:\Anime\Ninja Scroll.mkv", &["Animation"]),
                film("v6", r"D:\Films\Anime.mkv", &[]),
            ],
            series: vec![
                LibSeries { key: "dark".into(), ..Default::default() },
                LibSeries { key: "other".into(), genres: vec!["Action".into(), "Adventure".into(), "Kids".into()], ..Default::default() },
                LibSeries { key: "dna2".into(), episodes: vec![film("v9", r"\\?\D:\media\anime\01.mkv", &[])], ..Default::default() },
            ],
            ..Default::default()
        };
        describe(&conn, &mut lib).unwrap();
        let said: Vec<String> = lib.movies.iter().map(|m| m.categories.join(" ")).chain(lib.series.iter().map(|s| s.categories.join(" "))).collect();
        assert_eq!(
            said,
            ["action anime", "animation family", "crime drama", "", "anime", "", "action-adventure drama scifi-fantasy", "action-adventure family", "anime"]
        );
        // A newer answer, and one that is gone
        conn.execute(r#"INSERT OR REPLACE INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', 11, '', 'en', '{"id":11,"genreIds":[35]}', 2)"#, []).unwrap();
        conn.execute("DELETE FROM tmdb_docs WHERE id = 10", []).unwrap();
        describe(&conn, &mut lib).unwrap();
        assert_eq!((lib.movies[0].categories.len(), lib.movies[1].categories.join(" ").as_str()), (0, "comedy"));
    }

    #[test]
    fn a_title_has_tmdbs_age_rating_and_a_film_its_saga() {
        let conn = crate::db::memory();
        conn.execute_batch(
            r#"INSERT INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES
                 ('movie', 10, '', 'en-US', '{"id":10,"certification":"R","collection":[7,"The saga"],"originalTitle":"Sen to Chihiro"}', 1),
                 ('movie', 11, '', 'en-US', '{"id":11,"certification":"","collection":null}', 1),
                 ('tv', 20, '', 'en-US', '{"id":20,"certification":"TV-MA","originalTitle":"La casa de papel"}', 1);
               INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:10', 1), ('movie', '2', 'chosen', 'tmdb:11', 1),
                 ('movie', '5', 'chosen', 'tmdb:10', 1), ('show', 'dark', 'matched', 'tmdb:20', 1);"#,
        )
        .unwrap();
        let mut lib = Library {
            // The third is known by another of its files
            movies: vec![film("v1", "a", &[]), film("v2", "b", &[]), LibVideo { versions: vec![crate::library::LibVersion { id: "v5".into(), ..Default::default() }], ..film("v4", "c", &[]) }, film("v9", "d", &[])],
            series: vec![LibSeries { key: "dark".into(), ..Default::default() }, LibSeries { key: "other".into(), ..Default::default() }],
            ..Default::default()
        };
        describe(&conn, &mut lib).unwrap();
        let saga = Some(LibSaga { id: 7, name: "The saga".into() });
        let films: Vec<_> = lib.movies.iter().map(|m| (m.certification.as_deref(), m.saga.clone())).collect();
        assert_eq!(films, [(Some("R"), saga.clone()), (None, None), (Some("R"), saga), (None, None)]);
        assert_eq!(lib.series.iter().map(|s| s.certification.as_deref()).collect::<Vec<_>>(), [Some("TV-MA"), None]);
        // Its name where it was made, for the search: a film's by any of its files, a series' by its key
        assert_eq!(lib.movies.iter().map(|m| m.original_title.as_deref()).collect::<Vec<_>>(), [Some("Sen to Chihiro"), None, Some("Sen to Chihiro"), None]);
        assert_eq!(lib.series.iter().map(|s| s.original_title.as_deref()).collect::<Vec<_>>(), [Some("La casa de papel"), None]);
        // An answer kept anew is read anew
        conn.execute(r#"INSERT OR REPLACE INTO tmdb_docs(kind, id, sub, lang, json, fetched_at) VALUES ('movie', 11, '', 'en-US', '{"id":11,"certification":"PG","collection":[8,"Two Collection"]}', 2)"#, []).unwrap();
        describe(&conn, &mut lib).unwrap();
        // Shown without the word TMDB ends its name in
        assert_eq!((lib.movies[1].certification.as_deref(), lib.movies[1].saga.clone()), (Some("PG"), Some(LibSaga { id: 8, name: "Two".into() })));
        assert_eq!(["Alien Collection", "The Collection", "Collection", "Les Visiteurs - Saga", "alien COLLECTION "].map(saga_name), ["Alien", "The", "Collection", "Les Visiteurs - Saga", "alien"]);
    }
}
