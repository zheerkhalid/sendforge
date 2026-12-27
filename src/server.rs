//! What a phone's browser talks to: the page, and a few addresses behind it.
//!
//! Rules for every request: only devices of the local network, only by
//! address (so that no web page elsewhere can point a name at this PC), and
//! nothing but the page itself without the key a phone gets when it pairs.

use crate::http::{self, Bad, Conn, Request};
use crate::hub::{Device, Hub, Refused, Share, What};
use crate::{names, thumbs, zipper};
use serde_json::json;
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PAGE: &str = include_str!("web/index.html");
const STYLE: &str = include_str!("web/app.css");
const SCRIPT: &str = include_str!("web/app.js");
/// For phones whose pages may not simply ask to keep the screen on.
const FILM: &[u8] = include_bytes!("web/awake.mp4");
const HUSH: &[u8] = include_bytes!("web/quiet.m4a");
/// A locked phone may take nothing for a while; its download then goes on.
const LOCKED: Duration = Duration::from_secs(10 * 60);
const MAX_CONNECTIONS: usize = 160;
const MAX_FROM_ONE: usize = 40;
/// One part of a file, as the page cuts it, with some room.
pub const MAX_PART: u64 = 32 * 1024 * 1024;
const COOKIE: &str = "sendforge";
const POLL: Duration = Duration::from_secs(20);

pub struct Server {
    pub port: u16,
    stop: Arc<AtomicBool>,
    open: Arc<Mutex<HashMap<u64, (IpAddr, TcpStream)>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Private, link-local and loopback addresses only.
pub fn is_local(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_private() || v.is_loopback() || v.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(v) => v.to_ipv4_mapped().is_some_and(|v| is_local(&IpAddr::V4(v))) || v.is_loopback(),
    }
}

impl Server {
    /// Starts on `port` or one of the next ten; `ip` is 127.0.0.1 in tests.
    pub fn start(hub: Arc<Hub>, ip: Ipv4Addr, port: u16) -> io::Result<Server> {
        let mut last = io::Error::from(io::ErrorKind::AddrInUse);
        let mut found = None;
        for i in 0..=10u16 {
            let p = if port == 0 { 0 } else { port.saturating_add(i) };
            match TcpListener::bind((ip, p)) {
                Ok(l) => {
                    found = Some(l);
                    break;
                }
                Err(e) => last = e,
            }
        }
        let l = found.ok_or(last)?;
        let port = l.local_addr()?.port();
        let (stop, open) = (Arc::new(AtomicBool::new(false)), Arc::default());
        let mut s = Server {
            thread: None,
            port,
            stop: stop.clone(),
            open: Arc::clone(&open),
        };
        let t = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || accept(l, hub, stop, open))?;
        s.thread = Some(t);
        Ok(s)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wakes the thread that waits for the next connection.
        let woken = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
            Duration::from_millis(300),
        );
        // The port is free again only when that thread is gone; a new server
        // would otherwise move to the next one, away from all open pages.
        if let Some(t) = self.thread.take().filter(|_| woken.is_ok()) {
            let _ = t.join();
        }
        for (_, s) in self.open.lock().unwrap_or_else(|e| e.into_inner()).values() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn accept(l: TcpListener, hub: Arc<Hub>, stop: Arc<AtomicBool>, open: Arc<Mutex<HashMap<u64, (IpAddr, TcpStream)>>>) {
    let mut n = 0u64;
    loop {
        let r = l.accept();
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok((s, from)) = r else {
            // For example when Windows is short of memory for a moment.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if !is_local(&from.ip()) {
            continue;
        }
        let Ok(copy) = s.try_clone() else { continue };
        {
            let mut g = open.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() >= MAX_CONNECTIONS || g.values().filter(|c| c.0 == from.ip()).count() >= MAX_FROM_ONE {
                continue;
            }
            n += 1;
            g.insert(n, (from.ip(), copy));
        }
        let (h, o, id) = (hub.clone(), open.clone(), n);
        let r = std::thread::Builder::new().name("phone".into()).spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve(&h, s, from)));
            o.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        });
        if r.is_err() {
            open.lock().unwrap_or_else(|e| e.into_inner()).remove(&n);
        }
    }
}

