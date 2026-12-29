//! "Same album?": the albums that are probably one and were not made one by themselves (`library::merge_matched` does
//! that only for matches that are sure). They are only pointed out, in "Needs a look"; the person joins them or says
//! they are two. Both answers are rows of `music_lookups`, by the two albums' keys: the kind `album-one` makes them
//! one each time the library is read, `album-two` keeps them apart. The files, and the names the person gave, stay as
//! they are, so a join is taken back by letting go of its row.

use crate::albums::{name_key, song_plain};
use crate::db;
use crate::library::{LibAlbum, LibTrack, Library};
use crate::{names, parse};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use tauri::{AppHandle, Manager};

const ONE: &str = "album-one";
const TWO: &str = "album-two";

/// Words that make an album of that name another one: a concert, a second volume, its remixes.
const ANOTHER: &[&str] = &[
    "live", "unplugged", "vol", "volume", "part", "pt", "demo", "demos", "remix", "remixes", "remixed", "acoustic", "instrumental", "instrumentals", "mono", "stereo", "session", "sessions", "karaoke", "ep", "single",
];

/// From how alike on two titles may be one with a typo in it, when the songs agree too: one word with a typo is 0.85.
const CLOSE: f64 = 0.8;
/// A title so many albums share says nothing of any two of them ("Greatest Hits").
const TOO_MANY: usize = 80;

fn both(a: &str, b: &str) -> String {
    if a < b { format!("{a}\n{b}") } else { format!("{b}\n{a}") }
}

/// What the person said of two albums.
#[derive(Default)]
pub struct Said {
    one: Vec<(String, String)>,
    two: HashSet<String>,
}

impl Said {
    /// Whether any album of one was said to be another than any of the other (`also`: what was made one with it).
    fn are_two<'a>(&self, a: impl Iterator<Item = &'a str> + Clone, b: impl Iterator<Item = &'a str> + Clone) -> bool {
        !self.two.is_empty() && a.into_iter().any(|x| b.clone().any(|y| self.two.contains(&both(x, y))))
    }
}

pub fn said(conn: &Connection) -> Said {
    let rows: Vec<(String, String)> =
        conn.prepare("SELECT kind, key FROM music_lookups WHERE kind IN ('album-one', 'album-two') ORDER BY key").and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default();
    let mut out = Said::default();
    for (kind, key) in rows {
        if kind == TWO {
            out.two.insert(key);
        } else if let Some((a, b)) = key.split_once('\n') {
            out.one.push((a.to_string(), b.to_string()));
        }
    }
    out
}

/// Which albums are one, by their places in `keys`: those that share a sure match (`groups`), unless the person said
/// they are two, and those the person joined. Only the lists of two or more.
pub fn sets(keys: &[(usize, &str)], groups: &HashMap<String, String>, said: &Said) -> Vec<Vec<usize>> {
    let mut sets: Vec<Vec<(usize, &str)>> = vec![];
    let mut of_group: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, key) in keys {
        let group = groups.get(*key).map(String::as_str);
        let same = group.and_then(|g| of_group.get(g)).into_iter().flatten().copied().find(|s| !said.are_two(sets[*s].iter().map(|k| k.1), std::iter::once(*key)));
        match same {
            Some(s) => sets[s].push((*i, key)),
            None => {
                if let Some(g) = group {
                    of_group.entry(g).or_default().push(sets.len());
                }
                sets.push(vec![(*i, key)]);
            }
        }
    }
    for (a, b) in &said.one {
        let with = |key: &str| sets.iter().enumerate().filter(|(_, s)| s.iter().any(|k| k.1 == key)).map(|(at, _)| at).collect::<Vec<_>>();
        // Several albums may go by one key (compilations of one name): then it is not known which was meant
        let (into, from) = match (with(a).as_slice(), with(b).as_slice()) {
            ([x, y], _) if a == b => (*x, *y),
            ([x], [y]) if x != y => (*x.min(y), *x.max(y)),
            _ => continue,
        };
        let more = std::mem::take(&mut sets[from]);
        sets[into].extend(more);
    }
    sets.into_iter().filter(|s| s.len() > 1).map(|s| s.into_iter().map(|k| k.0).collect()).collect()
}

