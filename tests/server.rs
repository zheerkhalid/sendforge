//! The real server on 127.0.0.1, asked the way a phone asks, and the way
//! somebody asks who should not get in.

use sendforge::hub::{Event, Hub, State};
use sendforge::selftest::{quiet_hub, raw, Phone};
use sendforge::server::{Server, MAX_PART};
use sendforge::store::TempDir;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Set {
    dir: TempDir,
    hub: Arc<Hub>,
    port: u16,
    _server: Server,
}

fn set(ask: bool) -> Set {
    let dir = TempDir::new("server");
    let hub = quiet_hub(dir.0.join("in"), ask);
    let s = Server::start(hub.clone(), Ipv4Addr::LOCALHOST, 0).unwrap();
    Set {
        port: s.port,
        dir,
        hub,
        _server: s,
    }
}

impl Set {
    fn key(&self) -> String {
        self.hub.look(&Default::default()).unwrap().key
    }
    fn phone(&self) -> Phone {
        let (p, s) = Phone::pair(self.port, json!({"key": self.key(), "name": "Phone"})).unwrap();
        assert_eq!(s, 200);
        p
    }
    fn received(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.dir.0.join("in"))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn nothing_without_pairing() {
    let s = set(false);
    std::fs::write(s.dir.0.join("secret.txt"), "secret").unwrap();
    s.hub.share(vec![s.dir.0.join("secret.txt")]);
    let id = s.hub.look(&Default::default()).unwrap().shares[0].id.clone();
    let p = Phone {
        port: s.port,
        cookie: "0".repeat(64),
    };
    for path in [
        "state",
        &format!("file/{id}"),
        &format!("thumb/{id}"),
        "zip/all",
        "upload/x",
    ] {
        let r = p.get(&format!("/api/{path}")).unwrap();
        assert!(r.status == 401 && !r.body.windows(6).any(|w| w == b"secret"), "{path}");
    }
    for path in ["text", "upload", "name", "leave", "cancel/x"] {
        assert_eq!(
            p.post(&format!("/api/{path}"), json!({"text": "x"})).unwrap().status,
            401
        );
    }
    for path in [
        "/../Cargo.toml",
        "/C:/Windows/win.ini",
        "/%2e%2e/x",
        "/secret.txt",
        "/api",
    ] {
        assert_eq!(p.get(path).unwrap().status, 404, "{path}");
    }
    assert!(s.received().is_empty());
}

#[test]
fn other_web_pages_cannot_use_it() {
    let s = set(false);
    let p = s.phone();
    let ask = |host: &str, more: &str| {
        let t = format!(
            "POST /api/text HTTP/1.1\r\nHost: {host}\r\nCookie: sendforge={}\r\nConnection: close\r\n{more}Content-Length: 12\r\n\r\n{{\"text\":\"x\"}}",
            p.cookie
        );
        raw(s.port, t.as_bytes()).unwrap().status
    };
    // A name that somebody pointed at this PC, and a form without our header.
    assert_eq!(ask("evil.example", "X-SendForge: 1\r\n"), 421);
    assert_eq!(ask("127.0.0.1", ""), 403);
    assert_eq!(ask("127.0.0.1", "X-SendForge: 1\r\n"), 200);
    let r = p.get("/").unwrap();
    assert!(r
        .header("content-security-policy")
        .unwrap()
        .contains("default-src 'none'"));
    assert_eq!(r.header("x-frame-options"), Some("DENY"));
    assert!(r.header("access-control-allow-origin").is_none());
    // The key of a phone cannot be read by scripts or sent by other pages.
    let r = Phone {
        port: s.port,
        cookie: String::new(),
    }
    .post("/api/pair", json!({"key": s.key()}))
    .unwrap();
    let c = r.header("set-cookie").unwrap();
    assert!(c.contains("HttpOnly") && c.contains("SameSite=Strict"));
}

#[test]
fn guessing_the_digits_ends_quickly() {
    let s = set(false);
    let code = s.hub.look(&Default::default()).unwrap().code;
    let wrong = if code == "123" { "321" } else { "123" };
    let mut seen = vec![];
    for _ in 0..7 {
        seen.push(Phone::pair(s.port, json!({"code": wrong, "name": "x"})).unwrap().1);
    }
    assert_eq!(seen, [403, 403, 403, 403, 429, 429, 429]);
    assert_ne!(s.hub.look(&Default::default()).unwrap().code, code);
    // The QR code still works.
    s.phone();
}

#[test]
fn asking_on_the_pc_first() {
    let s = set(true);
    let p = s.phone();
    let st = p.get("/api/state").unwrap().json();
    assert_eq!(
        (st["allowed"].as_bool(), st["items"].as_array().unwrap().len()),
        (Some(false), 0)
    );
    assert_eq!(p.post("/api/text", json!({"text": "x"})).unwrap().status, 403);
    let v = st["v"].as_u64().unwrap();
    // The waiting page hears at once that it was let in.
    let hub = s.hub.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let id = hub.look(&Default::default()).unwrap().devices[0].id.clone();
        hub.allow(&id);
    });
    let start = Instant::now();
    let st = p.get(&format!("/api/state?v={v}")).unwrap().json();
    assert!(st["allowed"] == true && start.elapsed() < Duration::from_secs(5));
    t.join().unwrap();
    assert_eq!(p.post("/api/leave", json!({})).unwrap().status, 200);
    assert_eq!(p.get("/api/state").unwrap().status, 401);
}

