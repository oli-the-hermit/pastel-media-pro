//! A debug-only bridge so the UI can be checked in a plain browser (the Claude desktop app's browser pane) against the
//! real Rust library and import code: the app runs without a window, and this answers the page's IPC over localhost.
//! `PASTEL_BRIDGE_PORT=<port>` starts it; release builds don't contain it. The page side is `src/devBridge.ts`, which
//! the dev server loads with `?bridge`; Vite proxies `/__bridge/` here.
//!
//! - `POST /invoke` `{ cmd, args }` → `{ ok }` or `{ err }`: the same command functions the window calls.
//! - `GET /events?after=N` → events (`import://job`, `library://changed`) and channel messages after `N`, waiting up
//!   to a few seconds for one.

use crate::{import, library};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::async_runtime::block_on as block;
use tauri::{AppHandle, Listener, Manager};

#[derive(Default)]
struct Queue {
    items: Mutex<Vec<Value>>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, mut item: Value) {
        let mut items = self.items.lock().unwrap();
        item["seq"] = json!(items.len() + 1);
        items.push(item);
        self.ready.notify_all();
    }

    fn after(&self, seq: usize) -> Vec<Value> {
        let mut items = self.items.lock().unwrap();
        if items.len() <= seq {
            items = self.ready.wait_timeout(items, Duration::from_secs(5)).unwrap().0;
        }
        items.iter().skip(seq).cloned().collect()
    }
}

/// Starts the bridge when `PASTEL_BRIDGE_PORT` is set (debug builds only). Returns whether it started.
pub fn start(app: &AppHandle) -> bool {
    let Some(port) = std::env::var("PASTEL_BRIDGE_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return false };
    let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else { return false };
    let queue = Arc::new(Queue::default());
    for name in ["import://job", "library://changed", "library://art", "scrub://ready", crate::engine::PICTURE_EVENT] {
        let q = queue.clone();
        app.listen_any(name, move |e| {
            let payload: Value = serde_json::from_str(e.payload()).unwrap_or(Value::Null);
            q.push(json!({ "kind": "event", "name": name, "payload": payload }));
        });
    }
    let app = app.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (app, queue) = (app.clone(), queue.clone());
            std::thread::spawn(move || {
                let _ = serve(stream, &app, &queue);
            });
        }
    });
    true
}

fn serve(mut stream: TcpStream, app: &AppHandle, queue: &Arc<Queue>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut length = 0;
    loop {
        let mut h = String::new();
        reader.read_line(&mut h)?;
        if h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    // A picture, as the window's own address answers it.
    if let Some(asked) = target.strip_prefix("/pmp-art/") {
        let began = std::time::Instant::now();
        let answer = crate::art::answer(app, asked);
        crate::perf::picture(app, asked, began, answer.as_ref().map(|(bytes, _)| bytes.len()));
        let (status, (bytes, mime)) = match answer {
            Some(found) => ("200 OK", found),
            None => ("404 Not Found", (vec![], "text/plain")),
        };
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nCache-Control: public, max-age=31536000, immutable\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len())?;
        return stream.write_all(&bytes);
    }
    let reply = if target.starts_with("/invoke") {
        let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let cmd = req["cmd"].as_str().unwrap_or_default().to_string();
        match dispatch(app, queue, &cmd, &req["args"]) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e }),
        }
    } else if target.starts_with("/events") {
        let after = target.split("after=").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
        Value::Array(queue.after(after))
    } else {
        json!({ "err": "unknown path" })
    };
    let text = reply.to_string();
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", text.len(), text)
}

fn arg<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null)).map_err(|e| format!("{name}: {e}"))
}