fn write(conn: &Connection, kind: &str, not: &str, a: &str, b: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM music_lookups WHERE kind = ?1 AND key = ?2", [not, &both(a, b)])?;
    conn.execute("INSERT OR REPLACE INTO music_lookups(kind, key, state, tried_at) VALUES (?1, ?2, ?1, ?3)", params![kind, both(a, b), db::now()]).map(|_| ())
}

/// "Join them".
pub fn join(conn: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    write(conn, ONE, TWO, a, b)
}

/// "They are two": never pointed out again.
pub fn two(conn: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    write(conn, TWO, ONE, a, b)
}

/// Undo of `join`.
pub fn part(conn: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM music_lookups WHERE kind = ?1 AND key = ?2", [ONE, &both(a, b)]).map(|_| ())
}

/// What was said of albums that are in the library no more is let go.
pub fn prune(conn: &Connection, here: &HashSet<String>) {
    let said = said(conn);
    let one = said.one.iter().map(|(a, b)| (ONE, both(a, b)));
    for (kind, key) in one.chain(said.two.iter().map(|k| (TWO, k.clone()))).filter(|(_, key)| !key.split('\n').all(|k| here.contains(k))) {
        let _ = conn.execute("DELETE FROM music_lookups WHERE kind = ?1 AND key = ?2", [kind, &key]);
    }
}

/// Two albums that are probably one; joined, `to` takes the songs of `from` (`merge_matched`: the one with the most).
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub from: Of,
    pub to: Of,
    /// How many of the smaller one's songs the other has too.
    pub shared: usize,
}

/// An album by its id of this session, and by what the answer is kept under.
#[derive(Debug, Clone, PartialEq)]
pub struct Of {
    pub id: String,
    pub key: String,
}

/// An album as it is held beside another.
struct Held<'a> {
    album: &'a LibAlbum,
    artist: String,
    /// Its title without what was added to it, and the same folded.
    clean: String,
    plain: String,
    year: Option<u32>,
    another: BTreeSet<String>,
    songs: Vec<(String, f64)>,
}

impl<'a> Held<'a> {
    fn of(album: &'a LibAlbum, tracks: &HashMap<&str, &LibTrack>) -> Held<'a> {
        let cleaned = names::clean(&crate::albums::album_plain(&album.title));
        Held {
            artist: name_key(&album.artist),
            plain: name_key(&cleaned.name),
            year: cleaned.year.or(album.year),
            clean: cleaned.name,
            another: parse::words(&album.title).into_iter().filter(|w| ANOTHER.contains(&w.as_str())).collect(),
            songs: album.track_ids.iter().filter_map(|id| tracks.get(id.as_str())).map(|t| (name_key(&song_plain(&t.title)), t.duration)).collect(),
            album,
        }
    }

    fn keys(&self) -> impl Iterator<Item = &'a str> + Clone {
        std::iter::once(self.album.key.as_str()).chain(self.album.also.iter().map(String::as_str))
    }

    /// How many songs both have, by name and length. `unknown`: a length that is not known fits any.
    fn shared(&self, other: &Held, unknown: bool) -> usize {
        let mut left: Vec<&(String, f64)> = other.songs.iter().collect();
        let fits = |a: f64, b: f64| if a <= 0.0 || b <= 0.0 { unknown } else { (a - b).abs() <= 10.0 };
        self.songs.iter().filter(|(title, secs)| left.iter().position(|(t, s)| t == title && fits(*s, *secs)).map(|at| left.swap_remove(at)).is_some()).count()
    }
}

/// Whether two albums are probably one by their names and songs. Another year, a name that is only close, and another
/// artist all want the songs to say so too: half of the smaller album's, and two at least.
fn alike(a: &Held, b: &Held) -> bool {
    if a.another != b.another {
        return false;
    }
    let by_one = !a.artist.is_empty() && a.artist == b.artist;
    let named = a.plain == b.plain;
    if by_one && named && !a.year.zip(b.year).is_some_and(|(x, y)| x != y) {
        return true;
    }
    let small = a.songs.len().min(b.songs.len());
    let shared = a.shared(b, by_one);
    shared * 2 >= small && shared >= small.clamp(1, 2) && (named || (by_one && (names::closeness(&a.clean, &b.clean) >= CLOSE || names::begins(&a.clean, &b.clean))))
}