fn serve(hub: &Arc<Hub>, s: TcpStream, from: SocketAddr) {
    let Ok(mut c) = Conn::new(s) else { return };
    let ip = from.ip().to_string();
    loop {
        let r = match c.request() {
            Ok(r) => r,
            Err(Bad::Gone) => return,
            Err(Bad::Status(s)) => {
                let _ = answer(&mut c, s, &json!({"error": http::reason(s)}));
                return c.end();
            }
        };
        c.head_only = r.method == "HEAD";
        if r.header("expect")
            .is_some_and(|e| e.eq_ignore_ascii_case("100-continue"))
            && c.go_on().is_err()
        {
            return;
        }
        let close = r.close;
        match route(hub, &mut c, &r, &ip) {
            Ok(()) => {}
            Err(Bad::Gone) => return,
            Err(Bad::Status(s)) => {
                let whole = c.skip_body(MAX_PART);
                let sent = answer(&mut c, s, &json!({"error": http::reason(s)}));
                if !whole || sent.is_err() {
                    return c.end();
                }
            }
        }
        // What a route did not read would be taken for the next request.
        if close || !c.skip_body(MAX_PART) {
            return c.end();
        }
    }
}

const SAFE: [(&str, &str); 5] = [
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("X-Frame-Options", "DENY"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Cache-Control", "no-store"),
];

fn headers<'a>(kind: &str, policy: &str) -> Vec<(&'a str, String)> {
    let mut h: Vec<(&str, String)> = SAFE.iter().map(|x| (x.0, x.1.to_string())).collect();
    h.push(("Content-Type", kind.into()));
    h.push(("Content-Security-Policy", policy.into()));
    h
}

const NOTHING: &str = "default-src 'none'; sandbox";
const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; \
    media-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn send(c: &mut Conn, r: &Request, status: u16, h: &[(&str, String)], body: &[u8]) -> Result<(), Bad> {
    c.head(status, body.len() as u64, h).map_err(|_| Bad::Gone)?;
    if r.method != "HEAD" {
        c.write_all(body).map_err(|_| Bad::Gone)?;
    }
    Ok(())
}

fn answer(c: &mut Conn, status: u16, v: &serde_json::Value) -> Result<(), Bad> {
    let b = v.to_string();
    c.head(status, b.len() as u64, &headers("application/json", NOTHING))
        .and_then(|()| if c.head_only { Ok(()) } else { c.write_all(b.as_bytes()) })
        .map_err(|_| Bad::Gone)
}

/// Whether the browser asked for this PC by its address. A name would mean
/// that some web page made a name of its own point here.
fn right_host(r: &Request) -> bool {
    let Some(h) = r.header("host") else { return false };
    let name = match h.rsplit_once(':') {
        Some((n, p)) if p.bytes().all(|b| b.is_ascii_digit()) => n,
        _ => h,
    };
    name.parse::<Ipv4Addr>().is_ok() || name.eq_ignore_ascii_case("localhost")
}

