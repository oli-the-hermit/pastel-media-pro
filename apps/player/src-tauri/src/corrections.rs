//! What the person says a file is, over what its name says: a film, a clip, or an episode of a series, with a name of
//! their own (`overrides`, `library.rs`); and what they write about a series themselves (`shows`, source `user`).
//! Nothing here touches a file, and a rescan never undoes it.

use crate::db::{self, Db};
use crate::{library, lookup, online_work, parse};
use rusqlite::{params, Connection};
use serde::Deserialize;
use tauri::{AppHandle, Manager};

/// One file and its place in a series.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Marked {
    pub path: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// "movie", "clip" or "episode".
    pub kind: String,
    /// A film's or a clip's name, or the series' name.
    pub title: Option<String>,
    pub year: Option<u16>,
    /// The series it joins, when there is one already; otherwise `title` makes it.
    pub series: Option<String>,
}

fn written(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|t| !t.is_empty())
}

/// Writes down what files are; the key of the series they joined, for episodes.
pub fn mark(conn: &Connection, files: &[(i64, Marked)], what: &Mark) -> Result<Option<String>, String> {
    let failed = |e: rusqlite::Error| e.to_string();
    let title = written(what.title.as_deref());
    match what.kind.as_str() {
        "movie" | "clip" => {
            for (id, _) in files {
                conn.execute(
                    "INSERT OR REPLACE INTO overrides(file_id, kind, title, year, external_id)
                     VALUES (?1, ?2, ?3, ?4, (SELECT external_id FROM overrides WHERE file_id = ?1 AND external_id = 'alone'))",
                    params![id, what.kind, title, what.year],
                )
                .map_err(failed)?;
                lookup::now_a_film(conn, *id);
            }
            Ok(None)
        }
        "episode" => {
            let key = written(what.series.as_deref()).map(String::from).or_else(|| title.map(parse::series_key)).filter(|k| !k.is_empty()).ok_or("a series needs a name")?;
            for (id, file) in files {
                conn.execute(
                    "INSERT OR REPLACE INTO overrides(file_id, kind, title, season, episode, external_id) VALUES (?1, 'episode', ?2, ?3, ?4, ?5)",
                    params![id, title.unwrap_or(&key), file.season, file.episode, format!("series:{key}")],
                )
                .map_err(failed)?;
                lookup::now_an_episode(conn, *id, &key);
            }
            Ok(Some(key))
        }
        _ => Err("no such kind".into()),
    }
}

/// A file is again what its name says.
pub fn unmark(conn: &Connection, file_id: i64) -> Result<(), String> {
    let was: Option<String> = conn.query_row("SELECT kind FROM overrides WHERE file_id = ?1", [file_id], |r| r.get(0)).ok().flatten();
    conn.execute("DELETE FROM overrides WHERE file_id = ?1", [file_id]).map_err(|e| e.to_string())?;
    if was.as_deref() == Some("episode") {
        lookup::now_a_film(conn, file_id);
    }
    Ok(())
}

/// What the person writes about a series; what they leave empty is as it was found. All of it empty takes it away.
pub fn describe(conn: &Connection, key: &str, title: Option<&str>, year: Option<u16>, overview: Option<&str>) -> Result<(), String> {
    let (title, overview) = (written(title), written(overview));
    if title.is_none() && year.is_none() && overview.is_none() {
        conn.execute("DELETE FROM shows WHERE key = ?1 AND source = 'user'", [key])
    } else {
        conn.execute(
            "INSERT OR REPLACE INTO shows(key, source, title, year, overview, fetched_at) VALUES (?1, 'user', ?2, ?3, ?4, ?5)",
            params![key, title, year, overview, db::now()],
        )
    }
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Says what files are. Returns the key of the series they joined, for episodes.
#[tauri::command]
pub async fn video_mark(app: AppHandle, files: Vec<Marked>, what: Mark) -> Result<Option<String>, String> {
    library::ensure_ready(&app)?;
    let key = {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let found = files.into_iter().map(|f| Ok((library::video_id(&tx, &f.path)?, f))).collect::<Result<Vec<_>, String>>()?;
        let key = mark(&tx, &found, &what)?;
        tx.commit().map_err(|e| e.to_string())?;
        key
    };
    online_work::restart(&app);
    Ok(key)
}

/// The file is again what its name says.
#[tauri::command]
pub async fn video_unmark(app: AppHandle, path: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        unmark(&conn, library::video_id(&conn, &path)?)?;
    }
    online_work::restart(&app);
    Ok(())
}

/// A file that is not a copy of the film it is shown with stands alone.
#[tauri::command]
pub async fn video_stand_alone(app: AppHandle, path: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        conn.execute(
            "INSERT INTO overrides(file_id, external_id) VALUES (?1, 'alone') ON CONFLICT(file_id) DO UPDATE SET external_id = 'alone'",
            [library::video_id(&conn, &path)?],
        )
        .map_err(|e| e.to_string())?;
    }
    online_work::restart(&app);
    Ok(())
}

