//! "Choose a cover…" (Plan 13, step 2): an album's cover, picked by the person among the pictures in its folders, those
//! inside its songs, the one found online, or an image of their own.
//!
//! A pick is an edit (`album_edits`, field `music_edits::COVER`): a row that names a picture, over the automatic cover,
//! which goes on being brought up to date behind it (`covers.rs`). The picture itself is kept as the films' picked ones
//! are (`picks::keep`: origin "pick"): Clear cache leaves it, and nothing is ever written to the album's folder. What
//! is offered and not chosen is swept away like any picture nothing points at.
//!
//! The window never names a path: a picture is offered by an id made of what it is, and looked for again by it.

use crate::art;
use crate::db::Db;
use crate::library::{self, LibAlbum};
use crate::music_edits::{self, COVER};
use crate::musicbrainz;
use crate::picks::{self, Made, Source};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const ROLE: &str = "cover";
/// Pictures offered at most: a folder of scans can hold hundreds.
const MOST: usize = 60;
/// How many of the album's songs are opened for the pictures inside them.
const SONGS: usize = 40;
const PICTURES: &[&str] = &["jpg", "jpeg", "png"];
/// The folders beside the songs that hold an album's pictures: "Covers", "scans", "Artwork"…
const FOLDERS: &[&str] = &["cover", "covers", "scan", "scans", "art", "artwork", "artworks", "booklet", "images", "image", "pictures", "pics", "front", "folder"];

/// A picture that can be picked, by its id, and the file's name; none for one inside a song.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Offered {
    pub id: String,
    pub name: Option<String>,
}

/// What "Choose a cover…" opens with.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Choices {
    /// Pictures of the image cache: the one shown now, and the automatic one (the same unless `own`).
    pub current: Option<String>,
    pub automatic: Option<String>,
    pub own: bool,
    /// Where the person's own came from: "here:<id>", "online", "own".
    pub source: Option<String>,
    /// The pictures here that are neither the automatic one nor the one picked.
    pub here: Vec<Offered>,
    /// There may be one online: it is asked for by `album_cover_online`.
    pub online: bool,
}

fn id_of(what: &[u8]) -> String {
    blake3::hash(what).to_hex()[..24].to_string()
}
fn file_id(file: &Path) -> String {
    id_of(file.to_string_lossy().to_lowercase().as_bytes())
}

fn is_picture(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str())) && p.is_file()
}

/// The pictures in a folder, by name, those called a cover or a front first.
fn pictures_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_picture(p)).collect();
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    out.sort_by_cached_key(|p| (!["cover", "front", "folder"].iter().any(|w| name(p).contains(w)), name(p)));
    out
}

/// The pictures in an album's folders: beside its songs, beside its discs' folders, and in the folders for pictures there.
/// One of the library's own folders (`roots`) is only looked at when songs of the album lie right in it, and
/// a folder that holds several albums gives its pictures to each.
fn in_folders(files: &[PathBuf], roots: &HashSet<String>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec![];
    let mut add = |dir: &Path| {
        if !dirs.iter().any(|d| d == dir) {
            dirs.push(dir.to_path_buf());
        }
    };
    for f in files {
        let Some(dir) = f.parent() else { continue };
        add(dir);
        // A disc's own folder ("CD1"): the set's pictures lie beside it
        if crate::music_groups::is_disc_folder(dir) {
            if let Some(set) = dir.parent().filter(|p| !roots.contains(&crate::music_groups::folder_key(&p.to_string_lossy()))) {
                add(set);
            }
        }
    }
    let mut out = vec![];
    for dir in &dirs {
        out.extend(pictures_in(dir));
    }
    for dir in &dirs {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        inside.sort();
        for sub in inside.iter().filter(|p| p.file_name().is_some_and(|n| FOLDERS.contains(&n.to_string_lossy().to_lowercase().as_str()))) {
            out.extend(pictures_in(sub));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// The pictures inside the album's songs, each once, by the id of its bytes; `wanted`: that one alone, as it is found.
fn in_songs(files: &[PathBuf], wanted: Option<&str>) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = vec![];
    for f in files.iter().take(SONGS) {
        for bytes in library::pictures_inside(f) {
            let id = id_of(&bytes);
            if wanted.is_none_or(|w| w == id) && !out.iter().any(|p| p.0 == id) {
                out.push((id, bytes));
            }
        }
        if wanted.is_some() && !out.is_empty() {
            break;
        }
    }
    out
}

/// What is offered of what is here, in order. `without`: ids that are shown already.
fn offered(files: &[PathBuf], roots: &HashSet<String>, without: &[String]) -> Vec<Offered> {
    let folders = in_folders(files, roots).into_iter().map(|p| Offered { id: file_id(&p), name: p.file_name().map(|n| n.to_string_lossy().into_owned()) });
    let songs = in_songs(files, None).into_iter().map(|(id, _)| Offered { id, name: None });
    folders.chain(songs).filter(|o| !without.contains(&o.id)).take(MOST).collect()
}

/// Makes one of them ready to be picked; nothing when it is no longer there or is no picture.
fn made(conn: &Connection, cache: &Path, files: &[PathBuf], roots: &HashSet<String>, id: &str) -> Option<Made> {
    let img = match in_folders(files, roots).into_iter().find(|p| file_id(p) == id) {
        Some(file) => picks::decoded(&file).ok()?,
        None => image::load_from_memory(&in_songs(files, Some(id)).pop()?.1).ok()?,
    };
    picks::keep(conn, cache, ROLE, img, &format!("here:{id}"), None)
}

fn roots(conn: &Connection) -> HashSet<String> {
    conn.prepare("SELECT path FROM places")
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0)).map(|m| m.flatten().map(|p| crate::music_groups::folder_key(&p)).collect()))
        .unwrap_or_default()
}