#[test]
fn files_arrive_whole_and_stay_in_the_folder() {
    let s = set(false);
    let p = s.phone();
    let data: Vec<u8> = (0..300_000u32).map(|i| ((i * 31) >> 3) as u8).collect();
    for n in ["../../evil.exe", "C:\\Windows\\x.txt", "a.jpg", "a.jpg", "وێنە.png"] {
        assert_eq!(p.send(n, &data, 100_000).unwrap().json()["complete"], true, "{n}");
    }
    p.send("empty.txt", b"", 1).unwrap();
    assert_eq!(
        s.received(),
        ["C_", "a (2).jpg", "a.jpg", "empty.txt", "evil.exe", "وێنە.png"]
    );
    assert_eq!(std::fs::read(s.dir.0.join("in").join("a (2).jpg")).unwrap(), data);
    assert_eq!(std::fs::read_dir(&s.dir.0).unwrap().count(), 1);
    let n = s.hub.events().iter().filter(|e| matches!(e, Event::File(_))).count();
    assert_eq!(n, 6);
    // Too much, and not as announced.
    let r = p.post("/api/upload", json!({"name": "x", "size": 5})).unwrap().json();
    let id = r["id"].as_str().unwrap();
    let put = |o: u64, b: &[u8]| p.ask("PUT", &format!("/api/upload/{id}?offset={o}"), "", b).unwrap();
    assert_eq!(put(0, b"123456").status, 400);
    assert_eq!(
        (put(3, b"45").status, put(3, b"45").json()["done"].as_u64()),
        (409, Some(0))
    );
    assert_eq!(put(0, b"12345").json()["complete"], true);
    assert_eq!(
        p.post("/api/upload", json!({"name": "x", "size": -5})).unwrap().status,
        400
    );
    assert_eq!(
        p.post("/api/upload", json!({"name": "x", "size": 1u64 << 60}))
            .unwrap()
            .status,
        507
    );
}

#[test]
fn a_broken_connection_can_go_on() {
    let s = set(false);
    let p = s.phone();
    let r = p
        .post("/api/upload", json!({"name": "a.bin", "size": 1000}))
        .unwrap()
        .json();
    let id = r["id"].as_str().unwrap().to_string();
    {
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, s.port)).unwrap();
        let h = format!(
            "PUT /api/upload/{id}?offset=0 HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: sendforge={}\r\nX-SendForge: 1\r\nContent-Length: 1000\r\n\r\n",
            p.cookie
        );
        c.write_all(h.as_bytes()).unwrap();
        c.write_all(&[7; 400]).unwrap();
        until("the first part", || {
            p.get(&format!("/api/upload/{id}")).unwrap().json()["done"] == 400
        });
    }
    until("notices the loss", || {
        s.hub.look(&Default::default()).unwrap().items[0].state == State::Waiting
    });
    let r = p
        .ask("PUT", &format!("/api/upload/{id}?offset=400"), "", &[8; 600])
        .unwrap();
    assert_eq!(r.json()["complete"], true);
    let f = std::fs::read(s.dir.0.join("in").join("a.bin")).unwrap();
    assert!(f.len() == 1000 && f[399] == 7 && f[400] == 8);
    assert_eq!(p.get(&format!("/api/upload/{id}")).unwrap().json()["complete"], true);
}

