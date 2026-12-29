use tauri::{DragDropEvent, Manager, RunEvent, WindowEvent};

mod albums;
#[cfg(debug_assertions)]
mod bridge;
mod album_covers;
pub mod art;
pub mod cache;
mod categories;
mod choices;
pub mod corrections;
pub mod covers;
pub mod db;
pub mod details;
pub mod edits;
mod engine;
mod focus;
pub mod filters;
pub mod frames;
mod formats;
pub mod history;
mod host;
pub mod playlists;
pub mod import;
pub mod library;
pub mod lookup;
pub mod matching;
pub mod musicbrainz;
pub mod online;
pub mod online_work;
mod look;
mod music_edits;
mod music_groups;
mod music_lookup;
mod music_score;
mod music_tags;
mod music_work;
mod names;
mod numbering;
mod open;
mod clips;
mod organise;
pub mod parse;
mod people;
pub mod perf;
pub mod picks;
pub mod probe;
pub mod relink;
mod removed;
mod saved;
mod score;
mod scrub;
pub mod search;
mod tech;
pub mod tmdb;
pub mod privacy;
pub mod tv;
mod versions;
mod wake;
mod watchlists;
pub mod work;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    perf::born();
    let mut context = tauri::generate_context!();
    // Host mode (host/): no window is made, for a launch that starts it or one that stops it.
    let asked = host::asked_in(&std::env::args().collect::<Vec<_>>());
    let launch = asked.map(|asked| (asked, host::Launch::take(&mut context)));
    // A launch that only asks for Big Picture while the app already runs: it asks that app, and stays until it
    // closes (tv.rs), so what started it for a TV does not take the app for closed.
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        if asked.is_none() && tv::asked_in(&args) && tv::only_switches(&args) && tv::waiting::join(&context.config().identifier) {
            return;
        }
    }
    let builder = tauri::Builder::default();
    // First, so a second launch hands its files over and exits before anything else starts (spike S4).
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        if host::relayed(app, &args) {
            return;
        }
        let paths = open::paths_from_args(&args, std::path::Path::new(&cwd));
        host::show_window(app, tv::asked_in(&args), !paths.is_empty());
        open::receive(app, paths);
        if tv::asked_in(&args) {
            tv::ask(app);
        }
    }));
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        // Pictures of the cache, by their hash: the window's address for them. Off the window's thread.
        .register_asynchronous_uri_scheme_protocol(art::SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            let began = std::time::Instant::now();
            tauri::async_runtime::spawn_blocking(move || {
                let response = tauri::http::Response::builder();
                let answer = art::answer(&app, &path);
                perf::picture(&app, &path, began, answer.as_ref().map(|(bytes, _)| bytes.len()));
                responder.respond(match answer {
                    Some((bytes, mime)) => response.header("Content-Type", mime).header("Cache-Control", "public, max-age=31536000, immutable").body(bytes),
                    None => response.status(404).body(vec![]),
                }
                .unwrap_or_default());
            });
        })
        .manage(engine::Engine::default())
        .manage(library::LibraryState::default())
        .manage(db::Db::default())
        .manage(import::ImportState::default())
        .manage(open::OpenState::default())
        .manage(frames::Frames::default())
        .manage(scrub::Scrub::default())
        .manage(art::Arts::default())
        .manage(tech::Tech::default())
        .manage(music_tags::MusicTags::default())
        .manage(online_work::Lookups::default())
        .manage(musicbrainz::Covers::default())
        .manage(music_work::Music::default())
        .manage(covers::Kept::default())
        .manage(perf::Perf::default())
        .manage(wake::Wake::default())
        .manage(tv::Tv::default())
        .manage(privacy::Privacy::default())
        .manage(host::Hosting::default())
        .setup(|app| {
            // Where library.db lives; it is opened on the library's first use, not now (D16).
            if let Ok(dir) = app.path().app_data_dir() {
                app.state::<db::Db>().set_path(dir.join("library.db"));
            }
            // One budget for the work behind the pages: frames, the timeline's sheets, what is in a file, imports.
            let handle = app.handle().clone();
            app.manage(work::Scheduler::new(work::Budget::of_this_machine(), move || engine::playing(&handle)));
            // The host has no window, and so no player: the engine starts with the window, if one is opened.
            if let Some((host::Asked::Start, launch)) = launch {
                host::start(app.handle(), launch);
                #[cfg(windows)]
                tv::waiting::hold(app.handle());
                return Ok(());
            }
            // A debug build checked from a browser: no window, an engine that shows nothing; the page's IPC comes over localhost.
            #[cfg(debug_assertions)]
            if bridge::start(app.handle()) {
                engine::start_unseen(app.handle());
                return Ok(());
            }
            engine::start(app.handle());
            open::receive_launch(app.handle());
            tv::receive_launch(app.handle());
            #[cfg(windows)]
            tv::waiting::hold(app.handle());
            Ok(())
        })
        .invoke_handler(handler())
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // Files dropped from Explorer play like opened ones (Tauri's drop handler gives their paths, S4).
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    open::receive(window.app_handle(), paths.clone());
                }
                // The mini player only mirrors the main window, so closing main quits.
                // The host goes on without it.
                WindowEvent::Destroyed => {
                    if !host::window_closed(window.app_handle()) {
                        window.app_handle().exit(0);
                    }
                }
                _ => {}
            }
        })
        .build(context)
        .expect("error while running the Pastel Media Pro desktop app");
    // A host that runs was told by now (the single-instance plugin, which then ended this launch). None does, and
    // nothing was started: Tauri calls `setup` above from `run`, not from `build`.
    if asked == Some(host::Asked::Stop) {
        return;
    }
    app.run(|app, event| {
        // With no code it is the last window that closed, which does not end the host.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            if host::is_on(app) {
                api.prevent_exit();
            }
        }
    });
}