fn route(hub: &Arc<Hub>, c: &mut Conn, r: &Request, ip: &str) -> Result<(), Bad> {
    if !right_host(r) {
        return Err(Bad::Status(421));
    }
    let get = matches!(r.method.as_str(), "GET" | "HEAD");
    if get {
        let page = |c: &mut Conn, kind: &str, b: &[u8]| send(c, r, 200, &headers(kind, PAGE_POLICY), b);
        match r.path.as_str() {
            "/" | "/index.html" => return page(c, "text/html; charset=utf-8", PAGE.as_bytes()),
            "/app.css" => return page(c, "text/css; charset=utf-8", STYLE.as_bytes()),
            "/app.js" => return page(c, "text/javascript; charset=utf-8", SCRIPT.as_bytes()),
            "/icon.png" | "/favicon.ico" => return page(c, "image/png", crate::ui::ICON_PNG),
            "/awake.mp4" => return clip(c, r, "video/mp4", FILM),
            "/quiet.m4a" => return clip(c, r, "audio/mp4", HUSH),
            "/app.webmanifest" => {
                let m = json!({"name": "SendForge", "short_name": "SendForge", "start_url": "/", "display": "standalone",
                    "background_color": "#10121a", "theme_color": "#10121a",
                    "icons": [{"src": "/icon.png", "sizes": "256x256", "type": "image/png"}]});
                return page(c, "application/manifest+json", m.to_string().as_bytes());
            }
            _ => {}
        }
    } else if !matches!(r.method.as_str(), "POST" | "PUT") {
        return Err(Bad::Status(405));
    } else if r.header("x-sendforge") != Some("1") {
        // Another web page can send a form here, but not this header.
        return Err(Bad::Status(403));
    }
    let Some(what) = r.path.strip_prefix("/api/") else {
        return Err(Bad::Status(404));
    };
    let me = r.cookie(COOKIE).and_then(|s| hub.who(s, ip));
    if what == "pair" && !get {
        return pair(hub, c, ip, me);
    }
    let Some(me) = me else {
        c.skip_body(MAX_PART);
        return answer(c, 401, &json!({"error": "pair"}));
    };
    if what == "state" && get {
        return state(hub, c, r, &me);
    }
    if !me.allowed {
        return Err(Bad::Status(403));
    }
    let mut parts = what.splitn(2, '/');
    let (name, id) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    match (get, name) {
        (true, "file") => file(hub, c, r, &me, id),
        (true, "thumb") => thumb(hub, c, r, &me, id),
        (true, "zip") => zip(hub, c, r, &me, id),
        (true, "progress") => answer(c, 200, &json!({"down": down(hub, &me.id)})),
        (true, "upload") => say(
            c,
            hub.upload_state(&me.id, id)
                .map(|(n, all)| json!({"done": n, "complete": all})),
        ),
        (false, "text") => {
            // A text of 1 MB, when each of its letters needs six.
            let v = body(c, 8 * 1024 * 1024)?;
            let t = v["text"].as_str().ok_or(Bad::Status(400))?;
            say(c, hub.text(&me.id, t).map(|()| json!({})))
        }
        (false, "name") => {
            let v = body(c, SMALL)?;
            hub.rename_device(&me.id, v["name"].as_str().ok_or(Bad::Status(400))?);
            answer(c, 200, &json!({}))
        }
        (false, "leave") => {
            hub.remove_device(&me.id);
            answer(c, 200, &json!({}))
        }
        (false, "upload") if id.is_empty() => {
            let v = body(c, 256 * 1024)?;
            let (Some(n), Some(size)) = (v["name"].as_str(), v["size"].as_u64()) else {
                return Err(Bad::Status(400));
            };
            let r = hub.upload(&me.id, n, size, v["modified"].as_i64());
            say(c, r.map(|id| json!({"id": id, "complete": size == 0})))
        }
        (false, "cancel") => say(c, hub.cancel_upload(&me.id, id).map(|()| json!({}))),
        (false, "upload") => {
            let offset: u64 = r.arg("offset").and_then(|o| o.parse().ok()).ok_or(Bad::Status(400))?;
            let len = r.length.ok_or(Bad::Status(411))?;
            if len > MAX_PART {
                return Err(Bad::Status(413));
            }
            let x = hub.upload_part(&me.id, id, offset, len, &mut |b| c.read_body(b));
            if x == Err(Refused::Connection) {
                return Err(Bad::Gone);
            }
            c.skip_body(MAX_PART);
            say(c, x.map(|(n, complete)| json!({"done": n, "complete": complete})))
        }
        _ => Err(Bad::Status(404)),
    }
}

/// For what a phone says before it is let in.
const SMALL: usize = 4096;

fn body(c: &mut Conn, max: usize) -> Result<serde_json::Value, Bad> {
    let b = c.small_body(max)?;
    serde_json::from_slice(&b).map_err(|_| Bad::Status(400))
}

fn say(c: &mut Conn, r: Result<serde_json::Value, Refused>) -> Result<(), Bad> {
    let (s, v) = match r {
        Ok(v) => (200, v),
        Err(Refused::Unknown) => (401, json!({"error": "pair"})),
        Err(Refused::WrongCode) => (403, json!({"error": "code"})),
        Err(Refused::TooManyTries) => (429, json!({"error": "tries"})),
        Err(Refused::DigitsOff) => (429, json!({"error": "off"})),
        Err(Refused::Gone) => (410, json!({"error": "gone", "text": "It is no longer there."})),
        Err(Refused::Offset(n)) => (409, json!({"error": "offset", "done": n})),
        Err(Refused::Full(t)) => (507, json!({"error": "full", "text": t})),
        Err(Refused::Storage(t)) => (507, json!({"error": "storage", "text": t})),
        Err(Refused::Invalid(t)) => (400, json!({"error": "invalid", "text": t})),
        Err(Refused::Replaced | Refused::Connection) => (409, json!({"error": "replaced"})),
    };
    answer(c, s, &v)
}