/// The albums that are probably one and are still two: taken for one album of MusicBrainz's by matches that are not all
/// sure, or alike in name and songs. Never two that are surely two albums at MusicBrainz, or that the person said are two.
pub fn pairs(conn: &Connection, lib: &Library) -> Vec<Pair> {
    let taken: HashMap<String, (String, bool)> = conn
        .prepare(&format!("SELECT l.key, l.external_id, {} FROM music_lookups l WHERE l.kind = 'album' AND l.external_id IS NOT NULL AND l.state IN ('matched', 'chosen')", crate::music_lookup::SURE))
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect())
        .unwrap_or_default();
    let said = said(conn);
    let tracks: HashMap<&str, &LibTrack> = lib.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let all: Vec<Held> = lib.albums.iter().filter(|a| !a.title.trim().is_empty()).map(|a| Held::of(a, &tracks)).collect();
    let mut with_key: HashMap<&str, usize> = HashMap::new();
    // Whom to hold beside whom: who share an artist, a title, or a match
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, h) in all.iter().enumerate() {
        for key in h.keys().collect::<HashSet<_>>() {
            *with_key.entry(key).or_default() += 1;
        }
        if !h.artist.is_empty() {
            buckets.entry(format!("a {}", h.artist)).or_default().push(i);
        }
        buckets.entry(format!("t {}", h.plain)).or_default().push(i);
        for group in h.keys().filter_map(|k| taken.get(k)).map(|t| &t.0).collect::<HashSet<_>>() {
            buckets.entry(format!("g {group}")).or_default().push(i);
        }
    }
    let mut near: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (_, list) in buckets.iter().filter(|(name, list)| list.len() <= TOO_MANY || name.starts_with("a ")) {
        near.extend(list.iter().enumerate().flat_map(|(at, i)| list[at + 1..].iter().map(move |j| (*i, *j))));
    }
    let groups = |h: &Held, sure: bool| -> HashSet<&str> { h.keys().filter_map(|k| taken.get(k)).filter(|t| t.1 || !sure).map(|t| t.0.as_str()).collect() };
    let mut out: Vec<(String, Pair)> = near
        .into_iter()
        .map(|(i, j)| (&all[i], &all[j]))
        // An answer is kept by the albums' keys: only where those tell which are meant (`sets`)
        .filter(|(a, b)| if a.album.key == b.album.key { with_key[a.album.key.as_str()] == 2 } else { with_key[a.album.key.as_str()] == 1 && with_key[b.album.key.as_str()] == 1 })
        .filter(|(a, b)| !said.are_two(a.keys(), b.keys()))
        .filter(|(a, b)| {
            let (x, y) = (groups(a, true), groups(b, true));
            x.is_empty() || y.is_empty() || !x.is_disjoint(&y)
        })
        .filter(|(a, b)| !groups(a, false).is_disjoint(&groups(b, false)) || alike(a, b))
        .map(|(a, b)| {
            let (from, to) = if b.album.track_ids.len() > a.album.track_ids.len() { (a, b) } else { (b, a) };
            let of = |h: &Held| Of { id: h.album.id.clone(), key: h.album.key.clone() };
            (format!("{} {}", to.artist, to.plain), Pair { from: of(from), to: of(to), shared: from.shared(to, true) })
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|p| p.1).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Commands

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub key: String,
    /// Its id of this session, for its cover.
    pub album_id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub songs: usize,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Alike {
    pub from: Side,
    pub to: Side,
    pub shared: usize,
}

/// The pairs as the window lists them. What is hidden (Settings → Privacy) is not in the library it is given, so
/// nothing of it is told.
#[tauri::command]
pub async fn music_album_alike(app: AppHandle) -> Result<Vec<Alike>, String> {
    let lib = crate::library::library_get(app.clone()).await?;
    let side = |of: &Of| {
        let a = lib.albums.iter().find(|a| a.id == of.id && a.key == of.key)?;
        Some(Side { key: a.key.clone(), album_id: a.id.clone(), title: a.title.clone(), artist: a.artist.clone(), year: a.year, songs: a.track_ids.len() })
    };
    Ok(crate::music_work::album_pairs(&app, None).into_iter().filter_map(|p| Some(Alike { from: side(&p.from)?, to: side(&p.to)?, shared: p.shared })).collect())
}

/// Writes an answer, and reads the library again before the window is told: which albums are left is found with it.
async fn answer(app: AppHandle, a: String, b: String, write: fn(&Connection, &str, &str) -> rusqlite::Result<()>) -> Result<(), String> {
    crate::library::ensure_ready(&app)?;
    {
        let db = app.state::<db::Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        write(&tx, &a, &b).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    crate::music_work::album_pairs(&app, Some((&a, &b)));
    crate::music_work::announce(&app);
    crate::library::library_get(app).await?;
    Ok(())
}

/// "Join them": one album from now on, with one of each song.
#[tauri::command]
pub async fn music_album_join(app: AppHandle, a: String, b: String) -> Result<(), String> {
    answer(app, a, b, join).await
}

/// Undo of `music_album_join`.
#[tauri::command]
pub async fn music_album_part(app: AppHandle, a: String, b: String) -> Result<(), String> {
    answer(app, a, b, part).await
}

/// "They are two".
#[tauri::command]
pub async fn music_album_two(app: AppHandle, a: String, b: String) -> Result<(), String> {
    crate::library::ensure_ready(&app)?;
    two(&*app.state::<db::Db>().conn()?, &a, &b).map_err(|e| e.to_string())?;
    crate::music_work::album_pairs(&app, Some((&a, &b)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::from_db;

    /// Albums as (artist, title, their songs): each in a folder of its own, every song three minutes and a bit long.
    fn library(albums: &[(&str, &str, &[&str])]) -> Connection {
        let conn = db::memory();
        conn.execute_batch("INSERT INTO places(id, path, created_at) VALUES (1, 'D:/M', 1);").unwrap();
        let mut id = 0;
        for (at, (artist, album, songs)) in albums.iter().enumerate() {
            for (n, title) in songs.iter().enumerate() {
                id += 1;
                conn.execute("INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (?1, 1, ?2, 1, 1, 'audio', 1, 1)", params![id, format!("D:/M/{at}/{:02}.mp3", n + 1)]).unwrap();
                conn.execute(
                    "INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms, tags_read) VALUES (?1, ?2, ?3, ?3, ?4, ?5, 200000, 1)",
                    params![id, title, artist, album, n as i64 + 1],
                )
                .unwrap();
            }
        }
        conn
    }

    fn found(conn: &Connection) -> Vec<String> {
        let (lib, _) = from_db(conn).unwrap();
        let title = |of: &Of| lib.albums.iter().find(|a| a.id == of.id).unwrap().title.clone();
        pairs(conn, &lib).iter().map(|p| format!("{} > {} ({})", title(&p.from), title(&p.to), p.shared)).collect()
    }

    fn matched(conn: &Connection, key: &str, group: &str, look: bool) {
        conn.execute("INSERT OR REPLACE INTO music_lookups(kind, key, state, external_id, tried_at, look) VALUES ('album', ?1, 'matched', ?2, 5, ?3)", params![key, group, look]).unwrap();
    }

    const SONGS: &[&str] = &["All I Want", "Carey", "River"];

    #[test]
    fn albums_that_are_probably_one_are_pointed_out() {
        let conn = library(&[
            ("Joni Mitchell", "Hejira", SONGS),
            ("Joni Mitchell", "Hejira 10'' LP", &["Carey"]),
            ("Joni Mitchell", "Hejirra", &["Carey", "River"]),
        ]);
        // The one with the most songs is kept
        assert_eq!(found(&conn), ["Hejira 10'' LP > Hejira (1)", "Hejirra > Hejira (2)", "Hejira 10'' LP > Hejirra (1)"], "one word written wrong, and what was added to a name");
    }

    #[test]
    fn a_name_that_is_not_the_same_wants_the_songs_to_agree() {
        // A concert, another volume, a typo over other songs, a longer name over other songs
        let conn = library(&[
            ("Nico", "Chelsea Girl", SONGS),
            ("Nico", "Chelsea Girl (Live)", SONGS),
            ("Nico", "Desertshore Volume 1", SONGS),
            ("Nico", "Desertshore Volume 2", SONGS),
            ("Nico", "Chelsae Girl", &["One", "Two"]),
            ("Nico", "Chelsea Girl Remembered", &["Three", "Four"]),
        ]);
        assert!(found(&conn).is_empty(), "{:?}", found(&conn));
        // One title by two artists is one album only when the songs are the same
        let conn = library(&[("Nick Cave", "Tender Prey", SONGS), ("Nick Cave & The Bad Seeds", "Tender Prey", SONGS), ("Queen", "Greatest Hits", &["One", "Two"]), ("Abba", "Greatest Hits", &["Three", "Four"])]);
        assert_eq!(found(&conn), ["Tender Prey > Tender Prey (3)"]);
    }

    #[test]
    fn a_match_that_is_not_sure_points_two_albums_out_and_two_sure_ones_never() {
        let conn = library(&[("Joni Mitchell", "Blue", SONGS), ("Joni Mitchell", "The Blue Record", &["Other"])]);
        assert!(found(&conn).is_empty());
        matched(&conn, "joni mitchell|blue", "g1", false);
        matched(&conn, "joni mitchell|the blue record", "g1", true);
        assert_eq!(found(&conn), ["The Blue Record > Blue (0)"]);
        // Both sure: one album by itself, nothing to ask
        matched(&conn, "joni mitchell|the blue record", "g1", false);
        assert_eq!((from_db(&conn).unwrap().0.albums.len(), found(&conn).len()), (1, 0));
        // Two albums at MusicBrainz, whatever they are called here
        let conn = library(&[("Joni Mitchell", "Blue", SONGS), ("Joni Mitchell", "Blue 10'' LP", SONGS)]);
        assert_eq!(found(&conn).len(), 1);
        matched(&conn, "joni mitchell|blue", "g1", false);
        let lp = from_db(&conn).unwrap().0.albums.iter().map(|a| a.key.clone()).find(|k| k != "joni mitchell|blue").unwrap();
        matched(&conn, &lp, "g2", false);
        assert!(found(&conn).is_empty());
    }

    #[test]
    fn joined_they_are_one_until_it_is_taken_back_and_two_stay_two() {
        let conn = library(&[("Joni Mitchell", "Blue", SONGS), ("Joni Mitchell", "Blue 10'' LP", &["Carey", "My Old Man"])]);
        let keys: Vec<String> = from_db(&conn).unwrap().0.albums.iter().map(|a| a.key.clone()).collect();
        let (a, b) = (keys[0].as_str(), keys[1].as_str());
        join(&conn, a, b).unwrap();
        let (lib, _) = from_db(&conn).unwrap();
        // One of each song: "Carey" is there once
        assert_eq!((lib.albums.len(), lib.albums[0].title.as_str(), lib.albums[0].track_ids.len(), lib.albums[0].also.len()), (1, "Blue", 4, 1));
        assert!(pairs(&conn, &lib).is_empty());
        // It lasts while both are in the library
        prune(&conn, &keys.iter().cloned().collect());
        assert_eq!(from_db(&conn).unwrap().0.albums.len(), 1);
        part(&conn, b, a).unwrap();
        assert_eq!((from_db(&conn).unwrap().0.albums.len(), found(&conn).len()), (2, 1));
        two(&conn, a, b).unwrap();
        assert!(found(&conn).is_empty());
        // Even when both are found to be one album later
        matched(&conn, a, "g1", false);
        matched(&conn, b, "g1", false);
        assert_eq!((from_db(&conn).unwrap().0.albums.len(), found(&conn).len()), (2, 0));
        prune(&conn, &[a.to_string()].into());
        assert_eq!(from_db(&conn).unwrap().0.albums.len(), 1, "what was said of an album that is gone is let go");
    }

    #[test]
    fn albums_of_one_key_are_joined_only_when_it_is_plain_which_are_meant() {
        let said = |one: &[(&str, &str)]| Said { one: one.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), two: HashSet::new() };
        let none = HashMap::new();
        assert_eq!(sets(&[(0, "x"), (1, "x"), (2, "y")], &none, &said(&[("x", "x")])), [[0, 1]]);
        assert!(sets(&[(0, "x"), (1, "x"), (2, "x")], &none, &said(&[("x", "x")])).is_empty());
        assert!(sets(&[(0, "x"), (1, "x"), (2, "y")], &none, &said(&[("x", "y")])).is_empty());
        assert!(sets(&[(0, "x"), (1, "x")], &none, &said(&[("x", "y")])).is_empty());
        // Joined one after the other
        assert_eq!(sets(&[(0, "x"), (1, "y"), (2, "z")], &none, &said(&[("x", "y"), ("y", "z")])), [[0, 1, 2]]);
    }
}