#[test]
fn downloads() {
    let s = set(false);
    let p = s.phone();
    let data: Vec<u8> = (0..700_000u32).map(|i| ((i * 7) >> 2) as u8).collect();
    let dir = s.dir.0.join("out");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("film ش.mp4"), &data).unwrap();
    std::fs::write(dir.join("sub").join("page.html"), "<script>x</script>").unwrap();
    s.hub.share(vec![
        dir.join("film ش.mp4"),
        dir.join("sub").join("page.html"),
        dir.clone(),
    ]);
    until("counted", || {
        p.get("/api/state").unwrap().json()["items"][2]["files"] == 2
    });
    let st = p.get("/api/state").unwrap().json();
    let id = |i: usize| st["items"][i]["id"].as_str().unwrap().to_string();
    let film = format!("/api/file/{}", id(0));
    let r = p.get(&film).unwrap();
    assert!(
        r.body == data
            && r.header("content-disposition")
                .unwrap()
                .contains("UTF-8''film%20%D8%B4.mp4")
    );
    let tag = r.header("etag").unwrap().to_string();
    let r = p
        .ask(
            "GET",
            &film,
            &format!("Range: bytes=699990-\r\nIf-Range: {tag}\r\n"),
            b"",
        )
        .unwrap();
    assert_eq!(
        (r.status, r.header("content-range")),
        (206, Some("bytes 699990-699999/700000"))
    );
    assert_eq!(r.body, data[699_990..]);
    let r = p
        .ask("GET", &film, "Range: bytes=5-\r\nIf-Range: \"old\"\r\n", b"")
        .unwrap();
    assert!(r.status == 200 && r.body.len() == data.len());
    assert_eq!(
        p.ask("GET", &film, "Range: bytes=700000-\r\n", b"").unwrap().status,
        416
    );
    let r = p.ask("HEAD", &film, "", b"").unwrap();
    assert!(r.body.is_empty() && r.header("content-length") == Some("700000"));
    // Looking at a film does not count as having saved it; a web page is never shown.
    assert_eq!(
        p.get(&format!("{film}?view=1")).unwrap().header("content-type"),
        Some("video/mp4")
    );
    let r = p.get(&format!("/api/file/{}?view=1", id(1))).unwrap();
    assert_eq!(r.header("content-type"), Some("application/octet-stream"));
    assert!(r.header("content-disposition").unwrap().starts_with("attachment"));
    for z in [id(2), "all".into()] {
        let r = p.get(&format!("/api/zip/{z}")).unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(r.body)).unwrap();
        let mut v = vec![];
        a.by_name("out/film ش.mp4").unwrap().read_to_end(&mut v).unwrap();
        assert_eq!(v, data);
    }
    assert_eq!(p.get(&format!("/api/file/{}", id(2))).unwrap().status, 404);
    // A ZIP that was cut off goes on with the same bytes, from anywhere in it.
    let zip = format!("/api/zip/{}", id(2));
    let whole = p.get(&zip).unwrap();
    let tag = whole.header("etag").unwrap().to_string();
    let n = whole.body.len();
    for (from, to) in [(1, n - 1), (n / 2, n - 1), (n - 3, n - 1), (40, 65_600), (0, 9)] {
        let more = format!("Range: bytes={from}-{to}\r\nIf-Range: {tag}\r\n");
        let r = p.ask("GET", &zip, &more, b"").unwrap();
        assert_eq!(
            (r.status, r.header("content-range")),
            (206, Some(format!("bytes {from}-{to}/{n}").as_str()))
        );
        assert!(r.body == whole.body[from..=to], "{from}-{to}");
    }
    std::fs::write(dir.join("sub").join("new.txt"), "new").unwrap();
    let more = format!("Range: bytes=9-\r\nIf-Range: {tag}\r\n");
    let r = p.ask("GET", &zip, &more, b"").unwrap();
    assert!(r.status == 200 && r.body.len() > n);
    // The page hears what is saved.
    let v = p.get("/api/progress").unwrap().json();
    let v = v["down"].as_array().unwrap();
    assert!(
        v.len() == 3 && v.iter().all(|x| x["state"] == "done" && x["done"] == x["total"]),
        "{v:?}"
    );
    let r = p.ask("GET", "/awake.mp4", "Range: bytes=0-1\r\n", b"").unwrap();
    assert_eq!((r.status, r.body.len()), (206, 2));
    // Taken back, and deleted.
    std::fs::remove_file(dir.join("film ش.mp4")).unwrap();
    assert_eq!(p.get(&film).unwrap().status, 410);
    s.hub.unshare(None);
    assert_eq!(p.get(&film).unwrap().status, 410);
}

#[test]
fn odd_requests_do_not_hurt() {
    let s = set(false);
    let p = s.phone();
    let c = &p.cookie;
    let host = "Host: 127.0.0.1\r\nConnection: close\r\n";
    for (t, want) in [
        (format!("GET /{} HTTP/1.1\r\n{host}\r\n", "a".repeat(20_000)), 431),
        (format!("DELETE / HTTP/1.1\r\n{host}\r\n"), 405),
        (format!("GET /%00 HTTP/1.1\r\n{host}\r\n"), 404),
        ("\r\n\r\n\r\n".into(), 400),
        (format!("POST /api/text HTTP/1.1\r\n{host}Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"), 411),
        (format!("POST /api/text HTTP/1.1\r\n{host}X-SendForge: 1\r\nCookie: sendforge={c}\r\nContent-Length: 3\r\n\r\n{{x}}"), 400),
        (format!("PUT /api/upload/x?offset=0 HTTP/1.1\r\n{host}X-SendForge: 1\r\nCookie: sendforge={c}\r\nContent-Length: {}\r\n\r\n", MAX_PART + 1), 413),
    ] {
        assert_eq!(raw(s.port, t.as_bytes()).unwrap().status, want, "{}", &t[..t.len().min(60)]);
    }
    // Two requests in one go, then many connections that say nothing.
    let t = format!("GET /app.js HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\nGET /app.css HTTP/1.1\r\n{host}\r\n");
    let all = raw(s.port, t.as_bytes()).unwrap();
    let text = String::from_utf8_lossy(&all.body);
    assert!(text.contains("HTTP/1.1 200 OK") && text.contains("--bg"));
    let quiet: Vec<_> = (0..60)
        .filter_map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, s.port)).ok())
        .collect();
    std::thread::sleep(Duration::from_millis(100));
    drop(quiet);
    until("answers again", || p.get("/api/state").is_ok_and(|r| r.status == 200));
}

