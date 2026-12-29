//! Host mode: the app without a window, answering a browser with the page, the library and its pictures, behind a
//! log-in. Nothing can be changed and nothing plays. `--host` starts it (`app.rs`); without it no port is opened.
//!
//! What is answered here knows nothing of Tauri: what it reads comes from a `Source`, and every read says for whose
//! account it is. It listens on this computer only (`server.rs`); what carries it to other devices (Tailscale
//! Serve) stands in front of it. Every request is checked here: the page is not trusted to hide anything.

mod app;
mod cover;
mod outward;
mod page;
mod server;
mod sessions;

pub use app::{asked_in, relayed, show_window, start, window_closed, is_on, Asked, Hosting, Launch};
pub use sessions::Account;

use crate::library::Library;
use sessions::{Password, Sessions, Tries};
use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const COOKIE: &str = "pmp_session";
/// A log-in longer than this is not one.
const LOG_IN_BYTES: u64 = 4096;
/// The window's own rules (`tauri.conf.json`), for a page whose pictures and calls come from its host.
const PAGE_RULES: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// What the host reads, each time for an account.
pub trait Source: Send + Sync {
    /// The library, hidden titles and paths included: they are taken out here.
    fn library(&self, account: &Account) -> Result<Library, String>;
    /// The name of an album's cover among the pictures, when it has one.
    fn cover(&self, account: &Account, album: &str) -> Result<Option<String>, String>;
    /// A picture's bytes and type, by its name.
    fn picture(&self, account: &Account, name: &str) -> Option<(Vec<u8>, &'static str)>;
}

/// One request, as it was sent.
pub struct Request<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub headers: &'a [(String, String)],
    pub peer: IpAddr,
    pub body: &'a mut dyn Read,
}

