//! Who an artist here is at MusicBrainz, and what is kept of them (Plan 13, step 3, Round U). Rows of
//! `music_lookups` of the kind `artist`, by the artist's name (`albums::name_key`), and trimmed answers in
//! `music_docs` of the same kind.
//!
//! An artist is known by their albums that were matched, which tells namesakes apart; then by the ids in their files'
//! tags; then by name. One who has no album of their own here and is not plain by name is left as not found: nobody is
//! guessed. A joint name ("Blood Axis & Les Joyaux De La Princesse") is nobody by itself, unless an album that was
//! matched is by one artist of that very name ("Simon & Garfunkel").
//!
//! Here too: which two names are probably one artist ("Joni Mitchel", "Joni Mitchell"). They are only pointed out;
//! that they are two is kept as a row of the kind `two`.

use crate::albums::name_key;
use crate::db;
use crate::library::{LibTrack, Library};
use crate::music_lookup::{choose_of, doc, keep_doc, note_of, row_of, stored, Ctx, Kept, Note, Row, SURE};
use crate::music_score::{self, MySong};
use crate::musicbrainz::{Artist, Credit, Mb, Release, VARIOUS};
use crate::names;
use crate::online::Failure;
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

pub const KIND: &str = "artist";
const TWO: &str = "two";

// ---------------------------------------------------------------------------------------------------------------
// The artists of the library

/// An album by many that has songs of an artist: its key, all of its songs, and which of them are theirs.
type Among = (String, Arc<Vec<MySong>>, Vec<usize>);

/// An artist as the library has them (the window's `buildMusic` lists the same ones).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Here {
    pub key: String,
    pub name: String,
    /// Several artists the library also has by themselves, named together.
    pub joint: bool,
    /// Only named together with others: no song is by this name alone.
    pub shared: bool,
    /// Their albums by key, and whether the album is by this name alone.
    pub albums: Vec<(String, bool)>,
    pub among: Vec<Among>,
    /// The songs of their own albums and their songs without an album, by id; then the rest of their songs.
    pub own: Vec<String>,
    pub rest: Vec<String>,
    /// The id most of their own songs' tags carry.
    pub tag: Option<String>,
    /// The genres their own files name.
    pub genres: Vec<String>,
    /// Some of their files are in a folder whose music is looked up.
    pub enabled: bool,
    /// Some of their files were not read for their ids yet: they wait for that.
    pub unread: bool,
}

impl Here {
    pub fn songs(&self) -> usize {
        self.own.len() + self.rest.len()
    }
    fn has_album(&self) -> bool {
        self.albums.iter().any(|a| a.1)
    }
}

/// What stands between the names of a collaboration (the window's `BETWEEN`).
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*[/;]\s*|,\s+|\s+(?:&|\+|and|with|feat\.?|ft\.?|featuring|vs\.?|x)\s+").unwrap());

fn parts(name: &str) -> Vec<&str> {
    BETWEEN.split(name).map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// Who a name stands for besides itself: each artist of a collaboration that the library also has alone or, with a name
/// of two words or more, together with someone else. A name is never split for its "&" alone.
struct Together {
    alone: HashSet<String>,
    partners: HashMap<String, HashSet<String>>,
}

impl Together {
    fn of(named: &[&str]) -> Together {
        let mut out = Together { alone: named.iter().map(|n| name_key(n)).collect(), partners: HashMap::new() };
        let mut seen = HashSet::new();
        for name in named.iter().filter(|n| seen.insert(name_key(n))) {
            let keys: Vec<String> = parts(name).into_iter().map(name_key).collect();
            if keys.len() < 2 {
                continue;
            }
            for key in &keys {
                let mut others: Vec<&str> = keys.iter().filter(|k| *k != key).map(String::as_str).collect();
                others.sort_unstable();
                out.partners.entry(key.clone()).or_default().insert(others.join("\n"));
            }
        }
        out
    }

    fn within<'a>(&self, name: &'a str) -> Vec<&'a str> {
        let all = parts(name);
        if all.len() < 2 {
            return vec![];
        }
        let known = |p: &&str| {
            let key = name_key(p);
            self.alone.contains(&key) || (p.contains(char::is_whitespace) && self.partners.get(&key).is_some_and(|o| o.len() > 1))
        };
        all.into_iter().filter(known).collect()
    }
}

fn is_nobody(name: &str) -> bool {
    name.trim().is_empty() || names::is_filler(name) || matches!(name_key(name).as_str(), "various" | "various artists")
}

