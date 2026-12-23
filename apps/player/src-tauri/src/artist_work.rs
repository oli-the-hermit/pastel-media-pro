//! What an artist's page, "Needs a look" and Music's search ask about artists (Plan 13, step 3). Who they are is decided
//! in `artist_lookup.rs`; they are looked up behind their albums, in `music_work.rs`'s queue.

use crate::artist_lookup::{self, AlbumKind, ArtistInfo, Here, Person, Side};
use crate::db::Db;
use crate::library::{self, Library};
use crate::music_edits::{self, Joined};
use crate::music_lookup::Ctx;
use crate::music_work::{self, off, switched_on};
use crate::musicbrainz::Mb;
use serde::Serialize;
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

/// The kinds of an artist's albums, by the albums' ids in the library.
fn kinds(lib: &Library, here: &Here, of: &HashMap<String, AlbumKind>) -> HashMap<String, AlbumKind> {
    let theirs: std::collections::HashSet<&str> = here.albums.iter().map(|a| a.0.as_str()).chain(here.among.iter().map(|a| a.0.as_str())).collect();
    lib.albums.iter().filter(|a| theirs.contains(a.key.as_str())).filter_map(|a| Some((a.id.clone(), of.get(&a.key)?.clone()))).collect()
}

/// What an artist's page shows beyond their songs. One who was not asked about yet is asked first of all.
#[tauri::command]
pub async fn music_artist(app: AppHandle, name: String) -> Result<Option<ArtistInfo>, String> {
    let lib = library::library_get(app.clone()).await?;
    let (mut info, here, on) = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        let Some(here) = music_work::artist_here(&conn, &lib, &name) else { return Ok(None) };
        let mut info = artist_lookup::info(&conn, &here);
        info.kinds = kinds(&lib, &here, &artist_lookup::album_kinds(&conn));
        (info, here, switched_on(&conn))
    };
    info.on = on && here.enabled;
    if info.on && info.state.is_none() && !here.unread && !here.joint {
        music_work::ask_first(&app, here);
    }
    Ok(Some(info))
}

/// "Find it…": MusicBrainz's artists of that name. Asked only while "Look up my music" is on.
#[tauri::command]
pub async fn music_artist_search(app: AppHandle, name: String) -> Result<Vec<Person>, String> {
    library::ensure_ready(&app)?;
    if !switched_on(&*app.state::<Db>().conn()?) {
        return Err(off());
    }
    tauri::async_runtime::spawn_blocking(move || artist_lookup::search(&Mb::first(crate::online::shared()), &name).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())?
}

/// The person's own answer for an artist: MusicBrainz's id of them, or `None` for "this has no match".
#[tauri::command]
pub async fn music_artist_set_match(app: AppHandle, name: String, external: Option<String>) -> Result<(), String> {
    library::ensure_ready(&app)?;
    let work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = work.state::<Db>().another()?;
        let Some(id) = external else { return artist_lookup::remove_match(&conn, &name).map_err(|e| e.to_string()) };
        if !switched_on(&conn) {
            return Err(off());
        }
        if !library::is_mbid(&id) {
            return Err("not an id of MusicBrainz's".into());
        }
        artist_lookup::rematch(&Ctx { conn: &conn, mb: &Mb::first(crate::online::shared()) }, &name, &id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    crate::online_work::announce(&app);
    Ok(())
}

/// The person looked: it is right as it is.
#[tauri::command]
pub async fn music_artist_look_ok(app: AppHandle, name: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    artist_lookup::seen_ok(&*app.state::<Db>().conn()?, &name).map_err(|e| e.to_string())?;
    // Their facts show from now on.
    crate::online_work::announce(&app);
    Ok(())
}

/// An artist who wants a person's look.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Unsure {
    pub here: Side,
    pub person: Person,
    pub reasons: Vec<String>,
}

/// Two names that are probably one artist: `to` is the one to keep.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Alike {
    pub from: Side,
    pub to: Side,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LookList {
    pub unsure: Vec<Unsure>,
    pub alike: Vec<Alike>,
}

/// "Needs a look", for artists.
#[tauri::command]
pub async fn music_artist_look_list(app: AppHandle) -> Result<LookList, String> {
    let lib = library::library_get(app.clone()).await?;
    let here: HashMap<String, Here> = artist_lookup::gather(&lib).into_iter().map(|h| (h.key.clone(), h)).collect();
    let unsure = artist_lookup::to_look(&*app.state::<Db>().conn()?).into_iter().filter_map(|(key, person, reasons)| Some(Unsure { here: Side::of(here.get(&key)?), person, reasons })).collect();
    // What is hidden (Settings → Privacy) is not in this library, so no name of it is told
    let side = |s: &Side| here.get(&crate::albums::name_key(&s.name)).map(Side::of);
    let alike = music_work::pairs(&app, None).into_iter().filter_map(|p| Some(Alike { from: side(&p.from)?, to: side(&p.to)? })).collect();
    Ok(LookList { unsure, alike })
}

/// "Join them": `from` is called `to` from now on, as in Edit details. What Undo needs to take it back.
#[tauri::command]
pub async fn music_artist_join(app: AppHandle, from: String, to: String) -> Result<Joined, String> {
    library::ensure_ready(&app)?;
    let joined = {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let joined = music_edits::join(&tx, &from, &to).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        joined
    };
    music_work::pairs(&app, Some((&from, &to)));
    crate::online_work::announce(&app);
    // Read again before the answer: the names that are left to join are found with the library
    library::library_get(app).await?;
    Ok(joined)
}

/// Undo of `music_artist_join`.
#[tauri::command]
pub async fn music_artist_part(app: AppHandle, joined: Joined) -> Result<(), String> {
    library::ensure_ready(&app)?;
    {
        let db = app.state::<Db>();
        let mut conn = db.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        music_edits::part(&tx, &joined).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    crate::online_work::announce(&app);
    library::library_get(app).await?;
    Ok(())
}

/// "They are two".
#[tauri::command]
pub async fn music_artist_two(app: AppHandle, a: String, b: String) -> Result<(), String> {
    library::ensure_ready(&app)?;
    artist_lookup::two(&*app.state::<Db>().conn()?, &a, &b).map_err(|e| e.to_string())?;
    music_work::pairs(&app, Some((&a, &b)));
    Ok(())
}

/// The other names of the artists who are known, by the name the library has: what Music's search reads too.
#[tauri::command]
pub async fn music_artist_names(app: AppHandle) -> Result<HashMap<String, Vec<String>>, String> {
    let lib = library::library_get(app.clone()).await?;
    let mut known = artist_lookup::all_known(&*app.state::<Db>().conn()?);
    if known.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(artist_lookup::gather(&lib).into_iter().filter_map(|h| Some((h.name, known.remove(&h.key)?))).map(|(name, a)| (name, std::iter::once(a.name).chain(a.aliases).collect())).collect())
}

/// The address of an artist's page at MusicBrainz.
pub async fn artist_page(app: AppHandle, name: String) -> Result<String, String> {
    library::ensure_ready(&app)?;
    let id = artist_lookup::known_id(&*app.state::<Db>().conn()?, &name).filter(|id| library::is_mbid(id)).ok_or("this artist is not known")?;
    Ok(format!("https://musicbrainz.org/artist/{id}"))
}

/// Opens that page in the computer's own browser.
#[tauri::command]
pub async fn music_artist_open(app: AppHandle, name: String) -> Result<(), String> {
    // In Big Picture the browser would open under the window (the page does not offer it then).
    if crate::tv::is_on(&app) {
        return Err("Big Picture is on".into());
    }
    let url = artist_page(app, name).await?;
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}