impl Request<'_> {
    fn all<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s str> {
        self.headers.iter().filter(move |(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// Who asks: the address Tailscale Serve says it asks for, else the one that is connected. The last one named is
    /// what the proxy beside the host wrote; whoever asks can make up those before it.
    fn address(&self) -> IpAddr {
        self.all("X-Forwarded-For").last().and_then(|all| all.rsplit(',').next()?.trim().parse().ok()).unwrap_or(self.peer)
    }

    fn cookie(&self) -> Option<&str> {
        self.all("Cookie").flat_map(|c| c.split(';')).find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
    }

    /// Whether a browser says that another site's page sent this. A request with no `Origin` is not from one.
    fn from_elsewhere(&self) -> bool {
        let host = self.header("Host").unwrap_or_default();
        self.all("Origin").any(|o| !o.split_once("://").is_some_and(|(_, site)| site.eq_ignore_ascii_case(host)))
    }

    fn is_json(&self) -> bool {
        self.header("Content-Type").is_some_and(|t| t.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case("application/json"))
    }

    /// The password a log-in sent; empty for anything that is not one.
    fn password(&mut self) -> String {
        let mut body = vec![];
        if self.body.take(LOG_IN_BYTES + 1).read_to_end(&mut body).is_err() || body.len() as u64 > LOG_IN_BYTES {
            return String::new();
        }
        let sent: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        sent["password"].as_str().unwrap_or_default().to_string()
    }
}

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    fn new(status: u16) -> Answer {
        Answer { status, headers: vec![], body: vec![] }
    }

    fn with(mut self, name: &'static str, value: impl Into<String>) -> Answer {
        self.headers.push((name, value.into()));
        self
    }

    fn of(body: Vec<u8>, mime: &str) -> Answer {
        Answer { body, ..Answer::new(200) }.with("Content-Type", mime)
    }

    fn json(value: &impl serde::Serialize) -> Answer {
        serde_json::to_vec(value).map_or_else(|_| Answer::new(500), |body| Answer::of(body, "application/json"))
    }
}

/// What the person says of the host as they start it.
#[derive(Debug, PartialEq)]
pub struct Settings {
    pub password: String,
    pub port: u16,
    /// The names it may be asked by, beside this computer's own.
    pub names: Vec<String>,
    /// The folder of the page's files.
    pub page: PathBuf,
}

type Clock = Box<dyn Fn() -> Duration + Send + Sync>;
type Log = Box<dyn Fn(&str) + Send + Sync>;

pub struct Host {
    source: Box<dyn Source>,
    password: Password,
    names: Vec<String>,
    page: PathBuf,
    sessions: Mutex<Sessions>,
    tries: Mutex<Tries>,
    /// How long the host has run.
    now: Clock,
    /// Takes who signed in or failed to; never a password or a cookie.
    log: Log,
}

/// This computer's names, as a browser asks for them on this port: it leaves out the port every web address has.
fn own_names(port: u16) -> Vec<String> {
    let names = ["127.0.0.1", "localhost"];
    let bare = names.iter().filter(|_| port == 80).map(|name| name.to_string());
    names.iter().map(|name| format!("{name}:{port}")).chain(bare).collect()
}

impl Host {
    pub fn new(settings: &Settings, source: Box<dyn Source>, log: Log) -> Result<Host, String> {
        let began = std::time::Instant::now();
        Ok(Host {
            source,
            password: Password::new(&settings.password)?,
            names: own_names(settings.port).into_iter().chain(settings.names.iter().cloned()).collect(),
            page: settings.page.clone(),
            sessions: Mutex::default(),
            tries: Mutex::default(),
            now: Box::new(move || began.elapsed()),
            log,
        })
    }

    pub fn answer(&self, mut asked: Request) -> Answer {
        let answer = self.route(&mut asked);
        let kept = answer.headers.iter().any(|(name, _)| *name == "Cache-Control");
        let answer = if kept { answer } else { answer.with("Cache-Control", "no-store") };
        answer.with("X-Content-Type-Options", "nosniff").with("Referrer-Policy", "no-referrer").with("X-Frame-Options", "DENY")
    }

    fn route(&self, asked: &mut Request) -> Answer {
        // Another name that leads here (a site that points its own at 127.0.0.1) is not this host's.
        let mut names = asked.all("Host");
        if !names.next().is_some_and(|n| self.names.iter().any(|known| known.eq_ignore_ascii_case(n))) || names.next().is_some() {
            return Answer::new(421);
        }
        drop(names);
        // Another site's page must not try passwords, nor use up the tries.
        if asked.method == "POST" && asked.from_elsewhere() {
            return Answer::new(403);
        }
        // The path as it was sent: nothing in it is resolved before it is looked at.
        let path = asked.target.split('?').next().unwrap_or_default();
        match path.strip_prefix("/api/") {
            Some(call) => self.api(asked, call),
            None if matches!(asked.method, "GET" | "HEAD") => self.file(path),
            None => Answer::new(404),
        }
    }

    fn api(&self, asked: &mut Request, call: &str) -> Answer {
        let account = asked.cookie().and_then(|token| self.sessions.lock().unwrap().of(token, (self.now)()));
        match (asked.method, call) {
            // A form of another site can't send JSON without the browser asking first.
            ("POST", "login") if !asked.is_json() => return Answer::new(415),
            ("POST", "login") if account.is_some() => return Answer::new(204),
            ("POST", "login") => return self.log_in(asked),
            ("POST", "logout") => {
                if let Some(token) = asked.cookie() {
                    self.sessions.lock().unwrap().close(token);
                }
                if let Some(account) = account {
                    (self.log)(&format!("{} signed out from {}", account.0, asked.address()));
                }
                return Answer::new(204).with("Set-Cookie", cookie(asked, "", "; Max-Age=0"));
            }
            _ => {}
        }
        let Some(account) = account else { return Answer::new(401) };
        if asked.method != "GET" {
            return Answer::new(404);
        }
        match call {
            "session" => return Answer::json(&serde_json::json!({ "user": account.0 })),
            "library" => {
                return match self.source.library(&account) {
                    Ok(lib) => Answer::json(&outward::for_browser(lib)),
                    Err(e) => self.failed("the library", &e),
                }
            }
            _ => {}
        }
        match call.split_once('/') {
            Some(("cover", album)) if !album.is_empty() => {
                let Some(album) = page::decoded(album) else { return Answer::new(404) };
                match self.source.cover(&account, &album) {
                    Ok(name) => Answer::json(&serde_json::json!({ "picture": name })),
                    Err(e) => self.failed("a cover", &e),
                }
            }
            Some(("art", name)) if is_picture(name) => match self.source.picture(&account, name) {
                Some((bytes, mime @ ("image/jpeg" | "image/png" | "image/webp"))) => Answer::of(bytes, mime).with("Cache-Control", "private, max-age=31536000, immutable"),
                _ => Answer::new(404),
            },
            // `media/…` too: nothing plays yet.
            _ => Answer::new(404),
        }
    }

    fn log_in(&self, asked: &mut Request) -> Answer {
        let sent = asked.password();
        let from = asked.address();
        if !self.tries.lock().unwrap().may(from, (self.now)()) {
            (self.log)(&format!("log-in from {from} refused: too many wrong passwords"));
            return Answer::new(429);
        }
        if !self.password.is(&sent) {
            (self.log)(&format!("wrong password from {from}"));
            return Answer::new(401);
        }
        self.tries.lock().unwrap().right(from);
        let account = Account::owner();
        let opened = self.sessions.lock().unwrap().open(account.clone(), (self.now)());
        match opened {
            Ok(token) => {
                (self.log)(&format!("{} signed in from {from}", account.0));
                Answer::new(204).with("Set-Cookie", cookie(asked, &token, ""))
            }
            Err(e) => self.failed("a session", &e),
        }
    }

    fn file(&self, path: &str) -> Answer {
        match page::read(&self.page, path) {
            Some((bytes, mime)) if mime.starts_with("text/html") => Answer::of(bytes, mime).with("Content-Security-Policy", PAGE_RULES),
            Some((bytes, mime)) => Answer::of(bytes, mime),
            None => Answer::new(404),
        }
    }

    /// The reason stays on this computer: it may name a file.
    fn failed(&self, what: &str, why: &str) -> Answer {
        (self.log)(&format!("{what} could not be read: {why}"));
        Answer::new(500)
    }
}

/// The names a picture has: "ping", or what `art::read` takes. The sheets of a video's frames are not among them.
fn is_picture(name: &str) -> bool {
    let hash = name.strip_suffix("-s").or_else(|| name.strip_suffix("-m")).unwrap_or(name);
    name == "ping" || crate::art::is_hash(hash)
}

fn cookie(asked: &Request, value: &str, more: &str) -> String {
    let secure = if asked.header("X-Forwarded-Proto").is_some_and(|p| p.eq_ignore_ascii_case("https")) { "; Secure" } else { "" };
    format!("{COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/{secure}{more}")
}

#[cfg(test)]
mod tests;