#[test]
fn many_files_at_once() {
    let s = set(false);
    let p = Arc::new(s.phone());
    let t: Vec<_> = (0..6u8)
        .map(|n| {
            let p = p.clone();
            std::thread::spawn(move || {
                for _ in 0..8 {
                    let r = p.send("same.jpg", &vec![n; 200_000], 64 * 1024).unwrap();
                    assert_eq!(r.json()["complete"], true);
                }
            })
        })
        .collect();
    for t in t {
        t.join().unwrap();
    }
    let v = s.received();
    assert_eq!(v.len(), 48);
    for f in v {
        let b = std::fs::read(s.dir.0.join("in").join(f)).unwrap();
        assert!(b.len() == 200_000 && b.iter().all(|x| *x == b[0]));
    }
}

#[test]
fn stopping_ends_everything() {
    let s = set(false);
    let p = s.phone();
    let v = p.get("/api/state").unwrap().json()["v"].as_u64().unwrap();
    let port = s.port;
    let t = std::thread::spawn(move || p.get(&format!("/api/state?v={v}")).is_ok());
    std::thread::sleep(Duration::from_millis(150));
    let start = Instant::now();
    drop(s);
    t.join().unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(raw(port, b"GET / HTTP/1.1\r\n\r\n").is_err());
}

#[test]
fn a_stranger_cannot_fill_the_memory() {
    let d = TempDir::new("pairbody");
    let hub = quiet_hub(d.0.join("in"), false);
    let s = Server::start(hub, Ipv4Addr::LOCALHOST, 0).unwrap();
    let body = format!("[{}0]", "0,".repeat(100_000));
    let r = raw(
        s.port,
        format!(
            "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nX-SendForge: 1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(r.status, 413);
    let r = raw(
        s.port,
        b"HEAD /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert!(r.status == 401 && r.body.is_empty());
}

#[test]
fn disconnecting_and_withdrawing_stop_a_download() {
    use std::io::{Read, Write};
    const BIG: usize = 60_000_000;
    let d = TempDir::new("stop");
    let f = d.0.join("big.pdf");
    std::fs::write(&f, vec![1u8; BIG]).unwrap();
    for (path, withdraw) in [
        ("file/ID", false),
        ("file/ID", true),
        ("file/ID?view=1", false),
        ("zip/all", true),
    ] {
        let hub = quiet_hub(d.0.join("in"), false);
        let s = Server::start(hub.clone(), Ipv4Addr::LOCALHOST, 0).unwrap();
        let key = hub.look(&Default::default()).unwrap().key;
        let p = Phone::pair(s.port, json!({"key": key, "name": "P"})).unwrap().0;
        hub.share(vec![f.clone()]);
        let l = hub.look(&Default::default()).unwrap();
        let mut c = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, s.port)).unwrap();
        let path = path.replace("ID", &l.shares[0].id);
        write!(
            c,
            "GET /api/{path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nCookie: sendforge={}\r\n\r\n",
            p.cookie
        )
        .unwrap();
        let mut b = [0u8; 1000];
        assert!(c.read(&mut b).unwrap() > 0 && b.starts_with(b"HTTP/1.1 200"));
        if withdraw {
            hub.unshare(None);
        } else {
            hub.remove_device(&l.devices[0].id);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut v = vec![];
        let _ = c.read_to_end(&mut v);
        assert!(v.len() < BIG / 2, "{path}: {} bytes", v.len());
    }
}

#[test]
fn starting_again_keeps_the_port() {
    let d = TempDir::new("port");
    let hub = quiet_hub(d.0.join("in"), false);
    let mut s = Server::start(hub.clone(), Ipv4Addr::LOCALHOST, 0).unwrap();
    let port = s.port;
    for _ in 0..20 {
        let _open = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        drop(s);
        s = Server::start(hub.clone(), Ipv4Addr::LOCALHOST, port).unwrap();
        assert_eq!(s.port, port);
    }
}