fn pair(hub: &Arc<Hub>, c: &mut Conn, ip: &str, me: Option<Device>) -> Result<(), Bad> {
    let v = body(c, SMALL)?;
    // Scanned again by a phone that is connected already.
    if me.is_some() {
        return answer(c, 200, &json!({}));
    }
    let name = v["name"].as_str().unwrap_or_default();
    match hub.pair(v["key"].as_str(), v["code"].as_str(), name, ip) {
        Ok(session) => {
            let age = if hub.remembers() { "; Max-Age=5184000" } else { "" };
            let mut h = headers("application/json", NOTHING);
            h.push((
                "Set-Cookie",
                format!("{COOKIE}={session}; Path=/; HttpOnly; SameSite=Strict{age}"),
            ));
            c.head(200, 2, &h)
                .and_then(|()| c.write_all(b"{}"))
                .map_err(|_| Bad::Gone)
        }
        Err(e) => say(c, Err(e)),
    }
}

/// How far this phone is with what it saves.
fn down(hub: &Hub, device: &str) -> Vec<serde_json::Value> {
    hub.progress(device)
        .iter()
        .map(|p| {
            let state = match (p.going, p.complete) {
                (true, _) => "going",
                (_, true) => "done",
                _ => "stopped",
            };
            json!({"id": p.share, "done": p.done, "total": p.total, "state": state})
        })
        .collect()
}

/// A few seconds of nothing, in parts: iPhones play it only that way.
fn clip(c: &mut Conn, r: &Request, kind: &str, b: &[u8]) -> Result<(), Bad> {
    let mut h = headers(kind, NOTHING);
    h.push(("Accept-Ranges", "bytes".into()));
    match http::range(r.header("range"), b.len() as u64) {
        Ok(None) => send(c, r, 200, &h, b),
        Ok(Some((from, to))) => {
            h.push(("Content-Range", format!("bytes {from}-{to}/{}", b.len())));
            send(c, r, 206, &h, &b[from as usize..=to as usize])
        }
        Err(http::Outside) => {
            h.push(("Content-Range", format!("bytes */{}", b.len())));
            send(c, r, 416, &h, b"")
        }
    }
}

/// What the phone shows. With `v` it waits until something is different.
fn state(hub: &Arc<Hub>, c: &mut Conn, r: &Request, me: &Device) -> Result<(), Bad> {
    let v = match r.arg("v").and_then(|v| v.parse().ok()) {
        Some(v) => hub.wait(v, POLL),
        None => hub.version(),
    };
    // It may have been let in or removed while it waited.
    let Some(me) = r.cookie(COOKIE).and_then(|s| hub.who(s, &me.ip)) else {
        return answer(c, 401, &json!({"error": "pair"}));
    };
    let items: Vec<serde_json::Value> = hub
        .shares(&me.id)
        .unwrap_or_default()
        .iter()
        .map(|s| match &s.what {
            What::Text(t) => json!({"id": s.id, "type": "text", "text": t}),
            What::File(_) => json!({"id": s.id, "type": "file", "name": s.name, "size": s.size,
                "kind": format!("{:?}", names::kind(&s.name)).to_lowercase(),
                "thumb": thumbs::possible(&s.name, s.size), "view": names::viewable(&s.name).is_some()}),
            What::Folder(_, n) => json!({"id": s.id, "type": "folder", "name": s.name, "size": s.size,
                "files": n.map(|n| n.0)}),
        })
        .collect();
    answer(
        c,
        200,
        &json!({"v": v, "pc": hub.pc, "name": me.name, "allowed": me.allowed, "items": items,
            "down": down(hub, &me.id)}),
    )
}

fn gone(c: &mut Conn, r: &Request, why: &str) -> Result<(), Bad> {
    // Seen as a page when a download link was opened directly.
    let h = headers("text/plain; charset=utf-8", NOTHING);
    send(c, r, 410, &h, why.as_bytes())
}

/// Lets browsers save with the right name, also with Kurdish letters.
fn disposition(kind: &str, name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && !"\"\\%;".contains(c) || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "{kind}; filename=\"{plain}\"; filename*=UTF-8''{}",
        names::percent(name)
    )
}