/// The artists of the library, by their key; what their tags say is filled in by `music_work.rs`.
pub fn gather(lib: &Library) -> Vec<Here> {
    let tracks: HashMap<&str, &LibTrack> = lib.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut on_an_album: HashSet<&str> = HashSet::new();
    let mut named: Vec<&str> = vec![];
    // Each album with its songs, and whether it is by many
    let mut albums = vec![];
    for a in lib.albums.iter().filter(|a| !a.title.trim().is_empty()) {
        let songs: Vec<&LibTrack> = a.track_ids.iter().filter_map(|id| tracks.get(id.as_str()).copied()).collect();
        on_an_album.extend(songs.iter().map(|t| t.id.as_str()));
        let many = a.artist.is_empty() && songs.iter().map(|t| name_key(&t.artist)).collect::<HashSet<_>>().len() > 1;
        if many {
            named.extend(songs.iter().map(|t| t.artist.as_str()));
        } else {
            named.push(&a.artist);
        }
        albums.push((a, songs, many));
    }
    let loose: Vec<&LibTrack> = lib.albums.iter().filter(|a| a.title.trim().is_empty()).flat_map(|a| a.track_ids.iter()).filter_map(|id| tracks.get(id.as_str()).copied()).filter(|t| !on_an_album.contains(t.id.as_str())).collect();
    named.extend(loose.iter().map(|t| t.artist.as_str()));
    let together = Together::of(&named);

    let mut out: BTreeMap<String, Here> = BTreeMap::new();
    let mut add = |name: &str, alone: bool, put: &mut dyn FnMut(&mut Here)| {
        if is_nobody(name) {
            return;
        }
        let key = name_key(name);
        let here = out.entry(key.clone()).or_insert_with(|| Here { key, name: name.trim().into(), shared: true, ..Default::default() });
        here.shared &= !alone;
        put(here);
    };
    for (a, songs, many) in &albums {
        if !many {
            let ids = || songs.iter().map(|t| t.id.clone());
            let within = together.within(&a.artist);
            add(&a.artist, true, &mut |h| {
                h.joint = !within.is_empty();
                h.albums.push((a.key.clone(), true));
                h.own.extend(ids());
            });
            for part in within {
                add(part, false, &mut |h| {
                    h.albums.push((a.key.clone(), false));
                    h.rest.extend(ids());
                });
            }
            continue;
        }
        let all: Arc<Vec<MySong>> = Arc::new(songs.iter().map(|t| MySong { disc: t.disc, number: t.number, title: t.title.clone(), secs: t.duration }).collect());
        for (at, t) in songs.iter().enumerate() {
            let within = together.within(&t.artist);
            let mut on = |h: &mut Here| {
                match h.among.last_mut().filter(|c| c.0 == a.key) {
                    Some(c) => c.2.push(at),
                    None => h.among.push((a.key.clone(), all.clone(), vec![at])),
                }
                h.rest.push(t.id.clone());
            };
            add(&t.artist, true, &mut |h| {
                h.joint = !within.is_empty();
                on(h);
            });
            for part in &within {
                add(part, false, &mut on);
            }
        }
    }
    for t in loose {
        let within = together.within(&t.artist);
        add(&t.artist, true, &mut |h| {
            h.joint = !within.is_empty();
            h.own.push(t.id.clone());
        });
        for part in within {
            add(part, false, &mut |h| h.rest.push(t.id.clone()));
        }
    }
    out.into_values().collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Who they are

/// A name as artists are compared: without its "The", wherever it stands.
fn plain(name: &str) -> String {
    Some(music_score::artist_name(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| name_key(name))
}

fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

fn close(a: &str, b: &str) -> bool {
    names::closeness(&names::clean(a).name, &names::clean(b).name) >= CLOSE
}

/// From how alike on two names of several words are one with a typo in it.
const CLOSE: f64 = 0.9;

/// Whether an artist goes by this name: their own, another of theirs, or their own with a typo in it.
fn goes_by(a: &Artist, name: &str) -> bool {
    same(&a.name, name) || a.aliases.iter().any(|x| same(x, name)) || close(&a.name, name)
}

/// Who their albums say an artist is.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    id: String,
    /// They are credited by the name the library has.
    named: bool,
    /// Most of their albums say so.
    most: bool,
}

/// Who an album credits as this artist, and whether by this name. An album that is theirs alone and credits only one
/// is by them, whatever it calls them.
fn credited<'a>(credits: &'a [Credit], here: &Here, alone: bool) -> Option<(&'a str, bool)> {
    let real = || credits.iter().filter(|c| !c.id.is_empty() && c.id != VARIOUS);
    if here.joint && credits.len() != 1 {
        return None;
    }
    if let Some(c) = real().find(|c| same(&c.name, &here.name)).or_else(|| real().find(|c| !here.joint && close(&c.name, &here.name))) {
        return Some((&c.id, true));
    }
    real().next().filter(|_| alone && !here.joint && credits.len() == 1).map(|c| (c.id.as_str(), false))
}

/// What the albums that were matched say. `credits`: whom an album credits, by its key; `release`: the edition of an
/// album by many, asked for only when no album of theirs says anything.
fn seen_on(here: &Here, credits: &dyn Fn(&str) -> Option<Vec<Credit>>, release: &dyn Fn(&str) -> Option<Release>) -> Option<Seen> {
    /// By id: how many albums say so, and whether one does by this name.
    type Votes = BTreeMap<String, (usize, bool)>;
    fn vote(votes: &mut Votes, found: Option<(&str, bool)>) {
        if let Some((id, named)) = found {
            let v = votes.entry(id.to_string()).or_default();
            *v = (v.0 + 1, v.1 || named);
        }
    }
    let mut votes = Votes::new();
    for (key, alone) in &here.albums {
        if let Some(c) = credits(key) {
            vote(&mut votes, credited(&c, here, *alone));
        }
    }
    if votes.is_empty() {
        for (key, songs, theirs) in &here.among {
            let Some(r) = release(key) else { continue };
            let fits = music_score::fit(songs, &r);
            vote(&mut votes, theirs.iter().filter_map(|i| Some(&r.songs[(*fits.get(*i)?)?])).find_map(|s| credited(&s.artists, here, false)));
        }
    }
    let all: usize = votes.values().map(|v| v.0).sum();
    votes.into_iter().max_by_key(|(_, v)| (v.1, v.0)).map(|(id, (n, named))| Seen { id, named, most: n * 2 > all })
}

/// Whom each album that was surely matched credits, and when it was matched.
fn sure_credits(conn: &Connection) -> HashMap<String, (Vec<Credit>, i64)> {
    conn.prepare(&format!(
        "SELECT l.key, json_extract(d.json, '$.artists'), l.tried_at FROM music_lookups l JOIN music_docs d ON d.kind = 'group' AND d.id = l.external_id AND d.lang = ''
         WHERE l.kind = 'album' AND {SURE}"
    ))
    .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, Option<String>>(1)?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(), r.get(2)?))))?.collect())
    .unwrap_or_default()
}

fn is_sure(r: &Row) -> bool {
    r.state == "chosen" || (r.state == "matched" && (!r.look || r.seen_ok))
}

fn seen_now(conn: &Connection, here: &Here) -> Option<Seen> {
    let album = |key: &str| row_of(conn, "album", key).filter(is_sure);
    let credits = |key: &str| doc::<crate::musicbrainz::Album>(conn, "group", &album(key)?.external?).map(|a| a.artists);
    let release = |key: &str| doc::<Release>(conn, "release", &album(key)?.edition?);
    seen_on(here, &credits, &release)
}

/// The artists to ask about, each with what they are known by in the queue: those not asked yet and those that got no
/// answer (the ones with albums first), then those their albums say something new of, then those that are only brought
/// up to date. What the person answered is never asked again, only brought up to date.
pub fn pending(conn: &Connection, all: Vec<Here>, now: i64) -> Vec<(String, Here)> {
    type Asked = (String, i64, Option<String>, Option<String>, Option<i64>, bool, bool);
    let asked: HashMap<String, Asked> = conn
        .prepare("SELECT key, state, tried_at, external_id, edition, refresh_at, seen_ok, look FROM music_lookups WHERE kind = 'artist'")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))).map(|m| m.flatten().collect()))
        .unwrap_or_default();
    let matched = sure_credits(conn);
    let (mut first, mut again, mut later) = (vec![], vec![], vec![]);
    for here in all.into_iter().filter(|h| h.enabled && !h.unread) {
        let seen = seen_on(&here, &|key| matched.get(key).map(|m| m.0.clone()), &|_| None).map(|s| s.id);
        let newest = here.among.iter().filter_map(|c| matched.get(&c.0)).map(|m| m.1).max().unwrap_or(0);
        // The queue lets each in once: what their albums say is part of its name, so news of it lets them in again.
        let known = format!("{KIND}\n{}\n{}\n{newest}", here.key, seen.as_deref().unwrap_or_default());
        let list = match asked.get(&here.key) {
            // A joint name is nobody until an album says so.
            None if here.joint && seen.is_none() => continue,
            None => &mut first,
            Some((state, tried_at, external, tried, refresh_at, seen_ok, look)) => match state.as_str() {
                "failed" => &mut first,
                "chosen" | "matched" if external.is_some() && *tried_at == 0 => &mut again,
                // An album says who it is: someone else, or the very one who was not sure
                "matched" if !seen_ok && seen.is_some() && seen != *tried && (*look || seen != *external) => &mut again,
                "chosen" | "matched" if external.is_some() && refresh_at.is_none_or(|at| at <= now) => &mut later,
                "none" if (seen.is_some() && seen != *tried) || newest > *tried_at => &mut again,
                _ => continue,
            },
        };
        list.push((known, here));
    }
    first.sort_by_key(|(_, h)| !h.has_album());
    first.into_iter().chain(again).chain(later).collect()
}

