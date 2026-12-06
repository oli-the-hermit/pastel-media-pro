//! Which files are one title, as the person says: files taken for versions of a film are moved to a title of their own
//! (an OVA is not another copy of the film), or put with another title's; and what each version is called
//! (`file_titles`). Nothing here touches a file.

use crate::db::Db;
use crate::{library, lookup, online_work};
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Manager};

fn written(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|t| !t.is_empty())
}

/// The title a file was put in; its own when it was not.
fn put_in(conn: &Connection, id: i64, title: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO file_titles(file_id, title) VALUES (?1, ?2) ON CONFLICT(file_id) DO UPDATE SET title = excluded.title", params![id, title]).map(|_| ())
}

/// Moves files to a title of their own: together as its versions, or each alone. What was matched for the title they
/// were in is not theirs: it goes, and with a name they are looked up by that.
pub fn split(conn: &Connection, files: &[i64], together: bool, name: Option<&str>, year: Option<u16>) -> rusqlite::Result<()> {
    let Some(first) = files.first() else { return Ok(()) };
    let name = written(name);
    // A part that leaves without the other parts of its copy is a file of its own from then on.
    let sets = library::part_sets(conn)?;
    let whole = |id: &i64| {
        let Some((set, _)) = sets.get(&format!("v{id}")) else { return true };
        sets.iter().filter(|(_, (s, _))| s == set).all(|(v, _)| v.strip_prefix('v').and_then(|v| v.parse().ok()).is_some_and(|v: i64| files.contains(&v)))
    };
    for id in files {
        if !(together && whole(id)) {
            not_parts(conn, &[*id])?;
        }
        put_in(conn, *id, &format!("own:{}", if together { first } else { id }))?;
        lookup::let_go(conn, *id, name.is_some());
        // A person's name for the title it was in is not its name, nor is anything else they wrote or picked for it.
        conn.execute("UPDATE overrides SET title = NULL, year = NULL WHERE file_id = ?1", [id])?;
        crate::edits::drop_files(conn, &[*id])?;
        if let Some(name) = name {
            conn.execute(
                "INSERT INTO overrides(file_id, kind, title, year) VALUES (?1, 'movie', ?2, ?3) ON CONFLICT(file_id) DO UPDATE SET kind = 'movie', title = excluded.title, year = excluded.year",
                params![id, name, year],
            )?;
        }
    }
    Ok(())
}