fn file(hub: &Arc<Hub>, c: &mut Conn, r: &Request, me: &Device, id: &str) -> Result<(), Bad> {
    let s = match hub.find_share(&me.id, id) {
        Ok(s) => s,
        Err(_) => return gone(c, r, "This file is no longer offered by the PC."),
    };
    let What::File(p) = &s.what else {
        return Err(Bad::Status(404));
    };
    let opened = std::fs::File::open(p).and_then(|f| Ok((f.metadata()?, f)));
    let Ok((m, mut f)) = opened else {
        return gone(c, r, "The PC cannot open this file any more.");
    };
    if !m.is_file() {
        return gone(c, r, "The PC cannot open this file any more.");
    }
    let size = m.len();
    let view = r.arg("view").and_then(|_| names::viewable(&s.name));
    let mut h = headers(
        view.unwrap_or("application/octet-stream"),
        // The browser's own video player needs to load the file it shows.
        "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; object-src 'self'",
    );
    h.push((
        "Content-Disposition",
        disposition(if view.is_some() { "inline" } else { "attachment" }, &s.name),
    ));
    h.push(("Accept-Ranges", "bytes".into()));
    let tag = format!(
        "\"{:x}-{:x}\"",
        size,
        m.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos())
    );
    // Going on with an old half of a file that changed would mix two files.
    let same = r.header("if-range").is_none_or(|x| x == tag);
    h.push(("ETag", tag));
    let part = match http::range(r.header("range").filter(|_| same), size) {
        Ok(p) => p,
        Err(http::Outside) => {
            h.push(("Content-Range", format!("bytes */{size}")));
            return send(c, r, 416, &h, b"");
        }
    };
    let (from, to) = part.unwrap_or((0, size.saturating_sub(1)));
    let len = if size == 0 { 0 } else { to - from + 1 };
    if part.is_some() {
        h.push(("Content-Range", format!("bytes {from}-{to}/{size}")));
    }
    f.seek(SeekFrom::Start(from)).map_err(|_| Bad::Status(410))?;
    c.head(if part.is_some() { 206 } else { 200 }, len, &h)
        .map_err(|_| Bad::Gone)?;
    if r.method == "HEAD" {
        return Ok(());
    }
    // Pictures and films looked at in the page are not "sent" files.
    let mut guard = view
        .is_none()
        .then(|| hub.send_begin(&me.id, vec![(id.into(), 0, size)], from, size));
    c.patience(LOCKED);
    let mut buf = vec![0u8; 256 * 1024];
    let mut left = len;
    while left > 0 {
        let n = f
            .read(&mut buf[..(left.min(256 * 1024)) as usize])
            .map_err(|_| Bad::Gone)?;
        if n == 0 {
            // Shorter than a moment ago: the browser must notice.
            return Err(Bad::Gone);
        }
        c.write_all(&buf[..n]).map_err(|_| Bad::Gone)?;
        left -= n as u64;
        let go = match &mut guard {
            Some(g) => g.sent(n as u64),
            None => hub.offered(&me.id, id),
        };
        if !go {
            return Err(Bad::Gone);
        }
    }
    c.patience(http::PATIENCE);
    Ok(())
}

fn thumb(hub: &Arc<Hub>, c: &mut Conn, r: &Request, me: &Device, id: &str) -> Result<(), Bad> {
    let s = hub.find_share(&me.id, id).map_err(|_| Bad::Status(410))?;
    let What::File(p) = &s.what else {
        return Err(Bad::Status(404));
    };
    if !thumbs::possible(&s.name, s.size) {
        return Err(Bad::Status(404));
    }
    let b = thumbs::jpeg(p).ok_or(Bad::Status(404))?;
    let mut h = headers("image/jpeg", NOTHING);
    h.retain(|x| x.0 != "Cache-Control");
    h.push(("Cache-Control", "private, max-age=3600".into()));
    send(c, r, 200, &h, &b)
}