/// The commands the window may call.
fn handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        engine::engine_load,
        engine::engine_command,
        engine::engine_set,
        engine::engine_status,
        engine::engine_tracks,
        engine::engine_pick_subtitle,
        choices::choice_get,
        choices::choice_set,
        library::library_get,
        library::library_cover,
        art::library_image,
        history::history_record,
        history::history_list,
        history::history_get,
        history::history_forget,
        history::history_clear,
        history::history_mark,
        saved::saved_list,
        saved::saved_set,
        watchlists::watchlists_list,
        watchlists::watchlist_create,
        watchlists::watchlist_update,
        watchlists::watchlist_delete,
        watchlists::watchlist_set,
        clips::clip_kind_set,
        clips::extra_set,
        clips::extra_forget,
        clips::clip_page_open,
        clips::clip_folder_open,
        organise::organise_list,
        organise::label_set,
        organise::label_rename,
        organise::label_delete,
        organise::collection_create,
        organise::collection_update,
        organise::collection_delete,
        organise::collection_set,
        versions::files_split,
        versions::files_join,
        versions::files_move,
        versions::episode_apart,
        versions::version_label,
        versions::files_parts,
        focus::image_focus,
        playlists::playlists_list,
        playlists::playlist_create,
        playlists::playlist_update,
        playlists::playlist_delete,
        playlists::playlist_set,
        import::import_pick_folder,
        import::import_pick_files,
        import::import_discover,
        import::import_discover_cancel,
        import::import_start,
        import::import_jobs,
        import::import_stop,
        import::import_retry,
        import::import_dismiss,
        import::import_clear_finished,
        import::places_list,
        import::places_rescan,
        import::places_remove,
        relink::file_relink,
        relink::file_forget,
        removed::file_remove,
        removed::file_restore,
        removed::removed_list,
        relink::place_relink,
        frames::frames_want,
        scrub::scrub_want,
        cache::cache_info,
        cache::cache_set_cap,
        cache::cache_clear,
        corrections::video_mark,
        corrections::video_unmark,
        corrections::video_stand_alone,
        edits::edit_get,
        edits::edit_save,
        music_edits::music_edit_get,
        music_edits::music_edit_save,
        picks::pictures_get,
        picks::picture_preview,
        picks::picture_frames,
        picks::picture_open,
        picks::picture_pick,
        details::video_details,
        look::look_list,
        look::look_ok,
        look::title_get,
        look::episode_get,
        people::person_get,
        people::person_about,
        people::people_find,
        people::known_page_open,
        look::title_refresh,
        online_work::online_status,
        online_work::online_set_key,
        online_work::online_set_place,
        online_work::online_set_language,
        online_work::online_lookup_now,
        online_work::online_search,
        online_work::online_poster,
        online_work::online_set_match,
        musicbrainz::online_set_album_covers,
        music_work::music_set,
        music_work::music_set_place,
        music_work::music_lookup_now,
        music_work::music_album,
        music_work::music_search,
        music_work::music_set_match,
        music_work::music_editions,
        music_work::music_set_edition,
        music_work::music_look_list,
        music_work::music_look_ok,
        music_work::music_compare,
        music_work::music_found_cover,
        album_covers::album_covers_get,
        album_covers::album_cover_here,
        album_covers::album_cover_online,
        album_covers::album_cover_pick,
        open::open_launched,
        open::open_take,
        open::open_pick,
        open::open_cover,
        perf::perf_painted,
        perf::perf_report,
        wake::wake_files,
        tv::tv_state,
        tv::tv_set,
        privacy::privacy_get,
        privacy::privacy_set,
        privacy::privacy_label,
        privacy::privacy_pin,
        privacy::privacy_unlock,
        privacy::privacy_lock,
        privacy::nsfw_mark,
    ]
}