/// Looks one artist up and keeps what was found. `freed`: the keys of their albums that found nothing and may be asked
/// about again, now that another name of theirs is known.
pub fn artist(ctx: &Ctx, here: &Here, freed: &mut Vec<String>) -> Result<Kept, Failure> {
    let conn = ctx.conn;
    let before = row_of(conn, KIND, &here.key);
    let nothing = |tried: Option<&str>| {
        note_of(conn, KIND, &here.key, Note { state: "none", external: None, edition: tried, score: None, reasons: vec![], look: false });
        Ok(Kept::Nothing)
    };
    let fetch = |id: &str| match ctx.mb.artist(id) {
        Ok(a) => Ok(Some(a)),
        Err(Failure::NotFound) => Ok(None),
        Err(e) => Err(e),
    };
    let as_it_was = |r: &Row| -> Result<Kept, Failure> {
        let Some(id) = r.external.as_deref() else { return Ok(Kept::Nothing) };
        let found = fetch(id)?;
        if let Some(a) = &found {
            keep_doc(conn, KIND, id, a);
        }
        note_of(conn, KIND, &here.key, Note { state: &r.state, external: Some(id), edition: r.edition.as_deref(), score: r.score, reasons: r.reasons.clone(), look: r.look });
        Ok(if found.is_some() { Kept::Whole } else { Kept::Nothing })
    };
    match &before {
        Some(r) if r.state == "removed" => return Ok(Kept::Nothing),
        Some(r) if r.state == "chosen" || (r.state == "matched" && r.seen_ok) => return as_it_was(r),
        _ => {}
    }
    let seen = seen_now(conn, here);
    let tried = seen.as_ref().map(|s| s.id.clone());
    let mut keep = |id: &str, a: &Artist, reasons: Vec<&str>| {
        // An artist who is not sure and has no album of their own here is not worth a person's look.
        if !reasons.is_empty() && !here.has_album() {
            return nothing(tried.as_deref());
        }
        // Under the id that was asked for: MusicBrainz makes two artists one, and answers for both.
        keep_doc(conn, KIND, id, a);
        let look = !reasons.is_empty();
        note_of(conn, KIND, &here.key, Note { state: "matched", external: Some(id), edition: tried.as_deref(), score: None, reasons: reasons.iter().map(|r| r.to_string()).collect(), look });
        if !look && before.as_ref().and_then(|b| b.external.as_deref()) != Some(id) {
            freed.extend(free_albums(conn, here, a));
        }
        Ok(Kept::Whole)
    };
    // Someone whose name is not this one: not taken for a name that may be several people's.
    let several = parts(&here.name).len() > 1;
    if let Some(s) = &seen {
        if let Some(a) = fetch(&s.id)? {
            let fits = s.named || goes_by(&a, &here.name);
            if fits || !several {
                return keep(&s.id, &a, [(!s.most).then_some("several"), (!fits).then_some("other-name")].into_iter().flatten().collect());
            }
        }
    }
    if here.joint {
        return nothing(tried.as_deref());
    }
    if let Some(id) = here.tag.as_deref().filter(|id| *id != VARIOUS) {
        if let Some(a) = fetch(id)? {
            let fits = goes_by(&a, &here.name);
            if fits || !several {
                return keep(id, &a, if fits { vec![] } else { vec!["other-name"] });
            }
        }
    }
    if let Some(r) = before.as_ref().filter(|r| r.state == "matched") {
        return as_it_was(r);
    }
    match by_name(ctx.mb, here)? {
        Some((id, reasons)) => match fetch(&id)? {
            Some(a) => keep(&id, &a, reasons),
            None => nothing(tried.as_deref()),
        },
        None => nothing(tried.as_deref()),
    }
}

/// Who goes by a name: one of exactly that name, or one with that other name. Several, or one whose name is only
/// close, want a person's look.
fn by_name(mb: &Mb, here: &Here) -> Result<Option<(String, Vec<&'static str>)>, Failure> {
    let found = mb.search_artist(&here.name, 25)?;
    let exact: Vec<&Artist> = found.iter().filter(|a| same(&a.name, &here.name)).collect();
    let other: Vec<&Artist> = found.iter().filter(|a| a.aliases.iter().any(|x| same(x, &here.name))).collect();
    if let Some(a) = exact.first().or(other.first()) {
        let rivals = if exact.is_empty() { other.len() } else { exact.len() };
        return Ok(Some((a.id.clone(), if rivals > 1 { vec!["several"] } else { vec![] })));
    }
    if !here.has_album() {
        return Ok(None);
    }
    let alike = |a: &Artist| names::closeness(&names::clean(&a.name).name, &names::clean(&here.name).name);
    let found = mb.search_artist_words(&here.name, 25)?;
    // The first of those that are as close: MusicBrainz's own order
    let best = found.iter().map(|a| (alike(a), a)).filter(|(c, _)| *c >= CLOSE).fold(None, |best: Option<(f64, &Artist)>, x| if best.is_some_and(|b| b.0 >= x.0) { best } else { Some(x) });
    Ok(best.map(|(_, a)| (a.id.clone(), vec!["close-name"])))
}

/// Their albums that found nothing are asked about once more, by the name MusicBrainz knows them by.
fn free_albums(conn: &Connection, here: &Here, a: &Artist) -> Vec<String> {
    if same(&a.name, &here.name) {
        return vec![];
    }
    let gone = |key: &str| conn.execute("DELETE FROM music_lookups WHERE kind = 'album' AND key = ?1 AND state = 'none' AND seen_ok = 0", [key]).unwrap_or(0) > 0;
    here.albums.iter().filter(|(key, alone)| *alone && gone(key)).map(|a| a.0.clone()).collect()
}

/// The name MusicBrainz knows an artist by, when they are surely known and it is another one than this.
pub fn other_name(conn: &Connection, name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    let id = row_of(conn, KIND, &name_key(name)).filter(is_sure)?.external?;
    doc::<Artist>(conn, KIND, &id).map(|a| a.name).filter(|n| !same(n, name))
}

