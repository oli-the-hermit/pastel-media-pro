//! The contract with the page, asked over the network as a browser would, of a host whose source is made up.

use super::*;
use crate::library::{AlbumSaid, LibAlbum, LibPart, LibSeries, LibTrack, LibVersion, LibVideo, Said};
use argon2::{Algorithm, Argon2, Params, Version};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

const PASSWORD: &str = "correct horse";
/// Where the made-up library's files are.
const ROOT: &str = r"D:\Media\Santa Marta";
const HASH: &str = "0123456789abcdef0123456789abcdef";
const TAILNET: &str = "pc.tail1234.ts.net";

struct Fake {
    lib: Library,
    /// What was read, and for whom.
    reads: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn read(&self, what: String, account: &Account) {
        self.reads.lock().unwrap().push(format!("{what} for {}", account.0));
    }
}

impl Source for Fake {
    fn library(&self, account: &Account) -> Result<Library, String> {
        self.read("library".into(), account);
        Ok(self.lib.clone())
    }

    fn cover(&self, account: &Account, album: &str) -> Result<Option<String>, String> {
        self.read(format!("cover {album}"), account);
        match album {
            "broken" => Err(format!(r"{ROOT}\song.flac could not be read")),
            _ => Ok((album == "a1").then(|| HASH.to_string())),
        }
    }

    fn picture(&self, account: &Account, name: &str) -> Option<(Vec<u8>, &'static str)> {
        self.read(format!("picture {name}"), account);
        match name {
            "ping" => Some((b"one point".to_vec(), "image/jpeg")),
            // Larger than what is sent in one piece.
            _ if name.starts_with(HASH) => Some((vec![7; 100_000], "image/png")),
            _ => None,
        }
    }
}

struct Served {
    port: u16,
    on: Arc<AtomicBool>,
    clock: Arc<AtomicU64>,
    reads: Arc<Mutex<Vec<String>>>,
    log: Arc<Mutex<Vec<String>>>,
    folder: PathBuf,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.on.store(false, Ordering::SeqCst);
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The cookie as a browser sends it back.
    fn cookie(&self) -> String {
        self.header("Set-Cookie").unwrap().split(';').next().unwrap().to_string()
    }
}