fn to_value<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// The commands the pages use, called as the window would call them.
fn dispatch(app: &AppHandle, queue: &Arc<Queue>, cmd: &str, args: &Value) -> Result<Value, String> {
    match cmd {
        "engine_load" => to_value(block(crate::engine::engine_load(app.clone(), app.state(), app.state(), arg(args, "path")?, arg(args, "start")?, arg(args, "paused")?, arg(args, "languages")?, arg(args, "lookup")?))?),
        "engine_command" => to_value(block(crate::engine::engine_command(app.state(), arg(args, "args")?))?),
        "engine_set" => to_value(block(crate::engine::engine_set(app.state(), arg(args, "name")?, arg(args, "value")?))?),
        "engine_status" => to_value(block(crate::engine::engine_status(app.state()))?),
        "engine_tracks" => to_value(block(crate::engine::engine_tracks(app.state()))?),
        "engine_pick_subtitle" => to_value(block(crate::engine::engine_pick_subtitle(app.clone(), arg(args, "title")?, arg(args, "label")?))?),
        "open_cover" => to_value(block(crate::open::open_cover(app.clone(), arg(args, "path")?))?),
        "open_pick" => to_value(block(crate::open::open_pick(app.clone(), arg(args, "title")?, arg(args, "audioLabel")?, arg(args, "videoLabel")?))?),
        "choice_get" => to_value(block(crate::choices::choice_get(app.clone(), arg(args, "path")?, arg(args, "series")?))?),
        "choice_set" => to_value(block(crate::choices::choice_set(app.clone(), arg(args, "path")?, arg(args, "series")?, arg(args, "choice")?))?),
        "library_get" => to_value(block(library::library_get(app.clone()))?),
        "library_cover" => to_value(block(library::library_cover(app.clone(), app.state(), arg(args, "albumId")?))?),
        "library_image" => to_value(block(crate::art::library_image(app.clone(), arg(args, "hash")?))?),
        "history_record" => to_value(block(crate::history::history_record(
            app.clone(),
            arg(args, "path")?,
            arg(args, "position")?,
            arg(args, "duration")?,
            arg(args, "ended")?,
            arg(args, "started")?,
        ))?),
        "history_list" => to_value(block(crate::history::history_list(app.clone()))?),
        "history_forget" => to_value(block(crate::history::history_forget(app.clone(), arg(args, "paths")?))?),
        "history_clear" => to_value(block(crate::history::history_clear(app.clone()))?),
        "history_mark" => to_value(block(crate::history::history_mark(app.clone(), arg(args, "paths")?, arg(args, "watched")?))?),
        "saved_list" => to_value(block(crate::saved::saved_list(app.clone()))?),
        "saved_set" => to_value(block(crate::saved::saved_set(app.clone(), arg(args, "kind")?, arg(args, "key")?, arg(args, "on")?))?),
        "watchlists_list" => to_value(block(crate::watchlists::watchlists_list(app.clone()))?),
        "watchlist_create" => to_value(block(crate::watchlists::watchlist_create(app.clone(), arg(args, "name")?, arg(args, "description")?))?),
        "watchlist_update" => to_value(block(crate::watchlists::watchlist_update(app.clone(), arg(args, "id")?, arg(args, "name")?, arg(args, "description")?))?),
        "watchlist_delete" => to_value(block(crate::watchlists::watchlist_delete(app.clone(), arg(args, "id")?))?),
        "watchlist_set" => to_value(block(crate::watchlists::watchlist_set(app.clone(), arg(args, "id")?, arg(args, "items")?))?),
        "clip_kind_set" => to_value(block(crate::clips::clip_kind_set(app.clone(), arg(args, "paths")?, arg(args, "kind")?))?),
        "extra_set" => to_value(block(crate::clips::extra_set(app.clone(), arg(args, "path")?, arg(args, "of")?))?),
        "extra_forget" => to_value(block(crate::clips::extra_forget(app.clone(), arg(args, "path")?))?),
        // Answers with the address and opens nothing: a check must not put a browser window on the desktop.
        "clip_page_open" => to_value(crate::clips::clip_page(app, &arg::<String>(args, "path")?)?),
        // The file that would be shown, and no folder is opened: a check never puts a window on the person's desktop.
        "clip_folder_open" => to_value(crate::clips::clip_file(app, &arg::<String>(args, "path")?)?),
        "organise_list" => to_value(block(crate::organise::organise_list(app.clone()))?),
        "label_set" => to_value(block(crate::organise::label_set(app.clone(), arg(args, "items")?, arg(args, "name")?, arg(args, "on")?))?),
        "label_rename" => to_value(block(crate::organise::label_rename(app.clone(), arg(args, "name")?, arg(args, "to")?))?),
        "label_delete" => to_value(block(crate::organise::label_delete(app.clone(), arg(args, "name")?))?),
        "collection_create" => to_value(block(crate::organise::collection_create(app.clone(), arg(args, "name")?))?),
        "collection_update" => to_value(block(crate::organise::collection_update(app.clone(), arg(args, "id")?, arg(args, "name")?, arg(args, "pinned")?))?),
        "collection_delete" => to_value(block(crate::organise::collection_delete(app.clone(), arg(args, "id")?))?),
        "collection_set" => to_value(block(crate::organise::collection_set(app.clone(), arg(args, "id")?, arg(args, "items")?, arg(args, "on")?))?),
        "files_split" => to_value(block(crate::versions::files_split(app.clone(), arg(args, "paths")?, arg(args, "together")?, arg(args, "name")?, arg(args, "year")?))?),
        "files_join" => to_value(block(crate::versions::files_join(app.clone(), arg(args, "host")?, arg(args, "paths")?))?),
        "files_move" => to_value(block(crate::versions::files_move(app.clone(), arg(args, "paths")?, arg(args, "host")?))?),
        "episode_apart" => to_value(block(crate::versions::episode_apart(app.clone(), arg(args, "paths")?, arg(args, "apart")?))?),
        "version_label" => to_value(block(crate::versions::version_label(app.clone(), arg(args, "path")?, arg(args, "text")?))?),
        "files_parts" => to_value(block(crate::versions::files_parts(app.clone(), arg(args, "paths")?, arg(args, "parts")?))?),
        "image_focus" => to_value(block(crate::focus::image_focus(app.clone(), arg(args, "hashes")?))?),
        "history_get" => to_value(block(crate::history::history_get(app.clone(), arg(args, "path")?))?),
        "playlists_list" => to_value(block(crate::playlists::playlists_list(app.clone()))?),
        "playlist_create" => to_value(block(crate::playlists::playlist_create(app.clone(), arg(args, "name")?, arg(args, "description")?))?),
        "playlist_update" => {
            to_value(block(crate::playlists::playlist_update(app.clone(), arg(args, "id")?, arg(args, "name")?, arg(args, "description")?))?)
        }
        "playlist_delete" => to_value(block(crate::playlists::playlist_delete(app.clone(), arg(args, "id")?))?),
        "playlist_set" => to_value(block(crate::playlists::playlist_set(app.clone(), arg(args, "id")?, arg(args, "paths")?))?),
        "import_pick_folder" => to_value(block(import::import_pick_folder(app.clone(), arg(args, "title")?))),
        "import_pick_files" => to_value(block(import::import_pick_files(app.clone(), arg(args, "title")?, arg(args, "audio")?, arg(args, "video")?))),
        "import_discover" => {
            // The page's Channel arrives as "__CHANNEL__:<id>"; its messages go out through the event queue.
            let id: String = arg(args, "onEvent")?;
            let id: u64 = id.trim_start_matches("__CHANNEL__:").parse().map_err(|_| "bad channel")?;
            let q = queue.clone();
            let channel = Channel::new(move |body| {
                let payload = match body {
                    InvokeResponseBody::Json(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
                    InvokeResponseBody::Raw(_) => Value::Null,
                };
                q.push(json!({ "kind": "channel", "id": id, "payload": payload }));
                Ok(())
            });
            to_value(import::import_discover(app.clone(), arg(args, "folder")?, arg(args, "files")?, channel)?)
        }
        "import_discover_cancel" => to_value(import::import_discover_cancel(app.state(), arg(args, "id")?)),
        "import_start" => to_value(import::import_start(app.clone(), arg(args, "request")?)?),
        "import_jobs" => to_value(import::import_jobs(app.state())),
        "import_stop" => to_value(import::import_stop(app.state(), arg(args, "id")?)),
        "import_retry" => to_value(import::import_retry(app.clone(), arg(args, "id")?)?),
        "import_dismiss" => to_value(import::import_dismiss(app.clone(), arg(args, "id")?)),
        "import_clear_finished" => to_value(import::import_clear_finished(app.state())),
        "places_list" => to_value(import::places_list(app.clone())?),
        "places_rescan" => to_value(import::places_rescan(app.clone(), arg(args, "placeId")?)?),
        "places_remove" => to_value(import::places_remove(app.clone(), arg(args, "placeId")?)?),
        "file_relink" => to_value(crate::relink::file_relink(app.clone(), arg(args, "path")?, arg(args, "newPath")?, arg(args, "anyway")?)?),
        "file_forget" => to_value(crate::relink::file_forget(app.clone(), arg(args, "path")?)?),
        "file_remove" => to_value(block(crate::removed::file_remove(app.clone(), arg(args, "paths")?))?),
        "file_restore" => to_value(block(crate::removed::file_restore(app.clone(), arg(args, "paths")?))?),
        "removed_list" => to_value(block(crate::removed::removed_list(app.clone()))?),
        "scrub_want" => to_value(crate::scrub::scrub_want(app.clone(), arg(args, "path")?)?),
        "frames_want" => to_value(crate::frames::frames_want(app.clone(), arg(args, "paths")?, arg(args, "show")?)?),
        "cache_info" => to_value(crate::cache::cache_info(app.clone())?),
        "cache_set_cap" => to_value(crate::cache::cache_set_cap(app.clone(), arg(args, "mb")?)?),
        "cache_clear" => to_value(crate::cache::cache_clear(app.clone())?),
        "online_set_album_covers" => to_value(block(crate::musicbrainz::online_set_album_covers(app.clone(), arg(args, "on")?))?),
        "music_set" => to_value(block(crate::music_work::music_set(app.clone(), arg(args, "on")?))?),
        "music_set_place" => to_value(block(crate::music_work::music_set_place(app.clone(), arg(args, "placeId")?, arg(args, "enabled")?))?),
        "music_lookup_now" => to_value(block(crate::music_work::music_lookup_now(app.clone()))?),
        "music_album" => to_value(block(crate::music_work::music_album(app.clone(), arg(args, "key")?))?),
        "music_search" => to_value(block(crate::music_work::music_search(app.clone(), arg(args, "title")?, arg(args, "artist")?))?),
        "music_set_match" => to_value(block(crate::music_work::music_set_match(app.clone(), arg(args, "key")?, arg(args, "external")?))?),
        "music_editions" => to_value(block(crate::music_work::music_editions(app.clone(), arg(args, "key")?))?),
        "music_set_edition" => to_value(block(crate::music_work::music_set_edition(app.clone(), arg(args, "key")?, arg(args, "release")?))?),
        "music_look_list" => to_value(block(crate::music_work::music_look_list(app.clone()))?),
        "music_look_ok" => to_value(block(crate::music_work::music_look_ok(app.clone(), arg(args, "key")?))?),
        "music_album_alike" => to_value(block(crate::album_pairs::music_album_alike(app.clone()))?),
        "music_album_join" => to_value(block(crate::album_pairs::music_album_join(app.clone(), arg(args, "a")?, arg(args, "b")?))?),
        "music_album_part" => to_value(block(crate::album_pairs::music_album_part(app.clone(), arg(args, "a")?, arg(args, "b")?))?),
        "music_album_two" => to_value(block(crate::album_pairs::music_album_two(app.clone(), arg(args, "a")?, arg(args, "b")?))?),
        "music_compare" => to_value(block(crate::music_work::music_compare(app.clone(), arg(args, "key")?))?),
        "music_found_cover" => to_value(block(crate::music_work::music_found_cover(app.clone(), arg(args, "key")?))?),
        "music_artist" => to_value(block(crate::artist_work::music_artist(app.clone(), arg(args, "name")?))?),
        "music_artist_search" => to_value(block(crate::artist_work::music_artist_search(app.clone(), arg(args, "name")?))?),
        "music_artist_set_match" => to_value(block(crate::artist_work::music_artist_set_match(app.clone(), arg(args, "name")?, arg(args, "external")?))?),
        "music_artist_look_ok" => to_value(block(crate::artist_work::music_artist_look_ok(app.clone(), arg(args, "name")?))?),
        "music_artist_look_list" => to_value(block(crate::artist_work::music_artist_look_list(app.clone()))?),
        "music_artist_join" => to_value(block(crate::artist_work::music_artist_join(app.clone(), arg(args, "from")?, arg(args, "to")?))?),
        "music_artist_part" => to_value(block(crate::artist_work::music_artist_part(app.clone(), arg(args, "joined")?))?),
        "music_artist_two" => to_value(block(crate::artist_work::music_artist_two(app.clone(), arg(args, "a")?, arg(args, "b")?))?),
        "music_artist_names" => to_value(block(crate::artist_work::music_artist_names(app.clone()))?),
        // As `known_page_open`: the address is told and nothing is opened.
        "music_artist_open" => to_value(block(crate::artist_work::artist_page(app.clone(), arg(args, "name")?))?),
        "album_covers_get" => to_value(block(crate::album_covers::album_covers_get(app.clone(), arg(args, "albumId")?))?),
        "album_cover_here" => to_value(block(crate::album_covers::album_cover_here(app.clone(), arg(args, "albumId")?, arg(args, "id")?))?),
        "album_cover_online" => to_value(block(crate::album_covers::album_cover_online(app.clone(), arg(args, "albumId")?))?),
        "album_cover_pick" => to_value(block(crate::album_covers::album_cover_pick(app.clone(), arg(args, "albumId")?, arg(args, "source")?))?),
        "online_status" => to_value(block(crate::online_work::online_status(app.clone()))?),
        "online_set_key" => to_value(block(crate::online_work::online_set_key(app.clone(), arg(args, "service")?, arg(args, "key")?))?),
        "online_set_place" => to_value(block(crate::online_work::online_set_place(app.clone(), arg(args, "placeId")?, arg(args, "enabled")?))?),
        "online_set_language" => to_value(block(crate::online_work::online_set_language(app.clone(), arg(args, "language")?))?),
        "online_lookup_now" => to_value(block(crate::online_work::online_lookup_now(app.clone()))?),
        "online_search" => to_value(block(crate::online_work::online_search(app.clone(), arg(args, "kind")?, arg(args, "query")?, arg(args, "year")?, arg(args, "page")?))?),
        "online_poster" => to_value(block(crate::online_work::online_poster(arg(args, "path")?))?),
        "video_mark" => to_value(block(crate::corrections::video_mark(app.clone(), arg(args, "files")?, arg(args, "what")?))?),
        "video_unmark" => to_value(block(crate::corrections::video_unmark(app.clone(), arg(args, "path")?))?),
        "video_stand_alone" => to_value(block(crate::corrections::video_stand_alone(app.clone(), arg(args, "path")?))?),
        "edit_get" => to_value(block(crate::edits::edit_get(app.clone(), arg(args, "what")?))?),
        "edit_save" => to_value(block(crate::edits::edit_save(app.clone(), arg(args, "what")?, arg(args, "changes")?))?),
        "music_edit_get" => to_value(block(crate::music_edits::music_edit_get(app.clone(), arg(args, "what")?))?),
        "music_edit_save" => to_value(block(crate::music_edits::music_edit_save(app.clone(), arg(args, "what")?, arg(args, "changes")?))?),
        "pictures_get" => to_value(block(crate::picks::pictures_get(app.clone(), arg(args, "what")?))?),
        "picture_preview" => to_value(block(crate::picks::picture_preview(arg(args, "role")?, arg(args, "path")?))?),
        "picture_frames" => to_value(block(crate::picks::picture_frames(app.clone(), arg(args, "what")?, arg(args, "role")?, arg(args, "moments")?))?),
        "picture_open" => to_value(block(crate::picks::picture_open(app.clone(), arg(args, "role")?, arg(args, "title")?, arg(args, "images")?))?),
        "picture_pick" => to_value(block(crate::picks::picture_pick(app.clone(), arg(args, "what")?, arg(args, "role")?, arg(args, "source")?))?),
        "video_details" => to_value(block(crate::details::video_details(app.clone(), arg(args, "path")?))?),
        "look_list" => to_value(block(crate::look::look_list(app.clone()))?),
        "look_ok" => to_value(block(crate::look::look_ok(app.clone(), arg(args, "kind")?, arg(args, "key")?))?),
        "title_get" => to_value(block(crate::look::title_get(app.clone(), arg(args, "kind")?, arg(args, "key")?))?),
        "episode_get" => to_value(block(crate::look::episode_get(app.clone(), arg(args, "path")?))?),
        "person_get" =>to_value(block(crate::people::person_get(app.clone(), arg(args, "id")?))?),
        "person_about" => to_value(block(crate::people::person_about(app.clone(), arg(args, "id")?))?),
        // The address is told and nothing is opened: a check never puts a browser window on the person's desktop.
        "known_page_open" => to_value(block(crate::people::known_page(app.clone(), arg(args, "kind")?, arg(args, "id")?))?),
        "people_find" => to_value(block(crate::people::people_find(app.clone(), arg(args, "query")?))?),
        "title_refresh" => to_value(block(crate::look::title_refresh(app.clone(), arg(args, "kind")?, arg(args, "key")?))?),
        "online_set_match" => to_value(block(crate::online_work::online_set_match(app.clone(), arg(args, "kind")?, arg(args, "key")?, arg(args, "external")?))?),
        "place_relink" => to_value(crate::relink::place_relink(app.clone(), arg(args, "placeId")?, arg(args, "folder")?)?),
        "open_launched" => Ok(json!(false)),
        "open_take" => Ok(json!({ "items": [], "joins": false })),
        "perf_painted" => {
            crate::perf::perf_painted(app.clone());
            Ok(Value::Null)
        }
        "perf_report" => Ok(crate::perf::perf_report(app.clone())),
        "wake_files" => {
            crate::wake::wake_files(app.clone(), arg(args, "paths")?);
            Ok(Value::Null)
        }
        // No window here: what was asked is kept and told back, so the page's Big Picture can be looked at.
        "tv_state" => to_value(crate::tv::tv_state(app.state())),
        "tv_set" => to_value(block(crate::tv::tv_set(app.clone(), arg(args, "on")?, arg(args, "size")?))?),
        "privacy_get" => to_value(block(crate::privacy::privacy_get(app.clone()))?),
        "privacy_set" => to_value(block(crate::privacy::privacy_set(app.clone(), arg(args, "shown")?, arg(args, "hideNsfw")?, arg(args, "line")?))?),
        "privacy_label" => to_value(block(crate::privacy::privacy_label(app.clone(), arg(args, "name")?, arg(args, "hidden")?))?),
        "privacy_pin" => to_value(block(crate::privacy::privacy_pin(app.clone(), arg(args, "current")?, arg(args, "pin")?))?),
        "privacy_unlock" => to_value(block(crate::privacy::privacy_unlock(app.clone(), arg(args, "pin")?))?),
        "privacy_lock" => to_value(block(crate::privacy::privacy_lock(app.clone()))?),
        "nsfw_mark" => to_value(block(crate::privacy::nsfw_mark(app.clone(), arg(args, "items")?, arg(args, "nsfw")?))?),
        // The window itself isn't part of the bridge; its engine shows nothing and makes no sound.
        _ if cmd.starts_with("plugin:") => Ok(Value::Null),
        _ => Err(format!("{cmd} isn't available in the browser bridge")),
    }
}