fn source_of(conn: &Connection, hash: &str) -> Option<String> {
    conn.query_row("SELECT remote FROM images WHERE hash = ?1", [hash], |r| r.get(0)).optional().ok().flatten().flatten()
}

/// An album of the library, and the files its cover may come from.
async fn album(app: &AppHandle, album_id: &str) -> Result<(LibAlbum, Vec<PathBuf>), String> {
    let lib = library::library_get(app.clone()).await?;
    let album = lib.albums.into_iter().find(|a| a.id == album_id && !a.raw.is_empty()).ok_or("this album is not in the library")?;
    let files = library::cover_files(app, album_id);
    Ok((album, files))
}

async fn behind<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// What "Choose a cover…" opens with. Nothing is asked online here.
#[tauri::command]
pub async fn album_covers_get(app: AppHandle, album_id: String) -> Result<Choices, String> {
    let (album, files) = album(&app, &album_id).await?;
    behind(move || {
        let cache = art::images_dir(&app);
        let there = |hash: &String| cache.join(format!("{hash}.jpg")).is_file();
        let picked = album.own.get(COVER).cloned().filter(there);
        let own = crate::covers::own(&app, &files);
        let online = if own.is_some() { None } else { musicbrainz::cover_here(&app, &album.key, &album.artist, &album.title) };
        // The automatic one is among what is here: not twice.
        let mut without = vec![];
        if own.is_some() {
            without.extend(library::cover_from(&files).map(|(file, bytes)| file.map_or_else(|| id_of(&bytes), |f| file_id(&f))));
        }
        let (roots, source) = {
            let db = app.state::<Db>();
            let conn = db.conn()?;
            (roots(&conn), picked.as_deref().and_then(|hash| source_of(&conn, hash)))
        };
        without.extend(source.as_deref().and_then(|s| s.strip_prefix("here:")).map(String::from));
        let shown_online = online.is_some() || source.as_deref() == Some("online");
        let automatic = own.or(online);
        Ok(Choices { current: picked.clone().or_else(|| automatic.clone()), automatic, own: picked.is_some(), source, here: offered(&files, &roots, &without), online: !shown_online })
    })
    .await
}

/// One of the pictures here, made ready to be seen and picked.
#[tauri::command]
pub async fn album_cover_here(app: AppHandle, album_id: String, id: String) -> Result<Option<Made>, String> {
    let (_, files) = album(&app, &album_id).await?;
    behind(move || {
        let conn = app.state::<Db>().another()?;
        let roots = roots(&conn);
        Ok(made(&conn, &art::images_dir(&app), &files, &roots, &id))
    })
    .await
}

/// The cover found online, ready to be picked: the one that is here already, else asked for while "Look for missing
/// album covers" is on. Nothing when there is none, or it may not be asked for.
#[tauri::command]
pub async fn album_cover_online(app: AppHandle, album_id: String) -> Result<Option<Made>, String> {
    let (album, _) = album(&app, &album_id).await?;
    behind(move || {
        let Some(hash) = musicbrainz::cover_asked(&app, &album.key, &album.artist, &album.title) else { return Ok(None) };
        let cache = art::images_dir(&app);
        let conn = app.state::<Db>().another()?;
        // Kept again as one that can be picked: Clear cache takes what was found online.
        Ok(art::read(&cache, &hash).and_then(|(bytes, _)| image::load_from_memory(&bytes).ok()).and_then(|img| picks::keep(&conn, &cache, ROLE, img, "online", None)))
    })
    .await
}