// ---------------------------------------------------------------------------------------------------------------
// The person's own answers

/// "Find it…": the person picked this artist of MusicBrainz's. They are fetched before anything is changed.
pub fn rematch(ctx: &Ctx, name: &str, id: &str) -> Result<(), Failure> {
    let a = ctx.mb.artist(id)?;
    let key = name_key(name);
    choose_of(ctx.conn, KIND, &key, Some(id)).map_err(stored)?;
    keep_doc(ctx.conn, KIND, id, &a);
    note_of(ctx.conn, KIND, &key, Note { state: "chosen", external: Some(id), edition: None, score: None, reasons: vec![], look: false });
    Ok(())
}

/// "This has no match": never asked about again.
pub fn remove_match(conn: &Connection, name: &str) -> Result<(), Failure> {
    choose_of(conn, KIND, &name_key(name), None).map_err(stored)
}

pub fn seen_ok(conn: &Connection, name: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE music_lookups SET seen_ok = 1 WHERE kind = ?1 AND key = ?2", params![KIND, name_key(name)]).map(|_| ())
}

/// What a person answered of an artist goes with them to the name they are given, unless that name has an answer.
pub fn follow(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    let (from, to) = (name_key(from), name_key(to));
    if from == to {
        return Ok(());
    }
    conn.execute(
        "INSERT OR REPLACE INTO music_lookups(kind, key, state, external_id, edition, tried_at, score, reasons, look, seen_ok, refresh_at)
         SELECT kind, ?2, state, external_id, edition, tried_at, score, reasons, look, seen_ok, refresh_at FROM music_lookups
         WHERE kind = 'artist' AND key = ?1 AND (state IN ('chosen', 'removed') OR seen_ok = 1)
           AND NOT EXISTS (SELECT 1 FROM music_lookups WHERE kind = 'artist' AND key = ?2 AND (state IN ('chosen', 'removed') OR seen_ok = 1 OR (state = 'matched' AND look = 0)))",
        [from, to],
    )
    .map(|_| ())
}

fn both(a: &str, b: &str) -> String {
    let (a, b) = (name_key(a), name_key(b));
    if a < b { format!("{a}\n{b}") } else { format!("{b}\n{a}") }
}

/// "They are two": never pointed out again.
pub fn two(conn: &Connection, a: &str, b: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT OR REPLACE INTO music_lookups(kind, key, state, tried_at) VALUES (?1, ?2, ?1, ?3)", params![TWO, both(a, b), db::now()]).map(|_| ())
}

/// What was kept of artists who are in the library no more is let go.
pub fn prune(conn: &Connection, here: &HashSet<&str>) {
    let keys: Vec<(String, String)> = conn.prepare("SELECT kind, key FROM music_lookups WHERE kind IN ('artist', 'two')").and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default();
    let gone: Vec<&(String, String)> = keys.iter().filter(|(_, key)| !key.split('\n').all(|k| here.contains(k))).collect();
    for (kind, key) in &gone {
        let _ = conn.execute("DELETE FROM music_lookups WHERE kind = ?1 AND key = ?2", [kind, key]);
    }
    if !gone.is_empty() {
        let _ = conn.execute("DELETE FROM music_docs WHERE kind = 'artist' AND id NOT IN (SELECT external_id FROM music_lookups WHERE kind = 'artist' AND external_id IS NOT NULL)", []);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// What the pages show

/// An answer of "Find it…", and who an unsure artist was taken for.
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    pub about: Option<String>,
    pub kind: Option<String>,
    pub country: Option<String>,
    pub area: Option<String>,
    pub begin: Option<String>,
    pub end: Option<String>,
    pub ended: bool,
}

impl From<Artist> for Person {
    fn from(a: Artist) -> Person {
        Person { id: a.id, name: a.name, about: a.about, kind: a.kind, country: a.country, area: a.area, begin: a.begin, end: a.end, ended: a.ended }
    }
}

/// MusicBrainz's artists of that name, the closest first.
pub fn search(mb: &Mb, name: &str) -> Result<Vec<Person>, Failure> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(vec![]);
    }
    let mut found = mb.search_artist(name, 25)?;
    if found.len() < 6 {
        for a in mb.search_artist_words(name, 25)? {
            if !found.iter().any(|f| f.id == a.id) {
                found.push(a);
            }
        }
    }
    let points = |a: &Artist| if same(&a.name, name) { 200 } else if a.aliases.iter().any(|x| same(x, name)) { 150 } else { (names::closeness(&a.name, name) * 100.0) as i32 };
    found.sort_by_key(|a| std::cmp::Reverse(points(a)));
    Ok(found.into_iter().take(12).map(Person::from).collect())
}

/// What is known of one artist beyond their songs.
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistInfo {
    /// As an album's (`music_lookup::AlbumInfo`).
    pub state: Option<String>,
    pub look: bool,
    pub reasons: Vec<String>,
    /// Who they were taken for.
    pub person: Option<Person>,
    /// Their files' own genres; MusicBrainz's only when the files name none.
    pub genres: Vec<String>,
    pub genres_online: bool,
    /// Several artists named together: nobody to look for.
    pub joint: bool,
    /// The kinds of their albums that were matched, by the album's id in the library.
    pub kinds: HashMap<String, AlbumKind>,
    /// Artists are looked up, and this one may be.
    pub on: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct AlbumKind {
    pub primary: Option<String>,
    pub secondary: Vec<String>,
}

pub fn info(conn: &Connection, here: &Here) -> ArtistInfo {
    let mut out = ArtistInfo { genres: here.genres.clone(), joint: here.joint, ..Default::default() };
    let Some(r) = row_of(conn, KIND, &here.key) else { return out };
    out.look = r.state == "matched" && r.look && !r.seen_ok;
    if let Some(a) = r.external.as_deref().filter(|_| matches!(r.state.as_str(), "matched" | "chosen")).and_then(|id| doc::<Artist>(conn, KIND, id).map(|a| Artist { id: id.into(), ..a })) {
        if out.genres.is_empty() && !out.look && !a.genres.is_empty() {
            (out.genres, out.genres_online) = (a.genres.clone(), true);
        }
        out.person = Some(a.into());
    }
    (out.state, out.reasons) = (Some(r.state), r.reasons);
    out
}

/// MusicBrainz's id of an artist here, sure or not.
pub fn known_id(conn: &Connection, name: &str) -> Option<String> {
    row_of(conn, KIND, &name_key(name)).filter(|r| matches!(r.state.as_str(), "matched" | "chosen"))?.external
}

/// The kinds of the albums that were matched, by their keys.
pub fn album_kinds(conn: &Connection) -> HashMap<String, AlbumKind> {
    conn.prepare(
        "SELECT l.key, json_object('primary', json_extract(d.json, '$.primary'), 'secondary', json_extract(d.json, '$.secondary')) FROM music_lookups l
         JOIN music_docs d ON d.kind = 'group' AND d.id = l.external_id AND d.lang = '' WHERE l.kind = 'album' AND l.state IN ('matched', 'chosen')",
    )
    .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))?.collect())
    .unwrap_or_default()
}