/// What the person writes about a series.
#[tauri::command]
pub async fn series_describe(app: AppHandle, key: String, title: Option<String>, year: Option<u16>, overview: Option<String>) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        describe(&conn, &key, title.as_deref(), year, overview.as_deref())?;
    }
    online_work::restart(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Connection {
        let conn = db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\V', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\V\\Anime\\The Beginning.mkv', 1, 1, 'video', 1, 1), (2, 1, 'D:\\V\\Anime\\Part 2.mkv', 1, 1, 'video', 1, 1),
               (3, 1, 'D:\\V\\Dark\\Dark.S01E01.mkv', 1, 1, 'video', 1, 1), (4, 1, 'D:\\V\\Short (2001).mkv', 1, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, duration_ms) VALUES (1, 'movie', 'The Beginning', 1), (2, 'movie', 'Part 2', 1), (3, 'episode', 'Dark', 1), (4, 'movie', 'Short', 300000);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'matched', 'tmdb:5', 9), ('show', 'dark', 'matched', 'tmdb:7', 9);
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (1, 'tmdb', 'tmdb:5', 'Wrong film', 1), (3, 'tmdb', 'tmdb:7', 'Secrets', 1);",
        )
        .unwrap();
        conn
    }

    fn file(season: u32, episode: u32) -> Marked {
        Marked { path: String::new(), season: Some(season), episode: Some(episode) }
    }

    type Shown = (String, Vec<(Option<u32>, Option<u32>, Option<String>)>);
    fn shows(conn: &Connection) -> Vec<Shown> {
        let (lib, _) = library::from_db(conn).unwrap();
        lib.series.into_iter().map(|s| (s.title, s.episodes.into_iter().map(|e| (e.season, e.episode, e.episode_title)).collect())).collect()
    }

    #[test]
    fn files_read_as_films_become_episodes_of_a_new_series_or_of_one_there_is() {
        let conn = library();
        let new = Mark { kind: "episode".into(), title: Some(" My Anime ".into()), ..Default::default() };
        assert_eq!(mark(&conn, &[(1, file(1, 1)), (2, file(1, 2))], &new), Ok(Some("my anime".into())));
        describe(&conn, "my anime", None, Some(1998), Some("Two friends.")).unwrap();
        let dark = ("Dark".to_string(), vec![(Some(1), Some(1), Some("Secrets".to_string()))]);
        assert_eq!(shows(&conn), [dark.clone(), ("My Anime".to_string(), vec![(Some(1), Some(1), Some("The Beginning".to_string())), (Some(1), Some(2), None)])]);
        let (lib, _) = library::from_db(&conn).unwrap();
        let anime = lib.series.iter().find(|s| s.key == "my anime").unwrap();
        assert_eq!((anime.year, anime.overview.as_deref()), (Some(1998), Some("Two friends.")));
        // The film it was taken for is forgotten
        let left: i64 = conn.query_row("SELECT (SELECT count(*) FROM lookups WHERE kind = 'movie') + (SELECT count(*) FROM metadata WHERE file_id = 1)", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);

        // Into a series there is, whatever the file is named; the series is asked about again
        let into = Mark { kind: "episode".into(), title: Some("Dark".into()), series: Some("dark".into()), ..Default::default() };
        mark(&conn, &[(2, file(1, 2))], &into).unwrap();
        assert_eq!(shows(&conn)[0].1.len(), 2);
        let asked: i64 = conn.query_row("SELECT tried_at FROM lookups WHERE kind = 'show'", [], |r| r.get(0)).unwrap();
        assert_eq!(asked, 0);
        // And back to what its name says
        unmark(&conn, 2).unwrap();
        assert_eq!(shows(&conn)[0].1.len(), 1);
        assert!(mark(&conn, &[(2, file(1, 2))], &Mark { kind: "episode".into(), title: Some("  ".into()), ..Default::default() }).is_err(), "a series needs a name");
        assert!(mark(&conn, &[(2, file(1, 2))], &Mark { kind: "song".into(), ..Default::default() }).is_err());
    }

    #[test]
    fn an_episode_becomes_a_film_and_a_short_film_is_not_a_clip() {
        let conn = library();
        mark(&conn, &[(3, file(1, 1))], &Mark { kind: "movie".into(), title: Some("Dark, the film".into()), year: Some(2017), ..Default::default() }).unwrap();
        mark(&conn, &[(4, file(1, 1))], &Mark { kind: "movie".into(), ..Default::default() }).unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        assert!(lib.series.is_empty());
        let of = |id: &str| lib.movies.iter().find(|m| m.id == id).unwrap();
        assert_eq!((of("v3").title.as_str(), of("v3").year, of("v3").matched), ("Dark, the film", Some(2017), false));
        assert_eq!((of("v4").title.as_str(), of("v4").shelf.as_deref(), of("v4").marked), ("Short", Some("film"), true));
        mark(&conn, &[(4, file(1, 1))], &Mark { kind: "clip".into(), ..Default::default() }).unwrap();
        let (lib, _) = library::from_db(&conn).unwrap();
        assert_eq!(lib.movies.iter().find(|m| m.id == "v4").unwrap().shelf.as_deref(), Some("clip"));
    }

    #[test]
    fn what_a_person_writes_about_a_series_comes_first_and_can_be_taken_away() {
        let conn = library();
        conn.execute("INSERT INTO shows(key, source, title, year, overview, fetched_at) VALUES ('dark', 'tmdb', 'Dark (TMDB)', 2017, 'A town.', 1)", []).unwrap();
        describe(&conn, "dark", Some("Dark, my way"), None, None).unwrap();
        let of = |conn: &Connection| {
            let s = library::from_db(conn).unwrap().0.series.remove(0);
            (s.title, s.year, s.overview)
        };
        assert_eq!(of(&conn), ("Dark, my way".into(), Some(2017), Some("A town.".into())));
        let own = library::from_db(&conn).unwrap().0.series.remove(0).own;
        assert_eq!(own, Some(library::SeriesWords { title: Some("Dark, my way".into()), ..Default::default() }));
        describe(&conn, "dark", Some(""), None, None).unwrap();
        assert_eq!(of(&conn).0, "Dark (TMDB)");
    }
}