/// One folder, or with "all" everything that is offered, as a ZIP.
fn zip(hub: &Arc<Hub>, c: &mut Conn, r: &Request, me: &Device, id: &str) -> Result<(), Bad> {
    let path = |s: &Share| match &s.what {
        What::File(p) | What::Folder(p, _) => Some((s.id.clone(), p.clone())),
        What::Text(_) => None,
    };
    let (found, name): (Vec<(String, PathBuf)>, String) = if id == "all" {
        let s = hub.shares(&me.id).map_err(|_| Bad::Status(403))?;
        // A file that was deleted meanwhile does not spoil the others.
        let p = s.iter().filter_map(path).filter(|p| zipper::fits(&p.1)).collect();
        (p, format!("SendForge {}", crate::clock::now().compact()))
    } else {
        match hub.find_share(&me.id, id) {
            Ok(s) => (path(&s).into_iter().collect(), s.name),
            Err(_) => return gone(c, r, "This folder is no longer offered by the PC."),
        }
    };
    let (ids, roots): (Vec<String>, Vec<PathBuf>) = found.into_iter().unzip();
    if roots.is_empty() {
        return gone(c, r, "There is nothing to download.");
    }
    let Ok(entries) = zipper::collect(&roots) else {
        return gone(c, r, "The PC cannot read this folder.");
    };
    let len = zipper::length(&entries);
    let mut h = headers("application/zip", NOTHING);
    h.push(("Content-Disposition", disposition("attachment", &format!("{name}.zip"))));
    h.push(("Accept-Ranges", "bytes".into()));
    let tag = format!("\"{}\"", zipper::mark(&entries));
    let same = r.header("if-range").is_none_or(|x| x == tag);
    h.push(("ETag", tag));
    let part = match http::range(r.header("range").filter(|_| same), len) {
        Ok(p) => p,
        Err(http::Outside) => {
            h.push(("Content-Range", format!("bytes */{len}")));
            return send(c, r, 416, &h, b"");
        }
    };
    let (from, to) = part.unwrap_or((0, len - 1));
    if part.is_some() {
        h.push(("Content-Range", format!("bytes {from}-{to}/{len}")));
    }
    c.head(if part.is_some() { 206 } else { 200 }, to - from + 1, &h)
        .map_err(|_| Bad::Gone)?;
    if r.method == "HEAD" {
        return Ok(());
    }
    let shares = ids
        .into_iter()
        .zip(zipper::spans(&entries, roots.len()))
        .map(|(id, (a, b))| (id, a, b))
        .collect();
    c.patience(LOCKED);
    let mut out = Counted {
        g: hub.send_begin(&me.id, shares, from, len),
        c,
        skip: from,
        left: to - from + 1,
    };
    // The start is made again and thrown away: its checksums are needed.
    let r = zipper::write(&entries, &mut out);
    if out.left > 0 {
        return r.map_err(|_| Bad::Gone).and(Err(Bad::Gone));
    }
    out.c.patience(http::PATIENCE);
    Ok(())
}

struct Counted<'a> {
    c: &'a mut Conn,
    g: crate::hub::SendGuard,
    /// What the phone has already.
    skip: u64,
    left: u64,
}

impl io::Write for Counted<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let all = b.len();
        let b = &b[self.skip.min(all as u64) as usize..];
        self.skip -= (all - b.len()) as u64;
        let b = &b[..self.left.min(b.len() as u64) as usize];
        self.c.write_all(b)?;
        self.left -= b.len() as u64;
        // An error is also how the making of the ZIP ends early.
        if self.g.sent(b.len() as u64) && self.left > 0 {
            Ok(all)
        } else {
            Err(io::ErrorKind::ConnectionAborted.into())
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The address behind the QR code. The key is after `#`, a part that browsers
/// never send over the network with the page.
pub fn address(ip: &str, port: u16) -> String {
    format!("http://{ip}:{port}")
}
pub fn link(ip: &str, port: u16, key: &str) -> String {
    format!("{}/#{key}", address(ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(host: &str) -> bool {
        let t = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
        right_host(&http::parse(t.as_bytes()).unwrap())
    }

    #[test]
    fn only_by_address() {
        assert!(asks("192.168.1.4:5725") && asks("127.0.0.1") && asks("localhost:80"));
        for h in [
            "evil.example",
            "192.168.1.4.evil.example:5725",
            "",
            "a:b",
            "x:5725",
            "1.2.3",
        ] {
            assert!(!asks(h), "{h}");
        }
        assert!(!right_host(&http::parse(b"GET / HTTP/1.1\r\n\r\n").unwrap()));
        assert!(is_local(&"10.1.1.1".parse().unwrap()) && !is_local(&"8.8.8.8".parse().unwrap()));
        assert!(is_local(&"::ffff:192.168.0.1".parse().unwrap()) && !is_local(&"2001:db8::1".parse().unwrap()));
    }

    #[test]
    fn names_in_headers() {
        assert_eq!(
            disposition("attachment", "a\"; x=\r\nش.txt"),
            "attachment; filename=\"a__ x=___.txt\"; filename*=UTF-8''a%22%3B%20x%3D%0D%0A%D8%B4.txt"
        );
        assert_eq!(link("10.0.0.2", 5725, "K"), "http://10.0.0.2:5725/#K");
    }
}
