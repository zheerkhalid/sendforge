//! A small web server part: reads requests and writes answers. Everything that
//! arrives is untrusted, so sizes are bounded and every wait has an end.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
/// How long a quiet connection is kept for the next request.
const IDLE: Duration = Duration::from_secs(40);
/// How long the first lines of a request may take in all.
const HEAD: Duration = Duration::from_secs(10);
/// How long the network may be silent in the middle of a file.
const BODY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    pub length: Option<u64>,
    pub close: bool,
}

#[derive(Debug, PartialEq)]
pub enum Bad {
    /// The other side is gone, or stayed silent.
    Gone,
    /// Answer with this status, then close.
    Status(u16),
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.0.eq_ignore_ascii_case(name))
            .map(|h| h.1.as_str())
    }
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|q| q.0 == name).map(|q| q.1.as_str())
    }
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.header("cookie")?
            .split(';')
            .filter_map(|c| c.trim().split_once('='))
            .find(|c| c.0 == name)
            .map(|c| c.1)
    }
}

fn unpercent(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3)?;
            if !h.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Reads the head of a request that ends with an empty line.
pub fn parse(head: &[u8]) -> Result<Request, Bad> {
    let mut h = [httparse::EMPTY_HEADER; 64];
    let mut r = httparse::Request::new(&mut h);
    match r.parse(head) {
        Ok(httparse::Status::Complete(_)) => {}
        Err(httparse::Error::TooManyHeaders) => return Err(Bad::Status(431)),
        _ => return Err(Bad::Status(400)),
    }
    let target = r.path.unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.starts_with('/') {
        return Err(Bad::Status(400));
    }
    let mut q = Request {
        method: r.method.unwrap_or_default().into(),
        path: unpercent(path).ok_or(Bad::Status(400))?,
        close: r.version != Some(1),
        ..Default::default()
    };
    for p in query.split('&').filter(|p| !p.is_empty()).take(20) {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        q.query.push((
            unpercent(k).ok_or(Bad::Status(400))?,
            unpercent(v).ok_or(Bad::Status(400))?,
        ));
    }
    for x in r.headers.iter() {
        let v = String::from_utf8_lossy(x.value).trim().to_string();
        match x.name.to_ascii_lowercase().as_str() {
            // Two ways to say how long a request is would allow tricks.
            "transfer-encoding" => return Err(Bad::Status(411)),
            "content-length" => {
                if q.length.is_some() || v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Bad::Status(400));
                }
                q.length = Some(v.parse().map_err(|_| Bad::Status(413))?);
            }
            "host" if q.header("host").is_some() => return Err(Bad::Status(400)),
            "connection" if v.to_ascii_lowercase().contains("close") => q.close = true,
            _ => {}
        }
        q.headers.push((x.name.to_string(), v));
    }
    Ok(q)
}

/// A range that lies outside the file.
#[derive(Debug, PartialEq)]
pub struct Outside;

/// The part of a file a browser asks for: `Ok(None)` is all of it.
pub fn range(header: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, Outside> {
    let Some(r) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return Ok(None);
    };
    // Several parts at once are never needed; the whole file is allowed instead.
    if r.contains(',') {
        return Ok(None);
    }
    let Some((a, b)) = r.split_once('-') else {
        return Ok(None);
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        let n: u64 = match b.parse() {
            Ok(n) => n,
            Err(_) => return Ok(None),
        };
        if n == 0 || size == 0 {
            return Err(Outside);
        }
        return Ok(Some((size - n.min(size), size - 1)));
    }
    let Ok(a) = a.parse::<u64>() else { return Ok(None) };
    if a >= size {
        return Err(Outside);
    }
    let b = match b {
        "" => size - 1,
        b => match b.parse::<u64>() {
            Ok(b) if b >= a => b.min(size - 1),
            _ => return Ok(None),
        },
    };
    Ok(Some((a, b)))
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Error",
    }
}

pub const PATIENCE: Duration = Duration::from_secs(60);

/// One connection of a browser.
pub struct Conn {
    s: TcpStream,
    /// Read, but not used yet.
    buf: Vec<u8>,
    /// What is still to come of the current request.
    left: u64,
    /// The browser wants only the head of the answer.
    pub head_only: bool,
}

impl Conn {
    pub fn new(s: TcpStream) -> io::Result<Conn> {
        s.set_nodelay(true)?;
        s.set_write_timeout(Some(PATIENCE))?;
        Ok(Conn {
            s,
            buf: Vec::new(),
            left: 0,
            head_only: false,
        })
    }

    /// How long the other side may take nothing before the connection ends.
    pub fn patience(&mut self, t: Duration) {
        let _ = self.s.set_write_timeout(Some(t));
    }

