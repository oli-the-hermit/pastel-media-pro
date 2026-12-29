//! The host on the network: this computer only (127.0.0.1), with no way to listen wider.

use super::{Answer, Host, Request};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Response, Server};

/// How soon a host that was told to stop notices.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Longer than a browser, or a proxy, keeps a connection it does not use.
const UNUSED: Duration = Duration::from_secs(10 * 60);

pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// Answers until `on` is false, and then only that it has stopped, for as long as the app goes on and someone still
/// asks. Each request has a thread of its own, so a device on a slow connection keeps no other waiting.
pub fn run(mut listener: TcpListener, host: Arc<Host>, on: Arc<AtomicBool>) {
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    while on.load(Ordering::SeqCst) {
        match Server::from_listener(listener, None) {
            Ok(server) => {
                listen(&server, &host, &on);
                linger(server, host.clone(), on.clone());
            }
            Err(e) => (host.log)(&format!("the host could not listen: {e}")),
        }
        // The system can end the listening by itself (a connection that broke as it was taken): it is begun again.
        listener = loop {
            if !on.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(LOOK_EVERY);
            if let Ok(again) = bind(port) {
                break again;
            }
        };
    }
}

fn listen(server: &Server, host: &Arc<Host>, on: &Arc<AtomicBool>) {
    while on.load(Ordering::SeqCst) {
        match server.recv_timeout(LOOK_EVERY) {
            Ok(Some(request)) => begin(request, host, on),
            Ok(None) => {}
            Err(e) => return (host.log)(&format!("the host stopped listening and begins again: {e}")),
        }
    }
}

/// The connections that are open go on after a server is done listening, and what they ask would wait for ever: they
/// are answered until none has asked for a long time.
fn linger(server: Server, host: Arc<Host>, on: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut last = Instant::now();
        while last.elapsed() < UNUSED {
            if let Ok(Some(request)) = server.recv_timeout(LOOK_EVERY) {
                last = Instant::now();
                begin(request, &host, &on);
            }
        }
    });
}

fn begin(request: tiny_http::Request, host: &Arc<Host>, on: &Arc<AtomicBool>) {
    let (host, on) = (host.clone(), on.clone());
    let _ = std::thread::Builder::new().name("host".into()).spawn(move || respond(request, &host, &on));
}

fn respond(mut request: tiny_http::Request, host: &Host, on: &AtomicBool) {
    if !on.load(Ordering::SeqCst) {
        let _ = request.respond(Response::empty(503));
        return;
    }
    let (method, target) = (request.method().to_string(), request.url().to_string());
    let headers: Vec<(String, String)> = request.headers().iter().map(|h| (h.field.to_string(), h.value.to_string())).collect();
    let peer = request.remote_addr().map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |a| a.ip());
    let Answer { status, headers, body } = host.answer(Request { method: &method, target: &target, headers: &headers, peer, body: request.as_reader() });
    let headers = headers.iter().filter_map(|(name, value)| Header::from_bytes(*name, value.as_bytes()).ok()).collect();
    let length = body.len();
    // Its length is always told, however large: a browser can show how far it is.
    let _ = request.respond(Response::new(status.into(), headers, body.as_slice(), Some(length), None).with_chunked_threshold(usize::MAX));
}