/// Puts files with another title's, as its versions: what that title was matched as is theirs too.
pub fn join(conn: &Connection, host: &[i64], files: &[i64]) -> rusqlite::Result<()> {
    let Some(first) = host.first() else { return Ok(()) };
    let mut title = None;
    for id in host {
        title = title.or(conn.query_row("SELECT title FROM file_titles WHERE file_id = ?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten());
    }
    let title = title.unwrap_or_else(|| format!("own:{first}"));
    for id in host {
        put_in(conn, *id, &title)?;
    }
    let matched: Option<String> = conn
        .query_row("SELECT external_id FROM lookups WHERE kind = 'movie' AND key = ?1 AND state IN ('matched', 'chosen')", [first.to_string()], |r| r.get(0))
        .optional()?
        .flatten();
    let own: Option<(Option<String>, Option<u16>)> = conn.query_row("SELECT title, year FROM overrides WHERE file_id = ?1", [first], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    for id in files.iter().filter(|id| !host.contains(id)) {
        put_in(conn, *id, &title)?;
        lookup::let_go(conn, *id, false);
        if let Some(external) = &matched {
            lookup::same_as(conn, *id, external)?;
        }
        let (name, year) = own.clone().unwrap_or_default();
        conn.execute(
            "INSERT INTO overrides(file_id, kind, title, year) VALUES (?1, 'movie', ?2, ?3)
             ON CONFLICT(file_id) DO UPDATE SET kind = 'movie', title = excluded.title, year = excluded.year, season = NULL, episode = NULL, external_id = NULL",
            params![id, name, year],
        )?;
    }
    // What the person wrote or picked for that title is theirs too.
    crate::edits::copy_files(conn, host, files)?;
    Ok(())
}

/// Takes files out of the title they are in and puts them with another film, as its versions: one step for what
/// was two (out to a title of their own, then joined from the other film's side). The parts of a copy stay its
/// parts when all of them move.
pub fn move_to(conn: &Connection, files: &[i64], host: &[i64]) -> rusqlite::Result<()> {
    let files: Vec<i64> = files.iter().copied().filter(|id| !host.contains(id)).collect();
    if files.is_empty() || host.is_empty() {
        return Ok(());
    }
    split(conn, &files, true, None, None)?;
    join(conn, host, &files)
}

/// Copies of an episode that are listed as episodes of their own, or (`on` false) with the other copies again. An
/// episode's copies are the files of its series that say its season and number (`library::group_episodes`); this is
/// the person's word over that. The file stays the episode it is: only how it is listed changes.
pub fn apart(conn: &Connection, files: &[i64], on: bool) -> rusqlite::Result<()> {
    for id in files {
        if on {
            put_in(conn, *id, &format!("apart:{id}"))?;
        } else {
            conn.execute("UPDATE file_titles SET title = NULL WHERE file_id = ?1 AND title LIKE 'apart:%'", [id])?;
        }
    }
    Ok(())
}

/// What a version is called; nothing for what its file says.
pub fn label(conn: &Connection, id: i64, label: Option<&str>) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO file_titles(file_id, label) VALUES (?1, ?2) ON CONFLICT(file_id) DO UPDATE SET label = excluded.label", params![id, written(label)]).map(|_| ())
}

/// Files that are one copy of a film in several files, in the order they play: over what their names say.
pub fn parts(conn: &Connection, files: &[i64]) -> rusqlite::Result<()> {
    let [first, _, ..] = files else { return Ok(()) };
    let set = format!("{first}:{}", crate::db::now());
    for (i, id) in files.iter().enumerate() {
        conn.execute(
            "INSERT INTO file_titles(file_id, part, part_set) VALUES (?1, ?2, ?3) ON CONFLICT(file_id) DO UPDATE SET part = excluded.part, part_set = excluded.part_set",
            params![id, i as i64 + 1, set],
        )?;
    }
    Ok(())
}

/// Files that are no parts of anything, whatever their names say: each is a copy of the film by itself.
pub fn not_parts(conn: &Connection, files: &[i64]) -> rusqlite::Result<()> {
    for id in files {
        conn.execute("INSERT INTO file_titles(file_id, part) VALUES (?1, 0) ON CONFLICT(file_id) DO UPDATE SET part = 0, part_set = NULL", [id])?;
    }
    Ok(())
}

fn ids(conn: &Connection, paths: &[String]) -> Result<Vec<i64>, String> {
    paths.iter().map(|p| library::video_id(conn, p)).collect()
}

fn change(app: &AppHandle, work: impl FnOnce(&Connection) -> Result<(), String>) -> Result<(), String> {
    library::ensure_ready(app)?;
    {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        work(&tx)?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    online_work::restart(app);
    Ok(())
}

#[tauri::command]
pub async fn files_split(app: AppHandle, paths: Vec<String>, together: bool, name: Option<String>, year: Option<u16>) -> Result<(), String> {
    change(&app, |conn| split(conn, &ids(conn, &paths)?, together, name.as_deref(), year).map_err(|e| e.to_string()))
}

#[tauri::command]
pub async fn files_join(app: AppHandle, host: Vec<String>, paths: Vec<String>) -> Result<(), String> {
    change(&app, |conn| join(conn, &ids(conn, &host)?, &ids(conn, &paths)?).map_err(|e| e.to_string()))
}

/// The files leave their title and become versions of the film `host` is the files of.
#[tauri::command]
pub async fn files_move(app: AppHandle, paths: Vec<String>, host: Vec<String>) -> Result<(), String> {
    change(&app, |conn| move_to(conn, &ids(conn, &paths)?, &ids(conn, &host)?).map_err(|e| e.to_string()))
}

/// Copies of an episode are listed on their own (`apart`), or with its other copies again.
#[tauri::command]
pub async fn episode_apart(app: AppHandle, paths: Vec<String>, apart: bool) -> Result<(), String> {
    change(&app, |conn| self::apart(conn, &ids(conn, &paths)?, apart).map_err(|e| e.to_string()))
}

#[tauri::command]
pub async fn version_label(app: AppHandle, path: String, text: Option<String>) -> Result<(), String> {
    change(&app, |conn| label(conn, library::video_id(conn, &path)?, text.as_deref()).map_err(|e| e.to_string()))
}

/// The files, in this order, are the parts of one copy of a film; with `parts` false, none of them is a part.
#[tauri::command]
pub async fn files_parts(app: AppHandle, paths: Vec<String>, parts: bool) -> Result<(), String> {
    change(&app, |conn| {
        let files = ids(conn, &paths)?;
        if parts { self::parts(conn, &files) } else { not_parts(conn, &files) }.map_err(|e| e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four() -> Connection {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO files(id, path, size, mtime, kind, added_at, scanned_at) VALUES (1, 'a', 1, 1, 'video', 1, 1), (2, 'b', 1, 1, 'video', 1, 1), (3, 'c', 1, 1, 'video', 1, 1), (4, 'd', 1, 1, 'video', 1, 1);
             INSERT INTO lookups(kind, key, state, external_id, tried_at) VALUES ('movie', '1', 'chosen', 'tmdb:7', 5), ('movie', '2', 'chosen', 'tmdb:7', 5), ('movie', '3', 'chosen', 'tmdb:7', 5), ('movie', '4', 'matched', 'tmdb:9', 5);
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) VALUES (2, 'tmdb', 'tmdb:7', 'Film', 1), (3, 'tmdb', 'tmdb:7', 'Film', 1), (4, 'tmdb', 'tmdb:9', 'Other', 1);
             INSERT INTO overrides(file_id, kind, title) VALUES (1, 'movie', 'Film'), (2, 'movie', 'Film');",
        )
        .unwrap();
        conn
    }
    fn titles(conn: &Connection) -> Vec<(i64, Option<String>)> {
        conn.prepare("SELECT file_id, title FROM file_titles ORDER BY file_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().flatten().collect()
    }
    fn state(conn: &Connection, id: i64) -> Option<(String, Option<String>, i64)> {
        conn.query_row("SELECT state, external_id, tried_at FROM lookups WHERE kind = 'movie' AND key = ?1", [id.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().unwrap()
    }

    #[test]
    fn files_that_are_not_versions_get_a_title_of_their_own() {
        let conn = four();
        split(&conn, &[2, 3], true, Some(" The OVA "), Some(1990)).unwrap();
        assert_eq!(titles(&conn), [(2, Some("own:2".into())), (3, Some("own:2".into()))]);
        // Looked up by the new name; the film's words are gone from them
        assert_eq!((state(&conn, 2), state(&conn, 3), state(&conn, 1).unwrap().0.as_str()), (None, None, "chosen"));
        let left: i64 = conn.query_row("SELECT count(*) FROM metadata WHERE file_id IN (2, 3)", [], |r| r.get(0)).unwrap();
        let named: Vec<(i64, Option<String>, Option<u16>)> =
            conn.prepare("SELECT file_id, title, year FROM overrides ORDER BY file_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().flatten().collect();
        assert_eq!(left, 0);
        assert_eq!(named, [(1, Some("Film".into()), None), (2, Some("The OVA".into()), Some(1990)), (3, Some("The OVA".into()), Some(1990))]);
        // Each alone and with no name: not looked up again, or the same film would be found
        split(&conn, &[2, 3], false, None, None).unwrap();
        assert_eq!(titles(&conn), [(2, Some("own:2".into())), (3, Some("own:3".into()))]);
        assert_eq!(state(&conn, 3).unwrap().0, "removed");
        split(&conn, &[], true, None, None).unwrap();
    }

    #[test]
    fn files_join_another_title_and_are_what_it_is() {
        let conn = four();
        join(&conn, &[1, 2], &[4, 1]).unwrap();
        assert_eq!(titles(&conn), [(1, Some("own:1".into())), (2, Some("own:1".into())), (4, Some("own:1".into()))]);
        assert_eq!(state(&conn, 4), Some(("chosen".into(), Some("tmdb:7".into()), 0)), "asked by that title's number");
        assert_eq!(state(&conn, 1).unwrap().2, 5, "the title itself stays as it was");
        // Into one that was put together before
        join(&conn, &[4, 2], &[3]).unwrap();
        assert_eq!(titles(&conn)[2], (3, Some("own:1".into())));
    }

    #[test]
    fn a_file_moves_from_one_film_to_another_in_one_step() {
        let conn = four();
        // 3 was taken for a copy of film 7; it is a copy of film 9, which file 4 is
        move_to(&conn, &[3], &[4]).unwrap();
        assert_eq!(titles(&conn), [(3, Some("own:4".into())), (4, Some("own:4".into()))]);
        assert_eq!(state(&conn, 3), Some(("chosen".into(), Some("tmdb:9".into()), 0)), "asked by the number of the film it joined");
        assert_eq!((state(&conn, 1).unwrap().1.as_deref(), state(&conn, 4).unwrap().2), (Some("tmdb:7"), 5), "the film it left and the one it joined stay as they were");
        let left: i64 = conn.query_row("SELECT count(*) FROM metadata WHERE file_id = 3 AND external_id = 'tmdb:7'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "what was found for the film it left is not its own");
        // Into the film it is already in, or with nothing to move: nothing happens
        move_to(&conn, &[4], &[4, 3]).unwrap();
        move_to(&conn, &[], &[1]).unwrap();
        assert_eq!(titles(&conn).len(), 2);
    }

    /// A film on two discs, twice (a small copy and a large one), and a film in one file beside them.
    fn discs() -> Connection {
        let conn = crate::db::memory();
        conn.execute_batch(
            "INSERT INTO places(id, path, created_at) VALUES (1, 'D:\\F', 1);
             INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES
               (1, 1, 'D:\\F\\Stalker (1979) CD1.avi', 10, 1, 'video', 1, 1), (2, 1, 'D:\\F\\Stalker (1979) CD2.avi', 12, 1, 'video', 2, 1),
               (3, 1, 'D:\\F\\big\\Stalker.1979.1080p.Disc.1.mkv', 40, 1, 'video', 1, 1), (4, 1, 'D:\\F\\big\\Stalker.1979.1080p.Disc.2.mkv', 44, 1, 'video', 1, 1),
               (5, 1, 'D:\\F\\Solaris (1972).mkv', 30, 1, 'video', 1, 1), (6, 1, 'D:\\F\\Solaris (1972) bonus.mkv', 5, 1, 'video', 1, 1),
               (7, 1, 'D:\\F\\Mirror\\CD1\\a.avi', 7, 1, 'video', 1, 1), (8, 1, 'D:\\F\\Mirror\\CD2\\b.avi', 8, 1, 'video', 1, 1);
             INSERT INTO videos(file_id, kind, title, year, width, height, duration_ms, poster) VALUES (1, 'movie', 'Stalker', 1979, 640, 480, 4800000, NULL), (2, 'movie', 'Stalker', 1979, 640, 480, 5000000, 'p'),
               (3, 'movie', 'Stalker', 1979, 1920, 1080, 4800000, NULL), (4, 'movie', 'Stalker', 1979, 1920, 1080, NULL, NULL),
               (5, 'movie', 'Solaris', 1972, 1920, 1080, 9000000, NULL), (6, 'movie', 'Solaris', 1972, 1920, 1080, 600000, NULL),
               (7, 'movie', 'Mirror', NULL, 640, 480, 3000000, NULL), (8, 'movie', 'Mirror', NULL, 640, 480, 3300000, NULL);
             -- Stalker was found online, each file by its name; nothing was for the others
             INSERT INTO metadata(file_id, source, external_id, title, fetched_at) SELECT id, 'tmdb', 'tmdb:1', 'Stalker', 1 FROM files WHERE id < 5;",
        )
        .unwrap();
        conn
    }
    /// Each film as the library shows it: its id, its parts' ids, and its versions as their parts' ids.
    fn films(conn: &Connection) -> Vec<(String, Vec<String>, Vec<Vec<String>>)> {
        let ids = |parts: &[library::LibPart]| parts.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let mut out: Vec<_> = library::from_db(conn).unwrap().0.movies.iter().map(|m| (m.id.clone(), ids(&m.parts), m.versions.iter().map(|v| ids(&v.parts)).collect())).collect();
        out.sort();
        out
    }
    fn v(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_film_in_several_files_is_one_title_by_its_files_names() {
        let conn = discs();
        // Two copies of one film, each in two parts
        let stalker = library::from_db(&conn).unwrap().0.movies.into_iter().find(|m| m.title == "Stalker").unwrap();
        assert_eq!((stalker.id.as_str(), stalker.versions.len()), ("v3", 2), "the larger copy first");
        assert_eq!(stalker.versions.iter().map(|c| c.parts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>()).collect::<Vec<_>>(), [["v3", "v4"], ["v1", "v2"]]);
        // A copy's size is its parts' together; so is its length, unless one of them has none
        assert_eq!((stalker.versions[1].size, stalker.versions[1].duration, stalker.versions[0].duration, stalker.size), (22, Some(9800.0), None, 84));
        assert_eq!(stalker.poster.as_deref(), Some("p"), "what one part lacks comes from another");
        assert_eq!(stalker.files().iter().map(|f| f.id).collect::<Vec<_>>(), ["v3", "v4", "v1", "v2"]);
        assert_eq!(library::files_of_film(&conn, 2).unwrap(), [1, 2, 3, 4]);
        // Nothing was found online for Mirror: its folders' names alone say it is one film, and its length is both parts'
        let mirror = library::from_db(&conn).unwrap().0.movies.into_iter().find(|m| m.title == "Mirror").unwrap();
        assert_eq!((mirror.id.as_str(), mirror.parts.iter().map(|p| p.file_name.as_str()).collect::<Vec<_>>(), mirror.duration, mirror.versions.len()), ("v7", vec!["a.avi", "b.avi"], Some(6300.0), 0));
        assert_eq!(library::files_of_film(&conn, 8).unwrap(), [7, 8]);
        // The two of Solaris are not parts: nothing says so. The one named "bonus" after the film's own name is that
        // film's extra (`clips.rs`), so three titles are on the shelves
        assert_eq!(films(&conn), [("v3".into(), v(&["v3", "v4"]), vec![v(&["v3", "v4"]), v(&["v1", "v2"])]), ("v5".into(), vec![], vec![]), ("v7".into(), v(&["v7", "v8"]), vec![])]);
        let solaris = library::from_db(&conn).unwrap().0.movies.into_iter().find(|m| m.title == "Solaris").unwrap();
        assert_eq!(solaris.extras.iter().map(|x| (x.id.as_str(), x.extra_kind.as_deref())).collect::<Vec<_>>(), [("v6", Some("other"))]);
        // One part gone from the folder: the other is a film in one file
        conn.execute("DELETE FROM files WHERE id IN (3, 4, 2)", []).unwrap();
        assert_eq!(films(&conn)[0], ("v1".into(), vec![], vec![]));
    }

    #[test]
    fn parts_are_what_the_person_says_over_the_names() {
        let conn = discs();
        // Not parts: four copies of one film (the names still say it is one)
        not_parts(&conn, &[1, 2]).unwrap();
        let stalker = films(&conn).into_iter().find(|f| f.0 == "v3").unwrap();
        assert_eq!(stalker.2, [v(&["v3", "v4"]), vec![], vec![]]);
        // Parts by hand, in the order given: the second disc first
        parts(&conn, &[2, 1]).unwrap();
        assert!(films(&conn).into_iter().any(|f| f.2.contains(&v(&["v2", "v1"]))));
        // Two files whose names say nothing, joined to one title, then said to be its parts
        join(&conn, &[5], &[6]).unwrap();
        parts(&conn, &[5, 6]).unwrap();
        assert!(films(&conn).contains(&("v5".into(), v(&["v5", "v6"]), vec![])));
        // One file alone is no copy in parts
        parts(&conn, &[5]).unwrap();
        assert!(films(&conn).contains(&("v5".into(), v(&["v5", "v6"]), vec![])));
    }

    #[test]
    fn a_part_moved_away_alone_is_a_file_of_its_own() {
        let conn = discs();
        // Both parts of a copy, together: they stay its parts, in a title of their own
        split(&conn, &[1, 2], true, Some("Stalker, the small one"), None).unwrap();
        assert!(films(&conn).contains(&("v1".into(), v(&["v1", "v2"]), vec![])));
        assert!(films(&conn).contains(&("v3".into(), v(&["v3", "v4"]), vec![])));
        // One part alone: neither is a part any more, and the other is not pulled along
        split(&conn, &[4], true, None, None).unwrap();
        let now = films(&conn);
        assert!(now.contains(&("v3".into(), vec![], vec![])) && now.contains(&("v4".into(), vec![], vec![])), "{now:?}");
    }

    #[test]
    fn a_version_is_called_what_the_person_says() {
        let conn = four();
        split(&conn, &[2], true, None, None).unwrap();
        label(&conn, 2, Some(" 1080p Blu-ray ")).unwrap();
        let of = |conn: &Connection| conn.query_row("SELECT title, label FROM file_titles WHERE file_id = 2", [], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))).unwrap();
        assert_eq!(of(&conn), (Some("own:2".into()), Some("1080p Blu-ray".into())));
        label(&conn, 2, Some("  ")).unwrap();
        assert_eq!(of(&conn), (Some("own:2".into()), None));
    }
}