/// Every artist who is surely known, by their key, as MusicBrainz has them.
pub fn all_known(conn: &Connection) -> HashMap<String, Artist> {
    let rows: Vec<(String, String, String)> = conn
        .prepare(&format!("SELECT l.key, l.external_id, d.json FROM music_lookups l JOIN music_docs d ON d.kind = 'artist' AND d.id = l.external_id AND d.lang = '' WHERE l.kind = 'artist' AND {SURE}"))
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
        .unwrap_or_default();
    rows.into_iter().filter_map(|(key, id, json)| Some((key, Artist { id, ..serde_json::from_str::<Artist>(&json).ok()? }))).collect()
}

/// The unsure ones: their keys, who they were taken for, and why it is not sure.
pub fn to_look(conn: &Connection) -> Vec<(String, Person, Vec<String>)> {
    let rows: Vec<(String, String, Option<String>)> = conn
        .prepare("SELECT key, external_id, reasons FROM music_lookups WHERE kind = 'artist' AND state = 'matched' AND look = 1 AND seen_ok = 0 AND external_id IS NOT NULL ORDER BY key")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect())
        .unwrap_or_default();
    rows.into_iter().filter_map(|(key, id, reasons)| Some((key, doc::<Artist>(conn, KIND, &id)?.into(), crate::music_lookup::reasons_of(reasons)))).collect()
}