    pub fn request(&mut self) -> Result<Request, Bad> {
        let start = Instant::now();
        let mut began = (!self.buf.is_empty()).then_some(start);
        let mut seen = 0;
        loop {
            let from = seen.max(3) - 3;
            if let Some(i) = self.buf[from.min(self.buf.len())..]
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
            {
                let end = from + i + 4;
                if end > MAX_HEAD {
                    return Err(Bad::Status(431));
                }
                let r = parse(&self.buf[..end])?;
                self.buf.drain(..end);
                self.left = r.length.unwrap_or(0);
                return Ok(r);
            }
            if self.buf.len() > MAX_HEAD {
                return Err(Bad::Status(431));
            }
            seen = self.buf.len();
            let end = began.map_or(start + IDLE, |b| b + HEAD);
            let wait = end.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                return Err(Bad::Gone);
            }
            let _ = self.s.set_read_timeout(Some(wait));
            let mut b = [0u8; 4096];
            match self.s.read(&mut b) {
                Ok(0) | Err(_) => return Err(Bad::Gone),
                Ok(n) => {
                    began.get_or_insert_with(Instant::now);
                    self.buf.extend_from_slice(&b[..n]);
                }
            }
        }
    }

    /// Reads from the body of the current request; 0 at its end.
    pub fn read_body(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let max = (b.len() as u64).min(self.left) as usize;
        if max == 0 {
            return Ok(0);
        }
        let n = if self.buf.is_empty() {
            self.s.set_read_timeout(Some(BODY))?;
            match self.s.read(&mut b[..max])? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => n,
            }
        } else {
            let n = max.min(self.buf.len());
            b[..n].copy_from_slice(&self.buf[..n]);
            self.buf.drain(..n);
            n
        };
        self.left -= n as u64;
        Ok(n)
    }

    /// A short body, whole.
    pub fn small_body(&mut self, max: usize) -> Result<Vec<u8>, Bad> {
        if self.left > max as u64 {
            return Err(Bad::Status(413));
        }
        let end = Instant::now() + BODY;
        let mut v = vec![0u8; self.left as usize];
        let mut at = 0;
        while at < v.len() {
            if Instant::now() > end {
                return Err(Bad::Gone);
            }
            at += self.read_body(&mut v[at..]).map_err(|_| Bad::Gone)?;
        }
        Ok(v)
    }

    /// Reads what is left of a refused request, so that the answer arrives.
    /// Returns false when the connection has to be closed instead.
    pub fn skip_body(&mut self, max: u64) -> bool {
        if self.left > max {
            return false;
        }
        let end = Instant::now() + Duration::from_secs(20);
        let mut b = vec![0u8; 64 * 1024];
        while self.left > 0 {
            if Instant::now() > end || self.read_body(&mut b).is_err() {
                return false;
            }
        }
        true
    }

    pub fn go_on(&mut self) -> io::Result<()> {
        self.s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
    }

    pub fn head(&mut self, status: u16, length: u64, headers: &[(&str, String)]) -> io::Result<()> {
        let mut h = format!("HTTP/1.1 {status} {}\r\nContent-Length: {length}\r\n", reason(status));
        for (k, v) in headers {
            // A line break in a value would let it add lines of its own.
            let v: String = v.chars().filter(|c| !c.is_control()).collect();
            h.push_str(&format!("{k}: {v}\r\n"));
        }
        h.push_str("\r\n");
        self.s.write_all(h.as_bytes())
    }

    pub fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
        self.s.write_all(b)
    }

    /// Ends the connection so that the last answer still arrives.
    pub fn end(mut self) {
        let _ = self.s.shutdown(std::net::Shutdown::Write);
        let _ = self.s.set_read_timeout(Some(Duration::from_millis(500)));
        let mut b = [0u8; 8192];
        for _ in 0..64 {
            if !matches!(self.s.read(&mut b), Ok(n) if n > 0) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        let r = parse(b"GET /api/f%20x?a=1%26&b HTTP/1.1\r\nHost: h\r\nCookie: x=1; sf=abc\r\n\r\n").unwrap();
        assert_eq!(
            (r.path.as_str(), r.arg("a"), r.arg("b")),
            ("/api/f x", Some("1&"), Some(""))
        );
        assert_eq!((r.cookie("sf"), r.cookie("s"), r.close), (Some("abc"), None, false));
        for (t, s) in [
            ("GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nContent-Length: +1\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nContent-Length: 99999999999999999999999\r\n\r\n", 413),
            ("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", 411),
            ("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            ("GET http://x/ HTTP/1.1\r\n\r\n", 400),
            ("GET /%zz HTTP/1.1\r\n\r\n", 400),
            ("GET /%+1 HTTP/1.1\r\n\r\n", 400),
            ("GET /%ff HTTP/1.1\r\n\r\n", 400),
            ("nonsense\r\n\r\n", 400),
        ] {
            assert_eq!(parse(t.as_bytes()), Err(Bad::Status(s)), "{t}");
        }
        let many = format!("GET / HTTP/1.1\r\n{}\r\n", "A: b\r\n".repeat(70));
        assert_eq!(parse(many.as_bytes()), Err(Bad::Status(431)));
    }

    #[test]
    fn ranges() {
        let r = |h: &str| range(Some(h), 100);
        assert_eq!(range(None, 5), Ok(None));
        assert_eq!(r("bytes=0-"), Ok(Some((0, 99))));
        assert_eq!(r("bytes=10-19"), Ok(Some((10, 19))));
        assert_eq!(r("bytes=90-500"), Ok(Some((90, 99))));
        assert_eq!(r("bytes=-5"), Ok(Some((95, 99))));
        assert_eq!(r("bytes=-500"), Ok(Some((0, 99))));
        assert_eq!(r("bytes=100-"), Err(Outside));
        assert_eq!(r("bytes=-0"), Err(Outside));
        assert_eq!(range(Some("bytes=0-"), 0), Err(Outside));
        for odd in ["bytes=5-2", "bytes=a-b", "bytes=1-2,4-5", "items=1-2", "bytes=5"] {
            assert_eq!(r(odd), Ok(None), "{odd}");
        }
    }
}
