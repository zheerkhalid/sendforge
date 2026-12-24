//! --selftest: files both ways through the real server, inside this PC only.

use crate::hub::{Hub, Rules};
use crate::server::Server;
use crate::store::TempDir;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::Arc;

/// A browser as simple as possible; also used by the tests.
pub struct Phone {
    pub port: u16,
    pub cookie: String,
}

pub struct Reply {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|l| l.split_once(": "))
            .find(|h| h.0.eq_ignore_ascii_case(name))
            .map(|h| h.1)
    }
}

/// Sends the bytes as they are and reads one answer.
pub fn raw(port: u16, bytes: &[u8]) -> std::io::Result<Reply> {
    let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    s.write_all(bytes)?;
    let mut all = Vec::new();
    s.read_to_end(&mut all)?;
    let at = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(std::io::ErrorKind::InvalidData)?;
    let head = String::from_utf8_lossy(&all[..at]).into_owned();
    Ok(Reply {
        status: head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0),
        head,
        body: all[at + 4..].to_vec(),
    })
}

impl Phone {
    pub fn ask(&self, method: &str, path: &str, more: &str, body: &[u8]) -> std::io::Result<Reply> {
        let mut b = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nCookie: sendforge={}\r\nX-SendForge: 1\r\n\
             Connection: close\r\nContent-Length: {}\r\n{more}\r\n",
            self.port,
            self.cookie,
            body.len()
        )
        .into_bytes();
        b.extend_from_slice(body);
        raw(self.port, &b)
    }
    pub fn get(&self, path: &str) -> std::io::Result<Reply> {
        self.ask("GET", path, "", b"")
    }
    pub fn post(&self, path: &str, v: Value) -> std::io::Result<Reply> {
        self.ask("POST", path, "", v.to_string().as_bytes())
    }
    pub fn pair(port: u16, how: Value) -> std::io::Result<(Phone, u16)> {
        let mut p = Phone {
            port,
            cookie: String::new(),
        };
        let r = p.post("/api/pair", how)?;
        let c = r.header("set-cookie").and_then(|c| c.split(['=', ';']).nth(1));
        p.cookie = c.unwrap_or_default().into();
        Ok((p, r.status))
    }
    /// The whole way of one file, in parts.
    pub fn send(&self, name: &str, data: &[u8], part: usize) -> std::io::Result<Reply> {
        let r = self.post(
            "/api/upload",
            json!({"name": name, "size": data.len(), "modified": 1_700_000_000_000i64}),
        )?;
        let id = r.json()["id"].as_str().unwrap_or_default().to_string();
        let mut last = r;
        for (i, c) in data.chunks(part).enumerate() {
            last = self.ask("PUT", &format!("/api/upload/{id}?offset={}", i * part), "", c)?;
        }
        Ok(last)
    }
}

pub fn quiet_hub(folder: std::path::PathBuf, ask: bool) -> Arc<Hub> {
    let r = Rules {
        folder,
        ask,
        remember: true,
    };
    Hub::new(r, "Home PC".into(), Box::new(|| {}))
}

pub fn run() -> i32 {
    let mut bad = 0;
    let mut check = |name: &str, r: Result<String, String>| match r {
        Ok(s) => println!("ok    {name}{}", if s.is_empty() { s } else { format!(": {s}") }),
        Err(e) => {
            bad += 1;
            println!("FAIL  {name}: {e}");
        }
    };
    if let Err(e) = steps(&mut check) {
        check("the connection inside this PC", Err(e.kind().to_string()));
    }
    println!(
        "{}",
        if bad == 0 {
            "All checks passed."
        } else {
            "Some checks failed."
        }
    );
    i32::from(bad > 0)
}

fn steps(check: &mut dyn FnMut(&str, Result<String, String>)) -> std::io::Result<()> {
    let is = |ok: bool, good: &str| {
        if ok {
            Ok(good.to_string())
        } else {
            Err("wrong result".to_string())
        }
    };
    let tmp = TempDir::new("selftest");
    let hub = quiet_hub(tmp.0.join("received"), false);
    let server = Server::start(hub.clone(), Ipv4Addr::LOCALHOST, 0)?;
    let look = hub.look(&Default::default()).unwrap_or_default();

    let page = Phone {
        port: server.port,
        cookie: String::new(),
    }
    .get("/")?;
    check(
        "the page",
        is(page.status == 200 && page.body.starts_with(b"<!DOCTYPE"), ""),
    );
    let (stranger, s) = Phone::pair(server.port, json!({"key": "WRONG", "name": "x"}))?;
    let closed = stranger.get("/api/state")?.status == 401;
    check("a stranger stays out", is(s == 401 && closed, ""));
    let (p, s) = Phone::pair(server.port, json!({"key": look.key, "name": "Phone"}))?;
    check("connect with the code", is(s == 200 && !p.cookie.is_empty(), ""));

    let data: Vec<u8> = (0..20_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let t = std::time::Instant::now();
    let r = p.send("Trip/film.mp4", &data, 8 * 1024 * 1024)?;
    let got = std::fs::read(tmp.0.join("received").join("Trip").join("film.mp4")).unwrap_or_default();
    let speed = data.len() as f64 / t.elapsed().as_secs_f64().max(0.001);
    check(
        "a file from the phone",
        is(
            r.json()["complete"] == true && got == data,
            &format!("{}/s inside this PC", crate::sys::size_text(speed as u64)),
        ),
    );
    let r = p.post("/api/text", json!({"text": "سڵاو\nhello"}))?;
    check("text from the phone", is(r.status == 200, ""));

    hub.share(vec![tmp.0.join("received")]);
    hub.share(vec![tmp.0.join("received").join("Trip").join("film.mp4")]);
    let state = p.get("/api/state")?.json();
    let id = |i: usize| state["items"][i]["id"].as_str().unwrap_or_default().to_string();
    let r = p.get(&format!("/api/file/{}", id(1)))?;
    check("a file to the phone", is(r.status == 200 && r.body == data, ""));
    let r = p.ask(
        "GET",
        &format!("/api/file/{}", id(1)),
        "Range: bytes=19999990-\r\n",
        b"",
    )?;
    check(
        "going on after a break",
        is(r.status == 206 && r.body == data[19_999_990..], ""),
    );
    let r = p.get(&format!("/api/zip/{}", id(0)))?;
    check(
        "a folder as ZIP",
        is(
            r.status == 200 && r.header("content-length") == Some(&r.body.len().to_string()),
            "",
        ),
    );
    hub.close();
    Ok(())
}