/// How many artists are known, and how many of them want a person's look.
pub fn counts(conn: &Connection) -> (u64, u64) {
    let of = |what: &str| conn.query_row(&format!("SELECT count(*) FROM music_lookups WHERE kind = 'artist' AND {what}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
    (of("state IN ('matched', 'chosen')"), of("state = 'matched' AND look = 1 AND seen_ok = 0 AND external_id IS NOT NULL"))
}

// ---------------------------------------------------------------------------------------------------------------
// "Same artist?"

/// Two names of the library that are probably one artist; `to` is the one to keep.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub from: Side,
    pub to: Side,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub name: String,
    pub albums: usize,
    pub songs: usize,
}

impl Side {
    pub fn of(here: &Here) -> Side {
        Side { name: here.name.clone(), albums: here.albums.len() + here.among.len(), songs: here.songs() }
    }
}

/// A word so many artists share says nothing of any two of them.
const TOO_MANY: usize = 80;

/// The names that are probably one artist: the same but for "The" or a space, a typo apart, or one of them another name
/// MusicBrainz has for the other. Never two whom MusicBrainz knows as two, never a joint name, and never two the person
/// said are two.
pub fn pairs(conn: &Connection, all: &[Here]) -> Vec<Pair> {
    let known = all_known(conn);
    let two: HashSet<String> = conn.prepare("SELECT key FROM music_lookups WHERE kind = 'two'").and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    let all: Vec<&Here> = all.iter().filter(|h| !h.joint && !h.shared).collect();
    let words: Vec<Vec<String>> = all.iter().map(|h| crate::parse::words(&h.name)).collect();
    // Whom to hold beside whom: who share a word, the start or the end of one long word, all letters, or a name
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    let mut certain: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    let pair = |a: usize, b: usize| (a.min(b), a.max(b));
    for (i, h) in all.iter().enumerate() {
        for word in words[i].iter().filter(|w| w.chars().count() >= 3) {
            buckets.entry(format!("w {word}")).or_default().push(i);
        }
        if let [one] = words[i].as_slice() {
            let letters: Vec<char> = one.chars().collect();
            if letters.len() >= 8 {
                buckets.entry(format!("a {}", letters[..4].iter().collect::<String>())).or_default().push(i);
                buckets.entry(format!("z {}", letters[letters.len() - 4..].iter().collect::<String>())).or_default().push(i);
            }
        }
        by_name.entry(plain(&h.name)).or_default().push(i);
        let letters: String = plain(&h.name).split_whitespace().collect();
        if letters.chars().count() >= 6 {
            by_name.entry(format!("= {letters}")).or_default().push(i);
        }
        if let Some(a) = known.get(&h.key) {
            if let Some(other) = by_id.insert(&a.id, i) {
                certain.insert(pair(other, i));
            }
        }
    }
    for same in by_name.values() {
        certain.extend(same.iter().enumerate().flat_map(|(at, i)| same[at + 1..].iter().map(move |j| pair(*i, *j))));
    }
    for (i, h) in all.iter().enumerate() {
        let Some(a) = known.get(&h.key) else { continue };
        for other in std::iter::once(&a.name).chain(&a.aliases) {
            certain.extend(by_name.get(&plain(other)).into_iter().flatten().filter(|j| **j != i).map(|j| pair(i, *j)));
        }
    }
    let mut maybe: BTreeSet<(usize, usize)> = BTreeSet::new();
    for near in buckets.values().filter(|b| b.len() > 1 && b.len() <= TOO_MANY) {
        maybe.extend(near.iter().enumerate().flat_map(|(at, i)| near[at + 1..].iter().map(move |j| pair(*i, *j))));
    }
    maybe.retain(|(i, j)| {
        !certain.contains(&(*i, *j))
            && match (words[*i].as_slice(), words[*j].as_slice()) {
                ([a], [b]) => a.chars().count() >= 8 && b.chars().count() >= 8 && names::near(a, b),
                (a, b) => a.len() > 1 && b.len() > 1 && names::closeness(&all[*i].name, &all[*j].name) >= CLOSE,
            }
    });
    certain.extend(maybe);
    let mut out: Vec<Pair> = certain
        .into_iter()
        .filter(|(i, j)| i != j)
        .map(|(i, j)| (all[i], all[j]))
        .filter(|(a, b)| !matches!((known.get(&a.key), known.get(&b.key)), (Some(x), Some(y)) if x.id != y.id) && !two.contains(&both(&a.name, &b.name)))
        .map(|(a, b)| {
            // The name MusicBrainz has, else the one with the most here
            let official = |h: &Here| known.get(&a.key).or(known.get(&b.key)).is_some_and(|k| name_key(&k.name) == h.key);
            let (from, to) = if (official(a), a.songs()) > (official(b), b.songs()) { (b, a) } else { (a, b) };
            Pair { from: Side::of(from), to: Side::of(to) }
        })
        .collect();
    out.sort_by_key(|p| name_key(&p.to.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;
    use crate::online::fake::Fake;
    use crate::online::Http;
    use serde_json::{json, Value};

    const JONI: &str = "a6de8ef9-b1a2-4e62-b0b7-8d7e5a1e0a11";
    const OTHER: &str = "b6de8ef9-b1a2-4e62-b0b7-8d7e5a1e0a11";
    const BAND: &str = "c6de8ef9-b1a2-4e62-b0b7-8d7e5a1e0a11";

    /// Songs as (artist, album artist, album), each with a folder of its own by album.
    fn library(songs: &[(&str, &str, &str)]) -> Connection {
        let conn = db::memory();
        conn.execute_batch(r"INSERT INTO places(id, path, created_at) VALUES (1, 'D:\M', 1);").unwrap();
        for (i, (artist, by, album)) in songs.iter().enumerate() {
            let id = i as i64 + 1;
            let n = songs[..i].iter().filter(|s| s.2 == *album).count() + 1;
            conn.execute("INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (?1, 1, ?2, 1, 1, 'audio', 1, 1)", params![id, format!(r"D:\M\{}\{n:02} {id}.mp3", if album.is_empty() { "Loose" } else { album })]).unwrap();
            conn.execute(
                "INSERT INTO tracks(file_id, title, artist, album_artist, album, track_no, duration_ms, tags_read) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 200000, 1)",
                params![id, format!("Song {n}"), artist, by, album, n as i64],
            )
            .unwrap();
        }
        conn
    }

    fn here(conn: &Connection) -> Vec<Here> {
        gather(&library::from_db(conn).unwrap().0)
    }

    fn one(conn: &Connection, name: &str) -> Here {
        here(conn).into_iter().find(|h| h.name == name).unwrap_or_else(|| panic!("{name} is not here"))
    }

    fn matched(conn: &Connection, key: &str, group: &str, credits: &[(&str, &str)]) {
        let credits: Vec<Value> = credits.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        conn.execute("INSERT OR REPLACE INTO music_lookups(kind, key, state, external_id, edition, tried_at) VALUES ('album', ?1, 'matched', ?2, ?3, 5)", params![key, group, format!("e-{group}")]).unwrap();
        conn.execute("INSERT OR REPLACE INTO music_docs(kind, id, lang, json, fetched_at) VALUES ('group', ?1, '', ?2, 1)", params![group, json!({ "id": group, "title": "x", "artists": credits, "primary": "Album" }).to_string()]).unwrap();
    }

    fn answer(id: &str, name: &str, aliases: &[&str]) -> Value {
        json!({ "id": id, "name": name, "sort-name": name, "type": "Person", "country": "CA", "area": { "name": "Canada" }, "life-span": { "begin": "1943-11-07", "ended": false },
                "disambiguation": "singer", "aliases": aliases.iter().map(|a| json!({ "name": a })).collect::<Vec<_>>(), "genres": [{ "name": "folk", "count": 2 }, { "name": "jazz", "count": 7 }] })
    }

    fn body(v: Value) -> Vec<u8> {
        v.to_string().into_bytes()
    }

    fn look_up(conn: &Connection, fake: &Fake, name: &str) -> (Result<Kept, Failure>, Vec<String>) {
        let http = Http::new();
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let mut freed = vec![];
        (artist(&Ctx { conn, mb: &mb }, &one(conn, name), &mut freed), freed)
    }

    fn row(conn: &Connection, name: &str) -> (String, Option<String>, bool, Vec<String>) {
        let r = row_of(conn, KIND, &name_key(name)).unwrap();
        (r.state, r.external, r.look, r.reasons)
    }

    #[test]
    fn the_librarys_artists_are_whom_its_albums_and_loose_songs_are_by() {
        let conn = library(&[
            ("Blood Axis", "Blood Axis", "Blot"),
            ("Blood Axis & Les Joyaux", "Blood Axis & Les Joyaux", "Absinthe"),
            ("Blood Axis & In Gowan Ring", "", ""),
            ("Waldteufel & In Gowan Ring", "", ""),
            ("Simon & Garfunkel", "Simon & Garfunkel", "Bookends"),
            ("Ella", "Various Artists", "Jazz Hits"),
            ("Nina", "Various Artists", "Jazz Hits"),
            ("Ella", "Various Artists", "Jazz Hits"),
            ("Unknown Artist", "Unknown Artist", "Tape"),
        ]);
        let all = here(&conn);
        let of = |name: &str| all.iter().find(|h| h.name == name).unwrap_or_else(|| panic!("{name}"));
        let axis = of("Blood Axis");
        assert_eq!((axis.joint, axis.shared, axis.albums.len(), axis.own.len(), axis.rest.len()), (false, false, 2, 1, 2));
        assert_eq!(axis.albums.iter().map(|a| a.1).collect::<Vec<_>>(), [true, false], "the album with someone else is theirs too, but not theirs alone");
        assert!(of("Blood Axis & Les Joyaux").joint);
        // Named only with others, with two of them: an artist, but no song is by them alone
        assert!(of("In Gowan Ring").shared && !of("In Gowan Ring").joint);
        // A band's own "&" is no sign of two
        assert!(!of("Simon & Garfunkel").joint && !all.iter().any(|h| h.name == "Garfunkel"));
        // On an album by many: which songs are theirs
        assert_eq!((of("Ella").albums.len(), of("Ella").among.len(), of("Ella").among[0].2.clone()), (0, 1, vec![0, 2]));
        assert!(!all.iter().any(|h| h.name == "Various Artists" || h.name == "Unknown Artist"));
    }

    #[test]
    fn an_artist_is_known_by_their_albums_first_whatever_their_tags_and_name_say() {
        let conn = library(&[("Joni Mitchel", "Joni Mitchel", "Blue"), ("Joni Mitchel", "Joni Mitchel", "Hejira")]);
        matched(&conn, "joni mitchel|blue", "g1", &[(JONI, "Joni Mitchell")]);
        let fake = Fake::start(vec![(&format!("/artist/{JONI}"), 200, body(answer(JONI, "Joni Mitchell", &["Roberta Joan Anderson"])))]);
        assert_eq!(look_up(&conn, &fake, "Joni Mitchel").0, Ok(Kept::Whole));
        assert_eq!(row(&conn, "Joni Mitchel"), ("matched".into(), Some(JONI.into()), false, vec![]), "a typo aside, it is that name");
        assert_eq!(fake.asked().len(), 1, "no search: {:?}", fake.asked());
        let info = info(&conn, &one(&conn, "Joni Mitchel"));
        let p = info.person.unwrap();
        assert_eq!((p.name.as_str(), p.kind.as_deref(), p.country.as_deref(), p.begin.as_deref(), p.ended), ("Joni Mitchell", Some("Person"), Some("CA"), Some("1943-11-07"), false));
        assert_eq!((info.genres, info.genres_online), (vec!["jazz".to_string(), "folk".into()], true));
        // An album that names somebody quite else: shown to the person
        let conn = library(&[("OST", "OST", "Film")]);
        matched(&conn, "ost|film", "g1", &[(JONI, "Joni Mitchell")]);
        assert_eq!(look_up(&conn, &fake, "OST").0, Ok(Kept::Whole));
        assert_eq!(row(&conn, "OST"), ("matched".into(), Some(JONI.into()), true, vec!["other-name".into()]));
        assert_eq!(counts(&conn), (1, 1));
    }

    #[test]
    fn on_an_album_by_many_an_artist_is_known_by_their_own_songs() {
        let conn = library(&[("Ella", "Various Artists", "Jazz Hits"), ("Nina", "Various Artists", "Jazz Hits")]);
        matched(&conn, "|jazz hits", "g1", &[(VARIOUS, "Various Artists")]);
        let song = |n: u32, id: &str, name: &str| json!({ "disc": 1, "position": n, "number": n.to_string(), "title": format!("Song {n}"), "length": 200_000, "artists": [{ "id": id, "name": name }] });
        let release = json!({ "edition": { "id": "e-g1", "title": "x", "discs": [2] }, "album": { "id": "g1", "title": "x", "artists": [] }, "songs": [song(1, OTHER, "Ella"), song(2, JONI, "Nina")], "credits": true });
        conn.execute("INSERT INTO music_docs(kind, id, lang, json, fetched_at) VALUES ('release', 'e-g1', '', ?1, 1)", [release.to_string()]).unwrap();
        let fake = Fake::start(vec![(&format!("/artist/{JONI}"), 200, body(answer(JONI, "Nina", &[])))]);
        assert_eq!(look_up(&conn, &fake, "Nina").0, Ok(Kept::Whole));
        assert_eq!(row(&conn, "Nina").1.as_deref(), Some(JONI));
    }

    #[test]
    fn by_name_only_one_of_that_name_is_sure_and_nobody_is_guessed() {
        let found = |list: Vec<Value>| body(json!({ "artists": list }));
        let page = |id: &str| format!("/artist/{id}");
        let fake = Fake::start(vec![("/artist/", 200, found(vec![answer(JONI, "Nico", &[]), answer(OTHER, "Nico Fidenco", &[])])), (&page(JONI), 200, body(answer(JONI, "Nico", &["Christa Päffgen"])))]);
        let conn = library(&[("Nico", "Nico", "Desertshore"), ("Mia", "Various Artists", "Hits"), ("Zoe", "Various Artists", "Hits")]);
        look_up(&conn, &fake, "Nico").0.unwrap();
        assert_eq!(row(&conn, "Nico"), ("matched".into(), Some(JONI.into()), false, vec![]));
        // Another name of theirs, and theirs alone
        fake.set("/artist/", 200, found(vec![answer(JONI, "Nico", &["Mia"])]));
        look_up(&conn, &fake, "Mia").0.unwrap();
        assert_eq!(row(&conn, "Mia").1.as_deref(), Some(JONI));
        // Two of that name: one with an album here is shown to the person, one without is left alone
        fake.set("/artist/", 200, found(vec![answer(JONI, "Zoe", &[]), answer(OTHER, "Zoe", &[])]));
        assert_eq!(look_up(&conn, &fake, "Zoe").0, Ok(Kept::Nothing));
        assert_eq!(row(&conn, "Zoe").0, "none");
        let conn = library(&[("Zoe", "Zoe", "First"), ("Joni Mitchel", "Joni Mitchel", "Blue"), ("Nobody Atall", "Nobody Atall", "Tape")]);
        look_up(&conn, &fake, "Zoe").0.unwrap();
        assert_eq!(row(&conn, "Zoe"), ("matched".into(), Some(JONI.into()), true, vec!["several".into()]));
        assert!(info(&conn, &one(&conn, "Zoe")).genres.is_empty(), "nothing is said of one who is not sure");
        assert_eq!(other_name(&conn, "Zoe"), None);
        // A name with a typo is asked for by its words
        fake.set("/artist/", 200, found(vec![answer(OTHER, "Joni James", &[]), answer(JONI, "Joni Mitchell", &[])]));
        look_up(&conn, &fake, "Joni Mitchel").0.unwrap();
        assert_eq!(row(&conn, "Joni Mitchel"), ("matched".into(), Some(JONI.into()), true, vec!["close-name".into()]));
        assert_eq!(look_up(&conn, &fake, "Nobody Atall").0, Ok(Kept::Nothing));
        // The person says it is right; from then on it is only brought up to date
        seen_ok(&conn, "Zoe").unwrap();
        let before = fake.asked().len();
        look_up(&conn, &fake, "Zoe").0.unwrap();
        assert_eq!((fake.asked().len() - before, row_of(&conn, KIND, "zoe").unwrap().seen_ok), (1, true));
    }

    #[test]
    fn a_tags_id_is_taken_and_a_joint_name_is_nobody() {
        let conn = library(&[("Joni", "Joni", "Blue"), ("Joni & Ella", "Joni & Ella", "Duets"), ("Ella", "Ella", "Solo"), ("Joni feat. Nobody", "", "")]);
        let fake = Fake::start(vec![(&format!("/artist/{JONI}"), 200, body(answer(JONI, "Joni Mitchell", &["Joni"])))]);
        let http = Http::new();
        let mb = Mb { http: &http, base: fake.url.clone(), pause: &|| {} };
        let ctx = Ctx { conn: &conn, mb: &mb };
        artist(&ctx, &Here { tag: Some(JONI.into()), ..one(&conn, "Joni") }, &mut vec![]).unwrap();
        assert_eq!(row(&conn, "Joni"), ("matched".into(), Some(JONI.into()), false, vec![]));
        let asked = fake.asked().len();
        assert_eq!(artist(&ctx, &Here { tag: Some(JONI.into()), ..one(&conn, "Joni & Ella") }, &mut vec![]), Ok(Kept::Nothing));
        assert_eq!(fake.asked().len(), asked, "a joint name is not asked for");
        // An album by one artist of that very name says it is one after all
        matched(&conn, "joni and ella|duets", "g1", &[(BAND, "Joni & Ella")]);
        fake.set(&format!("/artist/{BAND}"), 200, body(answer(BAND, "Joni & Ella", &[])));
        artist(&ctx, &one(&conn, "Joni & Ella"), &mut vec![]).unwrap();
        assert_eq!(row(&conn, "Joni & Ella").1.as_deref(), Some(BAND));
    }

    #[test]
    fn another_name_of_theirs_lets_their_albums_be_asked_for_again_once() {
        let conn = library(&[("LJDLP", "LJDLP", "Croix"), ("LJDLP", "LJDLP", "Blanche")]);
        conn.execute("INSERT INTO music_lookups(kind, key, state, tried_at) VALUES ('album', 'ljdlp|croix', 'none', 5), ('album', 'ljdlp|blanche', 'none', 5)", []).unwrap();
        conn.execute("UPDATE music_lookups SET seen_ok = 1 WHERE key = 'ljdlp|blanche'", []).unwrap();
        let fake = Fake::start(vec![("/artist/", 200, body(json!({ "artists": [answer(JONI, "Les Joyaux De La Princesse", &["LJDLP"])] }))), (&format!("/artist/{JONI}"), 200, body(answer(JONI, "Les Joyaux De La Princesse", &["LJDLP"])))]);
        assert_eq!(look_up(&conn, &fake, "LJDLP").1, ["ljdlp|croix"], "one the person found fine as it is stays");
        assert_eq!(other_name(&conn, "ljdlp").as_deref(), Some("Les Joyaux De La Princesse"));
        assert!(row_of(&conn, "album", "ljdlp|croix").is_none());
        // Brought up to date later: not a second time
        conn.execute("INSERT INTO music_lookups(kind, key, state, tried_at) VALUES ('album', 'ljdlp|croix', 'none', 9)", []).unwrap();
        assert!(look_up(&conn, &fake, "LJDLP").1.is_empty());
    }

    #[test]
    fn only_artists_with_news_are_queued() {
        let conn = library(&[("Nico", "Nico", "Desertshore"), ("Mia", "Various Artists", "Hits"), ("Zoe", "Various Artists", "Hits"), ("Nico & Mia", "Nico & Mia", "Duets"), ("Mia", "", "")]);
        let queue = |conn: &Connection| pending(conn, here(conn).into_iter().map(|h| Here { enabled: true, ..h }).collect(), 1000).into_iter().map(|p| p.1.name).collect::<Vec<_>>();
        assert_eq!(queue(&conn), ["Nico", "Mia", "Zoe"], "those with albums first, and no joint name");
        assert!(pending(&conn, here(&conn), 1000).is_empty(), "their folders are not looked up");
        for (name, state, id) in [("nico", "matched", Some(OTHER)), ("mia", "none", None), ("zoe", "removed", None)] {
            conn.execute("INSERT INTO music_lookups(kind, key, state, external_id, tried_at, refresh_at) VALUES ('artist', ?1, ?2, ?3, 4, 9999)", params![name, state, id]).unwrap();
        }
        assert!(queue(&conn).is_empty());
        // An album says that Nico is somebody else, and one by many was matched since Mia was asked about
        matched(&conn, "nico|desertshore", "g1", &[(JONI, "Nico")]);
        matched(&conn, "|hits", "g2", &[(VARIOUS, "Various Artists")]);
        assert_eq!(queue(&conn), ["Mia", "Nico"]);
        // The very one it was taken for, but was not sure of: asked again, to be sure
        conn.execute("UPDATE music_lookups SET external_id = ?1 WHERE key = 'nico'", [JONI]).unwrap();
        assert_eq!(queue(&conn), ["Mia"]);
        conn.execute("UPDATE music_lookups SET look = 1 WHERE key = 'nico'", []).unwrap();
        assert_eq!(queue(&conn), ["Mia", "Nico"]);
        // What the person said stays
        conn.execute("UPDATE music_lookups SET seen_ok = 1, external_id = ?1 WHERE key = 'nico'", [OTHER]).unwrap();
        assert_eq!(queue(&conn), ["Mia"]);
        // Tried with what the album says, and it led nowhere: not again
        conn.execute("UPDATE music_lookups SET seen_ok = 0, state = 'none', external_id = NULL, edition = ?1 WHERE key = 'nico'", [JONI]).unwrap();
        conn.execute("UPDATE music_lookups SET tried_at = 6 WHERE key = 'mia'", []).unwrap();
        assert!(queue(&conn).is_empty());
        // Gone from the library
        prune(&conn, &["nico"].into_iter().collect());
        assert_eq!(conn.query_row("SELECT count(*) FROM music_lookups WHERE kind = 'artist'", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn names_that_are_probably_one_artist_are_pointed_out_and_never_two_who_are_known_as_two() {
        let conn = library(&[
            ("Joni Mitchel", "Joni Mitchel", "Blue"),
            ("Joni Mitchell", "Joni Mitchell", "Hejira"),
            ("Joni Mitchell", "Joni Mitchell", "Hejira"),
            ("The Beatles", "The Beatles", "Help"),
            ("Beatles", "Beatles", "Rubber"),
            ("Radiohaed", "Radiohaed", "Kid"),
            ("Radiohead", "Radiohead", "Amnesiac"),
            ("Witch Hunt", "Witch Hunt", "One"),
            ("WitchHunt", "WitchHunt", "Two"),
            ("Prince", "Prince", "1999"),
            ("Prints", "Prints", "Paper"),
            ("Joni Mitchel & Prince", "Joni Mitchel & Prince", "Duets"),
        ]);
        let found = |conn: &Connection| pairs(conn, &here(conn)).into_iter().map(|p| format!("{} > {}", p.from.name, p.to.name)).collect::<Vec<_>>();
        let first = found(&conn);
        assert_eq!(first.len(), 4, "{first:?}");
        assert!(first.contains(&"Joni Mitchel > Joni Mitchell".to_string()), "the one with the most songs is kept: {first:?}");
        // MusicBrainz has another name for one of them, and knows two others as two
        for (key, id, name, alias) in [("prince", BAND, "Prince", "Prints"), ("beatles", JONI, "Beatles", ""), ("the beatles", OTHER, "The Beatles", "")] {
            conn.execute("INSERT INTO music_lookups(kind, key, state, external_id, tried_at) VALUES ('artist', ?1, 'matched', ?2, 5)", [key, id]).unwrap();
            conn.execute("INSERT INTO music_docs(kind, id, lang, json, fetched_at) VALUES ('artist', ?1, '', ?2, 1)", [id, &json!({ "id": id, "name": name, "aliases": [alias] }).to_string()]).unwrap();
        }
        let then = found(&conn);
        assert!(then.contains(&"Prints > Prince".to_string()) && !then.iter().any(|p| p.contains("Beatles")), "{then:?}");
        // "They are two"
        two(&conn, "Radiohead", "Radiohaed").unwrap();
        assert!(!found(&conn).iter().any(|p| p.contains("Radio")));
    }

    #[test]
    fn what_a_person_said_of_an_artist_goes_with_them_to_a_new_name() {
        let conn = db::memory();
        choose_of(&conn, KIND, "joni mitchel", Some(JONI)).unwrap();
        follow(&conn, "Joni Mitchel", "Joni Mitchell").unwrap();
        assert_eq!(row(&conn, "Joni Mitchell").1.as_deref(), Some(JONI));
        // Another's own answer is not written over
        choose_of(&conn, KIND, "ella", None).unwrap();
        follow(&conn, "Joni Mitchel", "Ella").unwrap();
        assert_eq!(row(&conn, "Ella").0, "removed");
    }
}