fn serve(lib: Library) -> Served {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let folder = std::env::temp_dir().join(format!("pmp-host-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(folder.join("web/assets")).unwrap();
    std::fs::write(folder.join("web/index.html"), "<!doctype html>the page").unwrap();
    std::fs::write(folder.join("web/assets/app one.js"), "js").unwrap();
    std::fs::write(folder.join("secret.txt"), "not for the browser").unwrap();

    let listener = server::bind(0).unwrap();
    assert!(listener.local_addr().unwrap().ip().is_loopback());
    let port = listener.local_addr().unwrap().port();
    let (reads, log, clock, on) = (Arc::<Mutex<Vec<String>>>::default(), Arc::<Mutex<Vec<String>>>::default(), Arc::<AtomicU64>::default(), Arc::new(AtomicBool::new(true)));
    let (ticks, lines) = (clock.clone(), log.clone());
    // As light as Argon2id gets: what it costs is not what is tested.
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(8, 1, 1, None).unwrap());
    let host = Host {
        source: Box::new(Fake { lib, reads: reads.clone() }),
        password: Password::with(PASSWORD, argon).unwrap(),
        names: vec![format!("127.0.0.1:{port}"), format!("localhost:{port}"), TAILNET.into()],
        page: folder.join("web"),
        sessions: Mutex::default(),
        tries: Mutex::default(),
        now: Box::new(move || Duration::from_secs(ticks.load(Ordering::SeqCst))),
        log: Box::new(move |line| lines.lock().unwrap().push(line.to_string())),
    };
    let running = on.clone();
    std::thread::spawn(move || server::run(listener, Arc::new(host), running));
    Served { port, on, clock, reads, log, folder }
}

impl Served {
    fn ask_as(&self, host: &str, method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let more: String = headers.iter().map(|(n, v)| format!("{n}: {v}\r\n")).collect();
        let host = if host.is_empty() { String::new() } else { format!("Host: {host}\r\n") };
        write!(stream, "{method} {target} HTTP/1.1\r\n{host}{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut all = vec![];
        stream.read_to_end(&mut all).unwrap();
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer");
        let head = String::from_utf8(all[..at].to_vec()).unwrap();
        let mut lines = head.split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines.map(|l| l.split_once(": ").map(|(n, v)| (n.to_string(), v.to_string())).unwrap()).collect();
        Reply { status, headers, body: all[at + 4..].to_vec() }
    }

    fn ask(&self, method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        self.ask_as(&format!("127.0.0.1:{}", self.port), method, target, headers, body)
    }

    fn log_in(&self, password: &str, headers: &[(&str, &str)]) -> Reply {
        let body = serde_json::json!({ "password": password }).to_string();
        self.ask("POST", "/api/login", &[&[("Content-Type", "application/json")], headers].concat(), &body)
    }

    fn get(&self, target: &str, cookie: &str) -> Reply {
        self.ask("GET", target, &[("Cookie", cookie)], "")
    }

    /// The status of a log-in from a device behind Tailscale Serve.
    fn try_from(&self, address: &str, password: &str) -> u16 {
        self.log_in(password, &[("X-Forwarded-For", address)]).status
    }
}

/// A file of the library, below its folder.
fn at(name: &str) -> String {
    format!(r"{ROOT}\{name}")
}

fn film(id: &str) -> LibVideo {
    LibVideo { id: id.into(), title: format!("Film {id}"), path: at(&format!("{id}.mkv")), file_name: format!("{id}.mkv"), ..Default::default() }
}

fn part(id: &str) -> LibPart {
    LibPart { id: id.into(), path: at(&format!("{id}.mkv")), file_name: format!("{id}.mkv"), ..Default::default() }
}

/// A library with a path in every place that has one, and something hidden in every place that can be.
fn library() -> Library {
    let copy = |id: &str, parts| LibVersion { id: id.into(), path: at(&format!("{id}.mkv")), file_name: format!("{id}.mkv"), parts, ..Default::default() };
    let hidden = |id: &str| LibVideo { title: format!("Hidden {id}"), private: true, ..film(id) };
    Library {
        roots: vec![ROOT.into(), r"\\nas\films".into()],
        tracks: vec![LibTrack { id: "t5".into(), title: "Salt".into(), path: at("Salt.flac"), ..Default::default() }],
        albums: vec![LibAlbum { id: "a1".into(), key: "harbors\nlow tide".into(), title: "Low Tide".into(), track_ids: vec!["t5".into()], said: Some(AlbumSaid { title: "low tide".into(), artist: "harbors".into() }), ..Default::default() }],
        movies: vec![
            LibVideo {
                versions: vec![copy("v1", vec![part("v1"), part("v2")]), copy("v3", vec![])],
                parts: vec![part("v1"), part("v2")],
                extras: vec![film("v4")],
                poster: Some(HASH.into()),
                said: Some(Said { title: "film one".into(), year: None }),
                ..film("v1")
            },
            LibVideo { extras: vec![LibVideo { title: "Hidden trailer".into(), private: true, ..film("v6") }], ..hidden("v5") },
        ],
        series: vec![
            LibSeries { id: "s0".into(), key: "dark".into(), title: "Dark".into(), episodes: vec![film("v10"), hidden("v11")], extras: vec![film("v12")], ..Default::default() },
            LibSeries { id: "s1".into(), key: "secret".into(), title: "Hidden series".into(), private: true, episodes: vec![hidden("v13")], ..Default::default() },
        ],
        ..Default::default()
    }
}

/// Every text of a JSON value, the names of its fields included.
fn texts(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(all) => all.iter().for_each(|v| texts(v, out)),
        serde_json::Value::Object(all) => all.iter().for_each(|(k, v)| {
            out.push(k.clone());
            texts(v, out);
        }),
        _ => {}
    }
}

fn texts_of(reply: &Reply) -> Vec<String> {
    let mut all = vec![];
    texts(&serde_json::from_slice(&reply.body).unwrap(), &mut all);
    all
}

#[test]
fn signed_out_only_the_page_the_log_in_and_the_log_out_answer() {
    let s = serve(library());
    for call in ["session", "library", "cover/a1", &format!("art/{HASH}"), "art/ping", "media/t/t5", "media/v/v1", "anything", ""] {
        assert_eq!(s.ask("GET", &format!("/api/{call}"), &[], "").status, 401, "{call}");
        assert_eq!(s.get(&format!("/api/{call}"), "pmp_session=made-up; pmp_session=").status, 401, "{call}");
    }
    assert_eq!(s.ask("POST", "/api/library", &[], "").status, 401);
    assert!(s.reads.lock().unwrap().is_empty(), "nothing was read for them");
    assert_eq!(s.ask("POST", "/api/logout", &[], "").status, 204);
    let page = s.ask("GET", "/", &[], "");
    assert_eq!((page.status, page.text().as_str(), page.header("Content-Type")), (200, "<!doctype html>the page", Some("text/html; charset=utf-8")));
    assert_eq!(s.ask("GET", "/assets/app%20one.js?v=1", &[], "").text(), "js");
    let head = s.ask("HEAD", "/index.html", &[], "");
    assert_eq!((head.status, head.body.len(), head.header("Content-Length")), (200, 0, Some("23")));
}

#[test]
fn the_right_password_gives_a_session_and_the_log_out_ends_it() {
    let s = serve(library());
    let reply = s.log_in(PASSWORD, &[]);
    assert_eq!(reply.status, 204);
    let (token, more) = reply.header("Set-Cookie").unwrap().strip_prefix("pmp_session=").unwrap().split_once("; ").unwrap();
    assert_eq!((token.len(), more), (43, "HttpOnly; SameSite=Strict; Path=/"));
    assert!(s.log_in(PASSWORD, &[("X-Forwarded-Proto", "https")]).header("Set-Cookie").unwrap().ends_with("; Path=/; Secure"));

    let cookie = format!("other=1; {}", reply.cookie());
    let session = s.get("/api/session", &cookie);
    assert_eq!((session.status, session.text().as_str(), session.header("Content-Type")), (200, r#"{"user":"owner"}"#, Some("application/json")));
    for call in ["session/", "library/x", "cover/", "art/", "media/t/t5", "media/v/v1", "anything", "../library", ""] {
        assert_eq!(s.get(&format!("/api/{call}"), &cookie).status, 404, "{call}");
    }
    for method in ["POST", "PUT", "DELETE", "HEAD"] {
        assert_eq!(s.ask(method, "/api/library", &[("Cookie", &cookie)], "").status, 404, "{method}");
    }

    let out = s.ask("POST", "/api/logout", &[("Cookie", &cookie)], "");
    assert_eq!((out.status, out.header("Set-Cookie")), (204, Some("pmp_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")));
    assert_eq!(s.get("/api/library", &cookie).status, 401);
}

#[test]
fn a_session_ends_after_thirty_days_without_use() {
    let s = serve(library());
    let cookie = s.log_in(PASSWORD, &[]).cookie();
    for (day, status) in [(29, 200), (58, 200), (88, 401), (89, 401)] {
        s.clock.store(day * 86_400, Ordering::SeqCst);
        assert_eq!(s.get("/api/session", &cookie).status, status, "day {day}");
    }
}

#[test]
fn what_is_not_a_password_is_a_wrong_one_and_what_is_not_json_is_refused() {
    let s = serve(library());
    for (n, body) in ["", "null", "not json", r#"{"password":7}"#, r#"["correct horse"]"#, &"x".repeat(100_000)].into_iter().enumerate() {
        let from = format!("100.64.0.{n}");
        let reply = s.ask("POST", "/api/login", &[("Content-Type", "application/json"), ("X-Forwarded-For", &from)], body);
        assert_eq!((reply.status, reply.header("Set-Cookie")), (401, None), "{n}");
    }
    let body = r#"{"password":"correct horse"}"#;
    for kind in ["text/plain", "application/x-www-form-urlencoded", "text/plain;application/json", ""] {
        for _ in 0..3 {
            assert_eq!(s.ask("POST", "/api/login", &[("Content-Type", kind)], body).status, 415, "{kind}");
        }
    }
    assert_eq!(s.ask("POST", "/api/login", &[], body).status, 415);
    // None of those used up a try.
    assert_eq!(s.ask("POST", "/api/login", &[("Content-Type", "Application/JSON; charset=utf-8")], body).status, 204);
}

#[test]
fn five_wrong_passwords_in_a_row_make_that_address_wait_a_minute() {
    let s = serve(library());
    let (tablet, phone) = ("100.64.0.1", "100.64.0.2");
    for _ in 0..4 {
        assert_eq!(s.try_from(tablet, "wrong"), 401);
    }
    assert_eq!(s.try_from(tablet, PASSWORD), 204, "the count begins again");
    for _ in 0..5 {
        assert_eq!(s.try_from(tablet, "wrong"), 401);
    }
    assert_eq!([s.try_from(tablet, "wrong"), s.try_from(tablet, PASSWORD)], [429, 429]);
    assert_eq!(s.try_from(phone, PASSWORD), 204, "another device is not kept waiting");
    assert_eq!(s.log_in(PASSWORD, &[]).status, 204);
    s.clock.store(59, Ordering::SeqCst);
    assert_eq!(s.try_from(tablet, PASSWORD), 429);
    s.clock.store(60, Ordering::SeqCst);
    assert_eq!([s.try_from(tablet, "wrong"), s.try_from(tablet, PASSWORD)], [401, 204]);
}

#[test]
fn an_address_that_a_device_makes_up_for_itself_does_not_count() {
    let s = serve(library());
    // The proxy beside the host adds the real one last, on the same line or on one of its own.
    for n in 0..5 {
        assert_eq!(s.try_from(&format!("10.0.0.{n}, 100.64.0.1"), "wrong"), 401);
    }
    assert_eq!(s.try_from("10.0.0.9, 100.64.0.1", PASSWORD), 429);
    assert_eq!(s.log_in(PASSWORD, &[("X-Forwarded-For", "10.0.0.9"), ("X-Forwarded-For", "100.64.0.1")]).status, 429);
    assert_eq!(s.try_from("100.64.0.1, 100.64.0.2", PASSWORD), 204, "naming another device does not make that one wait");
}

#[test]
fn twenty_wrong_passwords_within_a_minute_make_every_address_wait() {
    let s = serve(library());
    let cookie = s.log_in(PASSWORD, &[]).cookie();
    for n in 0..20 {
        assert_eq!(s.try_from(&format!("10.0.0.{n}"), "wrong"), 401, "{n}");
    }
    assert_eq!([s.try_from("100.64.0.1", PASSWORD), s.log_in(PASSWORD, &[]).status], [429, 429]);
    assert_eq!(s.get("/api/session", &cookie).status, 200, "who is signed in stays so");
    s.clock.store(59, Ordering::SeqCst);
    assert_eq!(s.try_from("100.64.0.1", PASSWORD), 429);
    s.clock.store(60, Ordering::SeqCst);
    assert_eq!(s.try_from("100.64.0.1", PASSWORD), 204);
}

#[test]
fn wrong_passwords_that_arrive_all_at_once_are_counted_one_by_one() {
    let s = serve(library());
    let statuses: Vec<u16> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..12).map(|_| scope.spawn(|| s.log_in("wrong", &[]).status)).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!([401, 429].map(|status| statuses.iter().filter(|s| **s == status).count()), [5, 7]);
}

#[test]
fn a_post_from_another_site_s_page_is_refused_and_uses_up_no_tries() {
    let s = serve(library());
    let own = format!("http://127.0.0.1:{}", s.port);
    for origin in ["https://evil.example", "null", "", "http://127.0.0.1:1", "http://127.0.0.1", &format!("{own}.evil.example")] {
        for _ in 0..2 {
            assert_eq!(s.log_in("wrong", &[("Origin", origin)]).status, 403, "{origin}");
        }
    }
    let cookie = s.log_in(PASSWORD, &[("Origin", &own)]).cookie();
    for target in ["/api/logout", "/api/anything", "/"] {
        assert_eq!(s.ask("POST", target, &[("Cookie", &cookie), ("Origin", "https://evil.example")], "").status, 403, "{target}");
    }
    assert_eq!(s.get("/api/session", &cookie).status, 200);
    // Through Tailscale Serve the page is at the tailnet's name.
    let there = s.ask_as(TAILNET, "POST", "/api/login", &[("Content-Type", "application/json"), ("Origin", &format!("https://{TAILNET}"))], r#"{"password":"correct horse"}"#);
    assert_eq!(there.status, 204);
}

#[test]
fn only_the_host_s_own_names_are_answered() {
    let s = serve(library());
    for host in [format!("127.0.0.1:{}", s.port), format!("LocalHost:{}", s.port), TAILNET.to_uppercase()] {
        assert_eq!(s.ask_as(&host, "GET", "/", &[], "").status, 200, "{host}");
    }
    for host in ["", "evil.example", "127.0.0.1", "localhost:1", &format!("evil.example:{}", s.port), &format!("{TAILNET}.evil.example")] {
        for target in ["/", "/api/session", "/api/login"] {
            assert_eq!(s.ask_as(host, "GET", target, &[], "").status, 421, "{host} {target}");
        }
    }
    assert_eq!(s.ask("GET", "/", &[("Host", "evil.example")], "").status, 421, "two names");
}

#[test]
fn no_path_of_this_computer_leaves_with_the_library() {
    let s = serve(library());
    let reply = s.get("/api/library", &s.log_in(PASSWORD, &[]).cookie());
    assert_eq!((reply.status, reply.header("Content-Type")), (200, Some("application/json")));
    for text in texts_of(&reply) {
        assert!(!text.contains("Santa Marta") && !text.contains("nas") && !text.contains('\\') && !text.contains("D:"), "{text}");
    }
    let lib: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(lib["roots"], serde_json::json!(["1", "2"]));
    assert_eq!(lib["tracks"][0]["path"], "/api/media/t/t5");
    let film = &lib["movies"][0];
    // One file has one address wherever it is named: the film, its first copy and that copy's first part.
    for same in [&film["path"], &film["parts"][0]["path"], &film["versions"][0]["path"], &film["versions"][0]["parts"][0]["path"]] {
        assert_eq!(same, "/api/media/v/v1");
    }
    assert_eq!([&film["parts"][1]["path"], &film["versions"][1]["path"], &film["extras"][0]["path"]], ["/api/media/v/v2", "/api/media/v/v3", "/api/media/v/v4"]);
    assert_eq!([&lib["series"][0]["episodes"][0]["path"], &lib["series"][0]["extras"][0]["path"]], ["/api/media/v/v10", "/api/media/v/v12"]);
    // The rest is as the window gets it.
    assert_eq!((&film["fileName"], &film["poster"], &lib["albums"][0]["trackIds"][0]), (&"v1.mkv".into(), &HASH.into(), &"t5".into()));
}

#[test]
fn a_library_read_from_the_database_leaves_with_no_path_either() {
    // A path of the system the test runs on: names are cut out of it.
    let root = if cfg!(windows) { ROOT } else { "/srv/Santa Marta" };
    let at = |name: &str| std::path::Path::new(root).join(name.replace('/', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned();
    let conn = crate::db::memory();
    conn.execute("INSERT INTO places(id, path, created_at) VALUES (1, ?1, 1)", [root]).unwrap();
    for (id, name, kind) in [(1, "Music/Low Tide/01 Salt.flac", "audio"), (2, "Films/Heat (1995)/Heat (1995).mkv", "movie"), (3, "Series/Dark/Dark S01E01.mkv", "episode"), (4, "Alone.mkv", "movie")] {
        let (file, media) = (at(name), if kind == "audio" { "audio" } else { "video" });
        conn.execute("INSERT INTO files(id, place_id, path, size, mtime, kind, added_at, scanned_at) VALUES (?1, 1, ?2, 1, 1, ?3, 1, 1)", rusqlite::params![id, file, media]).unwrap();
        if kind == "audio" {
            conn.execute("INSERT INTO tracks(file_id, title, artist, album_artist, album, duration_ms) VALUES (?1, 'Salt', 'Harbors', '', 'Low Tide', 1000)", [id]).unwrap();
        } else {
            conn.execute("INSERT INTO videos(file_id, kind, title) VALUES (?1, ?2, 'x')", rusqlite::params![id, kind]).unwrap();
        }
    }
    let (lib, _) = crate::library::from_db(&conn).unwrap();
    assert!(serde_json::to_string(&lib).unwrap().contains("Santa Marta"), "the window has them");
    let s = serve(lib);
    let reply = s.get("/api/library", &s.log_in(PASSWORD, &[]).cookie());
    let all = texts_of(&reply);
    assert!(all.iter().all(|t| !t.contains("Santa Marta") && !t.contains("Low Tide/") && !t.contains('\\')), "{all:?}");
    for path in ["/api/media/t/t1", "/api/media/v/v2", "/api/media/v/v3", "/api/media/v/v4"] {
        assert!(all.iter().any(|t| t == path), "{path}: {all:?}");
    }
}

#[test]
fn a_hidden_title_never_leaves_whatever_the_window_shows() {
    // The source hands over all of it, as the library is while hidden titles are shown.
    let s = serve(library());
    let reply = s.get("/api/library", &s.log_in(PASSWORD, &[]).cookie());
    assert!(!reply.text().contains("Hidden"));
    let all = texts_of(&reply);
    for id in ["v5", "v6", "v11", "v13", "s1", "secret"] {
        assert!(!all.iter().any(|t| t == id || t.ends_with(&format!("/{id}"))), "{id}");
    }
    assert!(all.iter().any(|t| t == "v10"), "the rest of its series stays");
}

#[test]
fn covers_and_pictures_are_read_for_the_account_that_asks() {
    let s = serve(library());
    let cookie = s.log_in(PASSWORD, &[]).cookie();
    assert_eq!(s.get("/api/cover/a1", &cookie).text(), format!(r#"{{"picture":"{HASH}"}}"#));
    assert_eq!(s.get("/api/cover/a%202", &cookie).text(), r#"{"picture":null}"#);
    assert_eq!(s.get("/api/library", &cookie).status, 200);
    let names = [HASH.to_string(), format!("{HASH}-s"), format!("{HASH}-m")];
    for name in &names {
        let picture = s.get(&format!("/api/art/{name}"), &cookie);
        assert_eq!((picture.status, picture.body.len(), picture.header("Content-Type")), (200, 100_000, Some("image/png")));
        assert_eq!(picture.header("Cache-Control"), Some("private, max-age=31536000, immutable"));
    }
    assert_eq!(s.get("/api/art/ping", &cookie).text(), "one point");
    let gone = s.get(&format!("/api/art/{}", HASH.replace('0', "f")), &cookie);
    assert_eq!((gone.status, gone.header("Cache-Control")), (404, Some("no-store")));
    let mut wanted = vec!["cover a1".to_string(), "cover a 2".into(), "library".into()];
    wanted.extend(names.iter().map(|n| format!("picture {n}")));
    wanted.extend(["picture ping".into(), format!("picture {}", HASH.replace('0', "f"))]);
    assert_eq!(*s.reads.lock().unwrap(), wanted.iter().map(|w| format!("{w} for owner")).collect::<Vec<_>>());

    // Nothing but a picture's name reaches the source.
    s.reads.lock().unwrap().clear();
    for name in ["scrub/v1/0", &format!("scrub/{HASH}"), &format!("{HASH}-x"), &format!("{HASH}-s-m"), &format!("{HASH}.jpg"), &format!("{HASH}/"), "..", "../library.db", "%2e%2e%2flibrary.db", "-s", "PING"] {
        assert_eq!(s.get(&format!("/api/art/{name}"), &cookie).status, 404, "{name}");
    }
    assert!(s.reads.lock().unwrap().is_empty());
}

#[test]
fn a_failure_tells_the_browser_nothing_and_the_log_why() {
    let s = serve(library());
    let reply = s.get("/api/cover/broken", &s.log_in(PASSWORD, &[]).cookie());
    assert_eq!((reply.status, reply.body.len()), (500, 0));
    assert!(s.log.lock().unwrap().last().unwrap().contains("song.flac"));
}

#[test]
fn nothing_outside_the_page_s_folder_is_served() {
    let s = serve(library());
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.folder.join("secret.txt"), s.folder.join("web/link.txt")).unwrap();
    let absolute = format!("/{}", s.folder.join("secret.txt").display());
    for target in ["/../secret.txt", "/%2e%2e/secret.txt", "/..%2fsecret.txt", "/..%5csecret.txt", r"/..\secret.txt", "/assets/../../secret.txt", "//secret.txt", "/link.txt", "/%zz", "/%00", "/assets", "/assets/", "/nothing", "/index.html::$DATA", "/index.html/", "/api", "*", "http://127.0.0.1/index.html", &absolute] {
        let reply = s.ask("GET", target, &[], "");
        assert_eq!((reply.status, reply.body.len()), (404, 0), "{target}");
    }
    assert_eq!(s.ask("POST", "/index.html", &[], "").status, 404);
}

#[test]
fn every_answer_says_how_it_may_be_used() {
    let s = serve(library());
    let cookie = s.log_in(PASSWORD, &[]).cookie();
    let login = [("Content-Type", "application/json")];
    let answers = [
        (200, s.ask("GET", "/", &[], "")),
        (200, s.get("/api/library", &cookie)),
        (200, s.get(&format!("/api/art/{HASH}"), &cookie)),
        (204, s.ask("POST", "/api/logout", &[], "")),
        (401, s.ask("GET", "/api/session", &[], "")),
        (403, s.ask("POST", "/api/login", &[("Origin", "null")], "")),
        (404, s.ask("GET", "/nothing", &[], "")),
        (415, s.ask("POST", "/api/login", &[], "")),
        (421, s.ask_as("evil.example", "GET", "/", &[], "")),
        (429, (0..6).map(|_| s.ask("POST", "/api/login", &login, "")).last().unwrap()),
        (500, s.get("/api/cover/broken", &cookie)),
    ];
    for (status, reply) in &answers {
        assert_eq!(reply.status, *status);
        for (name, value) in [("X-Content-Type-Options", "nosniff"), ("Referrer-Policy", "no-referrer"), ("X-Frame-Options", "DENY")] {
            assert_eq!(reply.header(name), Some(value), "{status} {name}");
        }
        let cache = reply.headers.iter().filter(|(n, _)| n == "Cache-Control").map(|(_, v)| v.as_str()).collect::<Vec<_>>();
        assert_eq!(cache, [if reply.header("Content-Type") == Some("image/png") { "private, max-age=31536000, immutable" } else { "no-store" }], "{status}");
    }
    for page in ["/", "/index.html"] {
        let rules = s.ask("GET", page, &[], "").header("Content-Security-Policy").unwrap().to_string();
        assert!(rules.contains("img-src 'self' data: blob:;") && rules.contains("connect-src 'self';") && !rules.contains("unsafe"));
    }
}

#[test]
fn the_page_s_rules_are_the_window_s_but_for_where_its_pictures_and_calls_go() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let window = config["app"]["security"]["csp"].as_str().unwrap();
    assert_eq!(window.replace(" http://pmp-art.localhost pmp-art:", "").replace(" ipc: http://ipc.localhost", ""), PAGE_RULES);
}

#[test]
fn the_log_says_who_signed_in_and_never_a_password_or_a_cookie() {
    let s = serve(library());
    s.try_from("100.64.0.1", "a wrong guess");
    let cookie = s.log_in(PASSWORD, &[("X-Forwarded-For", "100.64.0.1")]).cookie();
    s.ask("POST", "/api/logout", &[("Cookie", &cookie)], "");
    // What is not an address is not written down as one.
    s.log_in("another guess", &[("X-Forwarded-For", "nobody\tsigned in")]);
    assert_eq!(*s.log.lock().unwrap(), ["wrong password from 100.64.0.1", "owner signed in from 100.64.0.1", "owner signed out from 127.0.0.1", "wrong password from 127.0.0.1"]);
}

/// Asks for the page on a connection that stays open; the status of the answer.
fn ask_on(stream: &mut TcpStream, port: u16) -> u16 {
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    let (mut head, mut byte) = (vec![], [0u8]);
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).expect("an answer");
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
    stream.read_exact(&mut vec![0; length]).unwrap();
    head.split(' ').nth(1).unwrap().parse().unwrap()
}

#[test]
fn a_host_that_is_told_to_stop_says_so_to_whoever_is_still_connected() {
    let s = serve(library());
    let cookie = s.log_in(PASSWORD, &[]).cookie();
    let connect = || TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    let (mut used, mut unused) = (connect(), connect());
    assert_eq!([ask_on(&mut used, s.port), ask_on(&mut used, s.port)], [200, 200], "one connection, asked on again");
    s.on.store(false, Ordering::SeqCst);
    assert_eq!([ask_on(&mut used, s.port), ask_on(&mut unused, s.port)], [503, 503], "at once");
    // The one that listened has noticed by then.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!([ask_on(&mut used, s.port), ask_on(&mut unused, s.port)], [503, 503], "and later");
    let reply = s.get("/api/library", &cookie);
    assert_eq!((reply.status, reply.body.len()), (503, 0), "nothing is read any more");
}

#[test]
fn a_browser_names_the_port_except_the_one_every_address_has() {
    let folder = std::env::temp_dir().join(format!("pmp-host-port-{}", std::process::id()));
    let status = |port: u16, name: &str| {
        let settings = Settings { password: PASSWORD.into(), port, names: vec![], page: folder.clone() };
        let host = Host::new(&settings, Box::new(Fake { lib: library(), reads: Arc::default() }), Box::new(|_| {})).unwrap();
        let headers = [("Host".to_string(), name.to_string())];
        host.answer(Request { method: "GET", target: "/api/session", headers: &headers, peer: IpAddr::from([127, 0, 0, 1]), body: &mut std::io::empty() }).status
    };
    for name in ["127.0.0.1", "localhost"] {
        assert_eq!([status(80, name), status(80, &format!("{name}:80")), status(3320, name)], [401, 401, 421], "{name}");
    }
    assert_eq!(status(80, "evil.example"), 421);
}