fn pick(conn: &Connection, cache: &Path, album: &LibAlbum, source: &Source) -> Result<Option<String>, String> {
    let hash = match source {
        Source::Automatic => None,
        Source::Made { hash } => Some(picks::made(conn, cache, ROLE, hash).ok_or("picture-gone")?.0.hash),
        Source::Tmdb { .. } => return Err("an album has no pictures at TMDB".into()),
    };
    music_edits::set_cover(conn, album, hash.as_deref()).map_err(|e| e.to_string())?;
    Ok(hash)
}

/// Picks an album's cover (one made ready before), or lets go of the pick ("Use automatic").
#[tauri::command]
pub async fn album_cover_pick(app: AppHandle, album_id: String, source: Source) -> Result<(), String> {
    let (album, _) = album(&app, &album_id).await?;
    let hash = {
        let db = app.state::<Db>();
        let conn = db.conn()?;
        pick(&conn, &art::images_dir(&app), &album, &source)?
    };
    library::cover_picked(&app, &album_id, hash.as_deref());
    crate::online_work::announce(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cache, db};

    fn picture(shade: u8) -> Vec<u8> {
        art::jpeg(&image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1200, 1200, image::Rgb([shade, 10, 200]))), 90).unwrap()
    }

    #[test]
    fn the_pictures_of_an_albums_folders_are_offered_and_a_pick_outlives_clear_cache() {
        let dir = std::env::temp_dir().join(format!("pmp-album-covers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (music, images) = (dir.join("music"), dir.join("images"));
        let set = music.join("The Box");
        for folder in [set.join("CD1"), set.join("CD2"), set.join("Scans"), set.join("Lyrics"), images.clone()] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let files = vec![set.join("CD1").join("01.mp3"), set.join("CD2").join("01.mp3")];
        files.iter().for_each(|f| std::fs::write(f, b"not a song").unwrap());
        for (n, file) in [set.join("CD1").join("inlay.jpg"), set.join("Scans").join("a back.jpg"), set.join("Scans").join("Front.JPG"), set.join("Lyrics").join("page.jpg"), music.join("Another.jpg")].iter().enumerate() {
            std::fs::write(file, picture(n as u8 * 40)).unwrap();
        }
        std::fs::write(set.join("Scans").join("broken.png"), b"no picture").unwrap();
        let before: Vec<_> = walk(&music);

        let roots = HashSet::from([crate::music_groups::folder_key(&music.to_string_lossy())]);
        let list = offered(&files, &roots, &[]);
        // Beside the songs, then the set's "Scans" (the front first); not the library's own folder, nor any other
        assert_eq!(list.iter().map(|o| o.name.as_deref().unwrap()).collect::<Vec<_>>(), ["inlay.jpg", "Front.JPG", "a back.jpg", "broken.png"]);
        assert_eq!(offered(&files, &roots, &[list[0].id.clone()]).len(), 3);

        let conn = db::memory();
        let front = made(&conn, &images, &files, &roots, &list[1].id).unwrap();
        assert_eq!((front.width, front.height), (1000, 1000));
        assert!(made(&conn, &images, &files, &roots, &list[3].id).is_none(), "a broken file is none");
        assert!(made(&conn, &images, &files, &roots, "of nothing").is_none());
        let album = LibAlbum { id: "a1".into(), raw: vec!["ella\nthe box".into(), "ella\nbox".into()], ..Default::default() };
        assert_eq!(pick(&conn, &images, &album, &Source::Made { hash: front.hash.clone() }), Ok(Some(front.hash.clone())));
        assert_eq!(source_of(&conn, &front.hash), Some(format!("here:{}", list[1].id)));
        let kept = || conn.query_row("SELECT count(*) FROM album_edits WHERE field = 'cover' AND value = ?1", [&front.hash], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(kept(), 2);
        // What was only offered goes; the pick stays, through Clear cache too
        let inlay = made(&conn, &images, &files, &roots, &list[0].id).unwrap();
        conn.execute("UPDATE images SET last_used_at = 1", []).unwrap();
        assert_eq!(cache::sweep(&conn, &images), 1);
        cache::clear(&conn, &images);
        assert_eq!((images.join(format!("{}.jpg", front.hash)).is_file(), images.join(format!("{}.jpg", inlay.hash)).is_file()), (true, false));
        assert_eq!(pick(&conn, &images, &album, &Source::Made { hash: inlay.hash }), Err("picture-gone".into()));
        assert_eq!(pick(&conn, &images, &album, &Source::Automatic), Ok(None));
        assert_eq!(kept(), 0);
        assert_eq!(walk(&music), before, "the album's folder is never written to");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn walk(dir: &Path) -> Vec<(PathBuf, u64)> {
        walkdir::WalkDir::new(dir).sort_by_file_name().into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| (e.path().to_path_buf(), e.metadata().unwrap().len())).collect()
    }
}
