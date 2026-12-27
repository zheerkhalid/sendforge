//! What the window and the phones share: who is connected, what is offered to
//! the phones, and what arrives from them. No file or network work happens
//! while the lock is held.

use crate::clock;
use crate::config::{Got, Known, MAX_GOT, MAX_KNOWN};
use crate::names;
use crate::secret;
use crate::sys::{self, io_message};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A phone whose page was not heard for this long is shown as away.
pub const AWAY: Duration = Duration::from_secs(32);
/// An interrupted file waits this long for its phone.
const WAITS: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_SHARES: usize = 2000;
const MAX_TEXT: usize = 1024 * 1024;
/// All texts in the list together; the oldest make room.
const ALL_TEXTS: usize = 8 * 1024 * 1024;
/// Without news for this long, a file waits for its phone.
const QUIET: Duration = Duration::from_secs(30);
const MAX_UPLOADS: usize = 64;
const MAX_DEVICES: usize = 100;
const WRONG_CODES: u32 = 5;
/// After so many new numbers without a right one the digits are switched off:
/// three digits would be found by a program that goes on trying.
const ROUNDS: u32 = 3;
const PAUSE: Duration = Duration::from_secs(30);
/// Room that is left on the drive.
const SPARE: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    hash: String,
    pub allowed: bool,
    pub seen: Option<Instant>,
    pub ip: String,
    pub last: clock::Stamp,
}

impl Device {
    pub fn here(&self) -> bool {
        self.seen.is_some_and(|s| s.elapsed() < AWAY)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    File(PathBuf),
    /// Files and bytes inside, once counted.
    Folder(PathBuf, Option<(usize, u64)>),
    Text(Arc<str>),
}

#[derive(Clone, Debug)]
pub struct Share {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub what: What,
    /// The phones that have it.
    pub taken: Vec<String>,
    /// Bytes sent and to send, while a phone fetches it.
    pub going: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Coming,
    /// The connection was lost; the phone may go on.
    Waiting,
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    /// The phone it comes from; empty for things of an earlier time.
    pub device: String,
    pub got: Got,
    pub state: State,
    pub done: u64,
    /// Bytes per second.
    pub speed: f64,
}

struct Upload {
    device: String,
    size: u64,
    done: u64,
    rel: PathBuf,
    part: PathBuf,
    folder: PathBuf,
    modified: Option<std::time::SystemTime>,
    file: Arc<Mutex<Option<std::fs::File>>>,
    /// Goes up with every new request; an older one then stops writing.
    turn: Arc<AtomicU64>,
    touched: Instant,
    mark: (Instant, u64),
}

/// What this program does by itself when something arrives.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A phone connected for the first time.
    NewDevice(String),
    File(Got),
    Text(Got),
    Failed(String, String),
}

#[derive(Clone, Debug)]
pub struct Rules {
    pub folder: PathBuf,
    pub ask: bool,
    pub remember: bool,
}

struct Inner {
    /// Counts what phones can see.
    version: u64,
    /// Counts everything.
    tick: u64,
    rules: Rules,
    key: String,
    code: String,
    wrong: u32,
    rounds: u32,
    pause: Option<Instant>,
    devices: Vec<Device>,
    shares: Vec<Share>,
    items: Vec<Item>,
    uploads: HashMap<String, Upload>,
    /// Complete, and just being moved to their names.
    finishing: std::collections::HashSet<String>,
    sending: HashMap<u64, Sending>,
    fetches: Vec<Fetch>,
    /// Goes up when the list of received things changes.
    listed: u64,
    next: u64,
    events: Vec<Event>,
    open: bool,
}

/// One connection that carries a download, or a part of it.
struct Sending {
    fetch: u64,
    start: u64,
    done: u64,
}

/// What a phone has of one download, also from more than one try.
struct Fetch {
    id: u64,
    device: String,
    /// What is inside, and from where to where.
    shares: Vec<(String, u64, u64)>,
    total: u64,
    /// In order, without overlaps; connections that go on are not in it.
    parts: Vec<(u64, u64)>,
    complete: bool,
}

/// How far a phone is with one offered thing.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub share: String,
    pub done: u64,
    pub total: u64,
    pub going: bool,
    pub complete: bool,
}

/// Puts pieces in order and joins those that touch.
fn joined(mut v: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    v.retain(|p| p.1 > p.0);
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(v.len());
    for p in v {
        match out.last_mut() {
            Some(l) if p.0 <= l.1 => l.1 = l.1.max(p.1),
            _ => out.push(p),
        }
    }
    out
}

/// A copy for the window.
#[derive(Clone, Default)]
pub struct Look {
    pub tick: u64,
    pub key: String,
    pub code: String,
    pub devices: Vec<Device>,
    pub shares: Vec<Share>,
    pub items: Vec<Item>,
    pub busy: bool,
    pub listed: u64,
}

pub struct Hub {
    inner: Mutex<Inner>,
    changed: Condvar,
    notify: Box<dyn Fn() + Send + Sync>,
    pub pc: String,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Refused {
    /// Not paired, or removed.
    Unknown,
    WrongCode,
    TooManyTries,
    /// Only the QR code works, until somebody asks for a new code here.
    DigitsOff,
    Gone,
    /// The file has this many bytes already.
    Offset(u64),
    Full(String),
    Invalid(&'static str),
    Storage(String),
    /// The phone started the same part again.
    Replaced,
    Connection,
}

impl Hub {
    pub fn new(rules: Rules, pc: String, notify: Box<dyn Fn() + Send + Sync>) -> Arc<Hub> {
        Arc::new(Hub {
            inner: Mutex::new(Inner {
                version: 1,
                tick: 1,
                rules,
                key: secret::pair_key(),
                code: secret::code(),
                wrong: 0,
                rounds: 0,
                pause: None,
                devices: vec![],
                shares: vec![],
                items: vec![],
                uploads: HashMap::new(),
                finishing: Default::default(),
                sending: HashMap::new(),
                fetches: vec![],
                listed: 0,
                next: 0,
                events: vec![],
                open: true,
            }),
            changed: Condvar::new(),
            notify,
            pc,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic elsewhere must not end the program: the data stays usable.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Tells the window; `phones`: also the pages that wait for news.
    fn news(&self, mut g: MutexGuard<Inner>, phones: bool) {
        g.tick += 1;
        if phones {
            g.version += 1;
        }
        drop(g);
        if phones {
            self.changed.notify_all();
        }
        (self.notify)();
    }

    pub fn look(&self, old: &Look) -> Option<Look> {
        let g = self.lock();
        (g.tick != old.tick).then(|| Look {
            tick: g.tick,
            key: g.key.clone(),
            code: g.code.clone(),
            devices: g.devices.clone(),
            shares: g.shares.clone(),
            items: g.items.clone(),
            busy: !g.sending.is_empty() || g.items.iter().any(|i| i.state == State::Coming),
            listed: g.listed,
        })
    }

    pub fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.lock().events)
    }

    pub fn remembers(&self) -> bool {
        self.lock().rules.remember
    }

    pub fn set_rules(&self, r: Rules) {
        self.lock().rules = r;
    }

    /// Ends all waiting; used when the program closes.
    pub fn close(&self) {
        let mut g = self.lock();
        g.open = false;
        let open: Vec<Upload> = g.uploads.drain().map(|u| u.1).collect();
        drop(g);
        self.changed.notify_all();
        // Not under the lock: a writer holds its file and may wait for it.
        for u in open {
            let _ = std::fs::remove_file(u.discard());
        }
    }

    // ---- Phones ------------------------------------------------------------

    /// A new QR code and number; phones that are connected stay.
    pub fn new_key(&self) {
        let mut g = self.lock();
        g.key = secret::pair_key();
        g.code = secret::code();
        g.wrong = 0;
        g.rounds = 0;
        self.news(g, false);
    }

    pub fn load_known(&self, known: &[Known]) {
        let mut g = self.lock();
        for k in known {
            g.devices.push(Device {
                id: k.id.clone(),
                name: names::clean_text(&k.name, 40),
                hash: k.hash.clone(),
                allowed: true,
                seen: None,
                ip: String::new(),
                last: k.last,
            });
        }
        self.news(g, false);
    }

    pub fn known(&self) -> Vec<Known> {
        let mut v: Vec<Known> = self
            .lock()
            .devices
            .iter()
            .filter(|d| d.allowed)
            .map(|d| Known {
                id: d.id.clone(),
                name: d.name.clone(),
                hash: d.hash.clone(),
                last: d.last,
            })
            .collect();
        v.sort_by_key(|k| std::cmp::Reverse(k.last));
        v.truncate(MAX_KNOWN);
        v
    }

    /// Lets a phone in that shows the key of the QR code or the number.
    /// Returns what its browser has to show from now on.
    pub fn pair(&self, key: Option<&str>, code: Option<&str>, name: &str, ip: &str) -> Result<String, Refused> {
        let mut g = self.lock();
        let by_key = key.is_some_and(|k| secret::same(k, &g.key));
        if !by_key {
            let Some(c) = code else { return Err(Refused::Unknown) };
            if g.code.is_empty() {
                return Err(Refused::DigitsOff);
            }
            if g.pause.is_some_and(|p| p.elapsed() < PAUSE) {
                return Err(Refused::TooManyTries);
            }
            let digits: String = c.chars().filter(char::is_ascii_digit).collect();
            if !secret::same(&digits, &g.code) {
                g.wrong += 1;
                if g.wrong >= WRONG_CODES {
                    // Guessing starts from zero again, with a new number.
                    g.wrong = 0;
                    g.rounds += 1;
                    g.pause = Some(Instant::now());
                    let off = g.rounds >= ROUNDS;
                    g.code = if off { String::new() } else { secret::code() };
                    self.news(g, false);
                    return Err(if off { Refused::DigitsOff } else { Refused::TooManyTries });
                }
                return Err(Refused::WrongCode);
            }
            g.wrong = 0;
            g.rounds = 0;
        }
        if g.devices.len() >= MAX_DEVICES {
            // The one that was away longest makes room.
            let i = (0..g.devices.len()).min_by_key(|&i| (g.devices[i].here(), g.devices[i].last));
            if let Some(i) = i {
                g.devices.remove(i);
            }
        }
        let session = secret::session();
        let name = match names::clean_text(name, 40) {
            n if n.is_empty() => "Phone".to_string(),
            n => n,
        };
        let mut free = name.clone();
        let mut n = 2;
        while g.devices.iter().any(|d| d.name == free) {
            free = format!("{name} ({n})");
            n += 1;
        }
        let allowed = !g.rules.ask;
        g.devices.push(Device {
            id: secret::id(),
            name: free.clone(),
            hash: secret::hash(&session),
            allowed,
            seen: Some(Instant::now()),
            ip: ip.into(),
            last: clock::now(),
        });
        g.events.push(Event::NewDevice(free));
        self.news(g, true);
        Ok(session)
    }

    /// The phone that belongs to a browser's key. Marks it as present.
    pub fn who(&self, session: &str, ip: &str) -> Option<Device> {
        let h = secret::hash(session);
        let mut g = self.lock();
        let d = g.devices.iter_mut().find(|d| secret::same(&d.hash, &h))?;
        let back = !d.here() || d.ip != ip;
        d.seen = Some(Instant::now());
        d.last = clock::now();
        d.ip = ip.into();
        let d = d.clone();
        if back {
            self.news(g, false);
        }
        Some(d)
    }

    pub fn allow(&self, id: &str) {
        let mut g = self.lock();
        if let Some(d) = g.devices.iter_mut().find(|d| d.id == id) {
            d.allowed = true;
        }
        self.news(g, true);
    }

    pub fn remove_device(&self, id: &str) {
        let mut g = self.lock();
        g.devices.retain(|d| d.id != id);
        g.fetches.retain(|f| f.device != id);
        let gone: Vec<String> = g
            .uploads
            .iter()
            .filter(|u| u.1.device == id)
            .map(|u| u.0.clone())
            .collect();
        let mut open = vec![];
        for u in gone {
            open.extend(g.uploads.remove(&u));
            g.set(&u, State::Failed("The phone was disconnected.".into()));
        }
        self.news(g, true);
        for u in open {
            let _ = std::fs::remove_file(u.discard());
        }
    }

    pub fn rename_device(&self, id: &str, name: &str) {
        let name = names::clean_text(name, 40);
        if name.is_empty() {
            return;
        }
        let mut g = self.lock();
        if let Some(d) = g.devices.iter_mut().find(|d| d.id == id) {
            d.name = name;
        }
        self.news(g, true);
    }

    fn allowed(g: &Inner, id: &str) -> Result<String, Refused> {
        g.devices
            .iter()
            .find(|d| d.id == id && d.allowed)
            .map(|d| d.name.clone())
            .ok_or(Refused::Unknown)
    }

    // ---- To the phone --------------------------------------------------------

    /// Offers files and folders. Returns how many could not be offered.
    pub fn share(self: &Arc<Self>, paths: Vec<PathBuf>) -> usize {
        let mut new = vec![];
        let mut bad = 0;
        for p in paths {
            // Full paths, so that they stay right.
            let p = std::path::absolute(&p).unwrap_or(p);
            let Ok(m) = std::fs::metadata(&p) else {
                bad += 1;
                continue;
            };
            let name = p.file_name().map_or_else(
                || p.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let what = if m.is_dir() {
                What::Folder(p, None)
            } else {
                What::File(p)
            };
            new.push(Share {
                id: secret::id(),
                name,
                size: if m.is_dir() { 0 } else { m.len() },
                what,
                taken: vec![],
                going: None,
            });
        }
        let mut count = vec![];
        let mut g = self.lock();
        for s in new {
            // The same file again: only once, with its size of today.
            if let Some(old) = g.shares.iter_mut().find(|o| same_place(&o.what, &s.what)) {
                old.size = s.size;
                old.taken.clear();
                let id = old.id.clone();
                if let What::Folder(p, n) = &mut old.what {
                    *n = None;
                    count.push((id.clone(), p.clone()));
                }
                g.forget_fetches(&id);
                continue;
            }
            if g.shares.len() >= MAX_SHARES {
                bad += 1;
                continue;
            }
            if let What::Folder(p, _) = &s.what {
                count.push((s.id.clone(), p.clone()));
            }
            g.shares.push(s);
        }
        self.news(g, true);
        for (id, p) in count {
            let me = self.clone();
            let _ = std::thread::Builder::new().name("count".into()).spawn(move || {
                let r = crate::zipper::collect(std::slice::from_ref(&p));
                let mut g = me.lock();
                if let Some(s) = g.shares.iter_mut().find(|s| s.id == id) {
                    match r {
                        Ok(e) => {
                            let files = e.iter().filter(|e| !e.dir).count();
                            s.size = e.iter().map(|e| e.size).sum();
                            s.what = What::Folder(p, Some((files, s.size)));
                        }
                        Err(e) => {
                            let name = s.name.clone();
                            g.shares.retain(|s| s.id != id);
                            let why = if e.to_string() == "too many files" {
                                "The folder has too many files to send at once.".into()
                            } else {
                                io_message(&e)
                            };
                            g.events.push(Event::Failed(name, why));
                        }
                    }
                }
                me.news(g, true);
            });
        }
        bad
    }

    /// Offers a text. `false`: it is too long and has to go as a file.
    pub fn share_text(&self, text: &str) -> bool {
        if text.len() > MAX_TEXT {
            return false;
        }
        if text.trim().is_empty() {
            return true;
        }
        let mut g = self.lock();
        g.shares.push(Share {
            id: secret::id(),
            name: names::clean_text(text.trim().lines().next().unwrap_or_default(), 80),
            size: text.len() as u64,
            what: What::Text(text.into()),
            taken: vec![],
            going: None,
        });
        self.news(g, true);
        true
    }

    pub fn unshare(&self, id: Option<&str>) {
        let mut g = self.lock();
        g.shares.retain(|s| id.is_some_and(|i| s.id != i));
        match id {
            Some(i) => g.forget_fetches(i),
            None => g.fetches.clear(),
        }
        self.news(g, true);
    }

    pub fn shares(&self, device: &str) -> Result<Vec<Share>, Refused> {
        let g = self.lock();
        Self::allowed(&g, device)?;
        Ok(g.shares.clone())
    }

    pub fn find_share(&self, device: &str, id: &str) -> Result<Share, Refused> {
        let g = self.lock();
        Self::allowed(&g, device)?;
        g.shares.iter().find(|s| s.id == id).cloned().ok_or(Refused::Gone)
    }

    /// Waits until phones have something new to see, or a while passed.
    pub fn wait(&self, version: u64, longest: Duration) -> u64 {
        let end = Instant::now() + longest;
        let mut g = self.lock();
        while g.version == version && g.open {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            g = self.changed.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        g.version
    }

    pub fn version(&self) -> u64 {
        self.lock().version
    }

    /// Whether this phone may still have this.
    pub fn offered(&self, device: &str, share: &str) -> bool {
        let g = self.lock();
        g.open && Self::allowed(&g, device).is_ok() && g.shares.iter().any(|s| s.id == share)
    }

    /// How far this phone is with everything it saved or is saving.
    pub fn progress(&self, device: &str) -> Vec<Progress> {
        let g = self.lock();
        let mut all: HashMap<&str, Progress> = HashMap::new();
        // The newest last, so that it counts when a thing was fetched twice.
        for f in g.fetches.iter().filter(|f| f.device == device) {
            let mut parts = f.parts.clone();
            let mut going = false;
            for s in g.sending.values().filter(|s| s.fetch == f.id) {
                parts.push((s.start, s.done));
                going = true;
            }
            let parts = joined(parts);
            for (id, a, b) in &f.shares {
                let done = parts.iter().map(|p| p.1.min(*b).saturating_sub(p.0.max(*a))).sum();
                let p = Progress {
                    share: id.clone(),
                    done,
                    total: b - a,
                    going,
                    complete: f.complete,
                };
                if going || all.get(id.as_str()).is_none_or(|o| !o.going) {
                    all.insert(id, p);
                }
            }
        }
        all.into_values().collect()
    }

    /// A download begins, `done` bytes after its start: these things, each
    /// with the bytes from where to where it lies.
    pub fn send_begin(
        self: &Arc<Self>,
        device: &str,
        shares: Vec<(String, u64, u64)>,
        done: u64,
        total: u64,
    ) -> SendGuard {
        let mut g = self.lock();
        g.next += 1;
        let n = g.next;
        let old = g
            .fetches
            .iter()
            .position(|f| f.device == device && f.total == total && f.shares == shares);
        let fetch = match old {
            Some(i) => {
                let mut f = g.fetches.remove(i);
                if done == 0 {
                    // From the beginning: the phone kept nothing.
                    f.parts.clear();
                    f.complete = false;
                }
                f
            }
            None => {
                // What this phone did with the same things before is history.
                let busy: Vec<u64> = g.sending.values().map(|s| s.fetch).collect();
                let new: std::collections::HashSet<&str> = shares.iter().map(|x| x.0.as_str()).collect();
                g.fetches.retain_mut(|f| {
                    if f.device != device || busy.contains(&f.id) {
                        return true;
                    }
                    let n = f.shares.len();
                    f.shares.retain(|x| !new.contains(x.0.as_str()));
                    // Half a ZIP is only of use whole.
                    !f.shares.is_empty() && (f.complete || f.shares.len() == n)
                });
                Fetch {
                    id: n,
                    device: device.into(),
                    shares,
                    total,
                    parts: vec![],
                    complete: false,
                }
            }
        };
        let id = fetch.id;
        // Withdrawn in this very moment: then `sent` finds nothing and stops.
        let offered: std::collections::HashSet<&str> = g.shares.iter().map(|s| s.id.as_str()).collect();
        if fetch.shares.iter().all(|s| offered.contains(s.0.as_str())) {
            g.fetches.push(fetch);
        }
        g.sending.insert(
            n,
            Sending {
                fetch: id,
                start: done,
                done,
            },
        );
        g.show_sending();
        // Its page begins to ask how far it is.
        self.news(g, true);
        SendGuard {
            hub: self.clone(),
            n,
            told: Instant::now(),
            held: 0,
        }
    }

    // ---- From the phone --------------------------------------------------------

    pub fn text(&self, device: &str, text: &str) -> Result<(), Refused> {
        if text.trim().is_empty() {
            return Err(Refused::Invalid("There is no text."));
        }
        if text.len() > MAX_TEXT {
            return Err(Refused::Invalid("The text is too long. Send it as a file."));
        }
        let mut g = self.lock();
        let from = Self::allowed(&g, device)?;
        // Line breaks and tabs stay; other control characters do not.
        let text: String = text
            .replace("\r\n", "\n")
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        let got = Got {
            from,
            name: names::clean_text(text.trim().lines().next().unwrap_or_default(), 80),
            size: text.len() as u64,
            path: None,
            text: Some(text.into()),
            when: clock::now(),
        };
        g.push_done(got.clone(), device);
        g.events.push(Event::Text(got));
        self.news(g, false);
        Ok(())
    }

    /// Prepares for a file. `rel` may name folders: "Trip/a.jpg".
    pub fn upload(&self, device: &str, rel: &str, size: u64, modified_ms: Option<i64>) -> Result<String, Refused> {
        self.expire();
        let rel = names::safe_path(rel);
        let (folder, open) = {
            let g = self.lock();
            Self::allowed(&g, device)?;
            if g.uploads.values().filter(|u| u.device == device).count() >= MAX_UPLOADS {
                return Err(Refused::Invalid("Too many files at once."));
            }
            let open: u64 = g.uploads.values().map(|u| u.size - u.done).sum();
            (g.rules.folder.clone(), open)
        };
        std::fs::create_dir_all(&folder).map_err(|e| Refused::Storage(io_message(&e)))?;
        if let Some(free) = sys::free_space(&folder) {
            if free < size.saturating_add(open).saturating_add(SPARE) {
                return Err(Refused::Full(format!(
                    "The PC has only {} free, and this needs {}.",
                    sys::size_text(free),
                    sys::size_text(size)
                )));
            }
        }
        let id = secret::id();
        let part = folder.join(format!("{PART}{id}.part"));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .map_err(|e| Refused::Storage(io_message(&e)))?;
        let modified = modified_ms
            .filter(|m| (0..4_102_444_800_000).contains(m))
            .map(|m| std::time::UNIX_EPOCH + Duration::from_millis(m as u64));
        let mut g = self.lock();
        let from = match Self::allowed(&g, device) {
            Ok(f) if g.open => f,
            _ => {
                drop(g);
                drop(file);
                let _ = std::fs::remove_file(&part);
                return Err(Refused::Unknown);
            }
        };
        g.uploads.insert(
            id.clone(),
            Upload {
                device: device.into(),
                size,
                done: 0,
                part,
                folder,
                modified,
                file: Arc::new(Mutex::new(Some(file))),
                turn: Arc::default(),
                touched: Instant::now(),
                mark: (Instant::now(), 0),
                rel: rel.clone(),
            },
        );
        g.items.push(Item {
            id: id.clone(),
            device: device.into(),
            got: Got {
                from,
                name: rel.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                size,
                when: clock::now(),
                ..Default::default()
            },
            state: State::Coming,
            done: 0,
            speed: 0.0,
        });
        g.trim();
        self.news(g, false);
        if size == 0 {
            self.finish(&id)?;
        }
        Ok(id)
    }

    /// How much of a file has arrived, and whether it is complete: the last
    /// answer may have been lost on the way to the phone.
    pub fn upload_state(&self, device: &str, id: &str) -> Result<(u64, bool), Refused> {
        let mut g = self.lock();
        Self::allowed(&g, device)?;
        // It gets its name right now; the answer comes with the result.
        let end = Instant::now() + Duration::from_secs(20);
        while g.finishing.contains(id) && Instant::now() < end {
            drop(g);
            std::thread::sleep(Duration::from_millis(30));
            g = self.lock();
        }
        if let Some(u) = g.uploads.get(id).filter(|u| u.device == device) {
            return Ok((u.done, false));
        }
        g.items
            .iter()
            .find(|i| i.id == id && i.state == State::Done && i.device == device)
            .map(|i| (i.got.size, true))
            .ok_or(Refused::Gone)
    }

    /// Writes one part of a file. `read` gives its bytes until it returns 0.
    /// Returns how much has arrived, and whether the file is complete.
    pub fn upload_part(
        &self,
        device: &str,
        id: &str,
        offset: u64,
        length: u64,
        read: &mut dyn FnMut(&mut [u8]) -> std::io::Result<usize>,
    ) -> Result<(u64, bool), Refused> {
        let (file, turns, turn, size) = {
            let mut g = self.lock();
            Self::allowed(&g, device)?;
            let u = g
                .uploads
                .get_mut(id)
                .filter(|u| u.device == device)
                .ok_or(Refused::Gone)?;
            let turn = u.turn.fetch_add(1, Ordering::SeqCst) + 1;
            u.touched = Instant::now();
            (u.file.clone(), u.turn.clone(), turn, u.size)
        };
        {
            // Waits for a write of the request before this one.
            let _f = file.lock().unwrap_or_else(|e| e.into_inner());
            let mut g = self.lock();
            let u = g.uploads.get_mut(id).ok_or(Refused::Gone)?;
            if u.done != offset {
                return Err(Refused::Offset(u.done));
            }
            if length > size - offset {
                return Err(Refused::Invalid("The file is longer than announced."));
            }
            u.mark = (Instant::now(), u.done);
            if g.set(id, State::Coming) {
                self.news(g, false);
            }
        }
        let mut buf = vec![0u8; 256 * 1024];
        let mut at = offset;
        let end = offset + length;
        let mut told = Instant::now();
        while at < end {
            let n = match read(&mut buf) {
                Ok(n) if n > 0 => n.min((end - at) as usize),
                _ => {
                    // Lost: what arrived stays, and the phone may go on.
                    if turns.load(Ordering::SeqCst) == turn {
                        self.wait_for_phone(id);
                    }
                    return Err(Refused::Connection);
                }
            };
            let mut f = file.lock().unwrap_or_else(|e| e.into_inner());
            if turns.load(Ordering::SeqCst) != turn {
                return Err(Refused::Replaced);
            }
            let Some(h) = f.as_mut() else { return Err(Refused::Gone) };
            let r = h.seek(SeekFrom::Start(at)).and_then(|_| h.write_all(&buf[..n]));
            if let Err(e) = r {
                drop(f);
                let m = io_message(&e);
                self.fail(id, &m);
                return Err(Refused::Storage(m));
            }
            at += n as u64;
            let mut g = self.lock();
            // Still under the file's lock: `done` and the file agree.
            let Some(u) = g.uploads.get_mut(id) else {
                return Err(Refused::Gone);
            };
            u.done = at;
            u.touched = Instant::now();
            let mark = u.mark;
            if told.elapsed() > Duration::from_millis(120) || at == end {
                told = Instant::now();
                let s = mark.0.elapsed().as_secs_f64();
                let speed = if s > 0.3 { (at - mark.1) as f64 / s } else { 0.0 };
                // It may have been quiet for a while.
                g.set(id, State::Coming);
                if let Some(i) = g.items.iter_mut().find(|i| i.id == id) {
                    i.done = at;
                    if speed > 0.0 {
                        i.speed = speed;
                    }
                }
                self.news(g, false);
            }
        }
        if at == size {
            self.finish(id)?;
            return Ok((at, true));
        }
        Ok((at, false))
    }

    pub fn cancel_upload(&self, device: &str, id: &str) -> Result<(), Refused> {
        {
            let g = self.lock();
            Self::allowed(&g, device)?;
            if g.uploads.get(id).is_none_or(|u| u.device != device) {
                return Err(Refused::Gone);
            }
        }
        self.drop_upload(id, None);
        Ok(())
    }

    /// Stops a file from the window.
    pub fn stop_item(&self, id: &str) {
        self.drop_upload(id, None);
    }

    fn drop_upload(&self, id: &str, why: Option<&str>) {
        let mut g = self.lock();
        let Some(u) = g.uploads.remove(id) else { return };
        match why {
            Some(w) => {
                g.set(id, State::Failed(w.into()));
                let name = u.rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
                g.events.push(Event::Failed(name, w.into()));
            }
            None => g.items.retain(|i| i.id != id),
        }
        self.news(g, false);
        let _ = std::fs::remove_file(u.discard());
    }

    fn fail(&self, id: &str, why: &str) {
        self.drop_upload(id, Some(why));
    }

    fn wait_for_phone(&self, id: &str) {
        let mut g = self.lock();
        if g.uploads.contains_key(id) && g.set(id, State::Waiting) {
            self.news(g, false);
        }
    }

    /// Notices files whose phone went away, and gives up on them later.
    /// To be called every few seconds.
    pub fn expire(&self) {
        self.expire_after(QUIET);
    }

    fn expire_after(&self, quiet: Duration) {
        let mut g = self.lock();
        let still: Vec<String> = g
            .uploads
            .iter()
            .filter(|u| u.1.touched.elapsed() >= quiet)
            .map(|u| u.0.clone())
            .collect();
        let mut some = false;
        for id in still {
            some |= g.set(&id, State::Waiting);
        }
        if some {
            self.news(g, false);
        } else {
            drop(g);
        }
        let old: Vec<String> = self
            .lock()
            .uploads
            .iter()
            .filter(|u| u.1.touched.elapsed() > WAITS)
            .map(|u| u.0.clone())
            .collect();
        for id in old {
            self.fail(&id, "The phone did not come back to finish it.");
        }
    }

    /// Gives a complete file its name.
    fn finish(&self, id: &str) -> Result<(), Refused> {
        let u = {
            let mut g = self.lock();
            let Some(u) = g.uploads.remove(id) else {
                return Err(Refused::Gone);
            };
            g.finishing.insert(id.into());
            u
        };
        let r = u.store();
        let mut g = self.lock();
        g.finishing.remove(id);
        g.listed += 1;
        match r {
            Ok(p) => {
                let mut got = None;
                if let Some(i) = g.items.iter_mut().find(|i| i.id == id) {
                    i.state = State::Done;
                    i.done = u.size;
                    i.got.name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    i.got.path = Some(p);
                    i.got.when = clock::now();
                    got = Some(i.got.clone());
                }
                if let Some(got) = got {
                    g.events.push(Event::File(got));
                }
                self.news(g, false);
                Ok(())
            }
            Err(e) => {
                let m = io_message(&e);
                g.set(id, State::Failed(m.clone()));
                let name = u.rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
                g.events.push(Event::Failed(name, m.clone()));
                self.news(g, false);
                let _ = std::fs::remove_file(&u.part);
                Err(Refused::Storage(m))
            }
        }
    }

    // ---- The list of what arrived ---------------------------------------------

    pub fn load_got(&self, got: Vec<Got>) {
        let mut g = self.lock();
        for x in got {
            g.push_done(x, "");
        }
        self.news(g, false);
    }

    pub fn got(&self) -> Vec<Got> {
        self.lock()
            .items
            .iter()
            .filter(|i| i.state == State::Done)
            .map(|i| i.got.clone())
            .collect()
    }

    /// Takes finished things off the list; the files stay.
    pub fn forget(&self, id: Option<&str>) {
        let mut g = self.lock();
        g.items
            .retain(|i| matches!(i.state, State::Coming | State::Waiting) || id.is_some_and(|x| x != i.id));
        g.listed += 1;
        self.news(g, false);
    }

    /// For the demo and pictures.
    pub fn demo(&self, f: impl FnOnce(&mut Vec<Device>, &mut Vec<Share>, &mut Vec<Item>)) {
        let mut g = self.lock();
        let Inner {
            devices, shares, items, ..
        } = &mut *g;
        f(devices, shares, items);
        self.news(g, true);
    }
}

pub fn demo_device(name: &str, session: &str) -> Device {
    Device {
        id: secret::id(),
        name: name.into(),
        hash: secret::hash(session),
        allowed: true,
        seen: Some(Instant::now() + Duration::from_secs(3600)),
        ip: "192.168.1.30".into(),
        last: clock::now(),
    }
}

fn same_place(a: &What, b: &What) -> bool {
    match (a, b) {
        (What::File(a), What::File(b)) | (What::Folder(a, _), What::Folder(b, _)) => a == b,
        _ => false,
    }
}

impl Inner {
    /// Returns whether something changed.
    fn set(&mut self, id: &str, s: State) -> bool {
        match self.items.iter_mut().find(|i| i.id == id) {
            Some(i) if i.state != s => {
                i.state = s;
                i.speed = 0.0;
                true
            }
            _ => false,
        }
    }

    fn push_done(&mut self, got: Got, device: &str) {
        self.listed += 1;
        self.items.push(Item {
            id: secret::id(),
            device: device.into(),
            done: got.size,
            got,
            state: State::Done,
            speed: 0.0,
        });
        self.trim();
    }

    fn trim(&mut self) {
        let long = |i: &Item| i.got.text.as_ref().map_or(0, |t| t.len());
        let mut all: usize = self.items.iter().map(long).sum();
        self.items.retain(|i| {
            let drop = all > ALL_TEXTS && long(i) > 0;
            all -= if drop { long(i) } else { 0 };
            !drop
        });
        while self.items.len() > MAX_GOT + MAX_UPLOADS {
            let Some(i) = self
                .items
                .iter()
                .position(|i| !matches!(i.state, State::Coming | State::Waiting))
            else {
                return;
            };
            self.items.remove(i);
        }
    }

    fn show_sending(&mut self) {
        let mut all: HashMap<&str, (u64, u64)> = HashMap::new();
        for s in self.sending.values() {
            let Some(f) = self.fetches.iter().find(|f| f.id == s.fetch) else {
                continue;
            };
            for (id, a, b) in &f.shares {
                let x = all.entry(id).or_default();
                x.0 += s.done.clamp(*a, *b) - a;
                x.1 += b - a;
            }
        }
        for s in &mut self.shares {
            s.going = all.get(s.id.as_str()).copied();
        }
    }

    /// Something is no longer offered, or is a different thing now.
    fn forget_fetches(&mut self, share: &str) {
        for f in self.fetches.iter_mut().filter(|f| f.complete) {
            f.shares.retain(|s| s.0 != share);
        }
        self.fetches
            .retain(|f| !f.shares.is_empty() && f.shares.iter().all(|s| s.0 != share));
    }
}

/// Files that are not complete yet carry this name.
const PART: &str = ".sendforge-";

/// Removes what an interrupted run left behind.
pub fn sweep(folder: &Path) {
    let day = Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let ours = n
            .strip_prefix(PART)
            .and_then(|r| r.strip_suffix(".part"))
            .is_some_and(|i| i.len() == 24 && i.bytes().all(|b| b.is_ascii_hexdigit()));
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|m| m.elapsed().is_ok_and(|a| a > day));
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

impl Upload {
    /// Closes the file and returns the name to delete.
    fn discard(self) -> PathBuf {
        self.turn.fetch_add(1, Ordering::SeqCst);
        self.file.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.part
    }

    fn store(&self) -> std::io::Result<PathBuf> {
        self.turn.fetch_add(1, Ordering::SeqCst);
        let f = self.file.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(f) = f else {
            return Err(std::io::ErrorKind::NotFound.into());
        };
        let name = self.rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if names::marked(&name) {
            // Windows and Office are then as careful as with a download.
            let mut s = self.part.as_os_str().to_os_string();
            s.push(":Zone.Identifier");
            let _ = std::fs::write(s, "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        if let Some(t) = self.modified {
            let _ = f.set_modified(t);
        }
        drop(f);
        let to = self.folder.join(&self.rel);
        std::fs::create_dir_all(&self.folder)?;
        let to = folders(&self.folder, &self.rel)?.join(to.file_name().unwrap_or_default());
        for n in 1..100_000 {
            let to = names::numbered(&to, n);
            if sys::move_new(&self.part, &to)? {
                return Ok(to);
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

/// Makes the folders of `rel`. Where a file has the name already, the folder
/// gets a number.
fn folders(base: &Path, rel: &Path) -> std::io::Result<PathBuf> {
    let mut dir = base.to_path_buf();
    for part in rel.parent().into_iter().flat_map(Path::components) {
        let name = part.as_os_str().to_string_lossy();
        let mut n = 1;
        dir = loop {
            let d = if n == 1 {
                dir.join(&*name)
            } else {
                dir.join(format!("{name} ({n})"))
            };
            match std::fs::create_dir(&d) {
                Ok(()) => break d,
                Err(_) if d.is_dir() => break d,
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists || n > 1000 => return Err(e),
                Err(_) => n += 1,
            }
        };
    }
    Ok(dir)
}

/// Counts what is sent; the entry disappears when the connection ends.
pub struct SendGuard {
    hub: Arc<Hub>,
    n: u64,
    told: Instant,
    held: u64,
}

impl SendGuard {
    /// `false`: the phone was disconnected or this is no longer offered, so
    /// nothing more may be sent.
    #[must_use]
    pub fn sent(&mut self, bytes: u64) -> bool {
        self.held += bytes;
        if self.told.elapsed() <= Duration::from_millis(120) {
            return true;
        }
        self.told = Instant::now();
        let mut g = self.hub.lock();
        let Some(s) = g.sending.get_mut(&self.n) else {
            return false;
        };
        s.done += std::mem::take(&mut self.held);
        let fetch = s.fetch;
        // Gone with the phone, or with what it fetched.
        let Some(f) = g.fetches.iter().find(|f| f.id == fetch) else {
            return false;
        };
        let id = f.device.clone();
        // A phone that is busy with a download is not away.
        if let Some(d) = g.devices.iter_mut().find(|d| d.id == id) {
            d.seen = Some(d.seen.map_or(Instant::now(), |s| s.max(Instant::now())));
        }
        let go = Hub::allowed(&g, &id).is_ok();
        g.show_sending();
        self.hub.news(g, false);
        go
    }
}

impl Drop for SendGuard {
    fn drop(&mut self) {
        let mut g = self.hub.lock();
        let ended = g.sending.remove(&self.n);
        let found = ended.and_then(|s| Some((g.fetches.iter().position(|f| f.id == s.fetch)?, s)));
        if let Some((i, s)) = found {
            let f = &mut g.fetches[i];
            f.parts.push((s.start, s.done + self.held));
            f.parts = joined(std::mem::take(&mut f.parts));
            // A phone has a file when it got all of it, maybe in several tries.
            if f.total == 0 || f.parts == [(0, f.total)] {
                f.complete = true;
                let ids: std::collections::HashSet<String> = f.shares.iter().map(|x| x.0.clone()).collect();
                let device = f.device.clone();
                if let Some(name) = g.devices.iter().find(|d| d.id == device).map(|d| d.name.clone()) {
                    for x in g.shares.iter_mut().filter(|x| ids.contains(&x.id)) {
                        if !x.taken.contains(&name) {
                            x.taken.push(name.clone());
                        }
                    }
                }
            }
        }
        g.show_sending();
        self.hub.news(g, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    fn hub(d: &TempDir, ask: bool) -> Arc<Hub> {
        let r = Rules {
            folder: d.0.join("in"),
            ask,
            remember: true,
        };
        Hub::new(r, "PC".into(), Box::new(|| {}))
    }

    fn phone(h: &Arc<Hub>, name: &str) -> String {
        let key = h.lock().key.clone();
        let s = h.pair(Some(&key), None, name, "1").unwrap();
        h.who(&s, "1").unwrap().id
    }

    fn bytes(mut b: &[u8]) -> impl FnMut(&mut [u8]) -> std::io::Result<usize> + '_ {
        move |o| std::io::Read::read(&mut b, o)
    }

    #[test]
    fn only_the_key_or_the_number_let_a_phone_in() {
        let d = TempDir::new("pair");
        let h = hub(&d, false);
        assert_eq!(h.pair(None, None, "x", ""), Err(Refused::Unknown));
        assert_eq!(h.pair(Some(""), None, "x", ""), Err(Refused::Unknown));
        assert!(h.who("", "").is_none() && h.who("abc", "").is_none());
        let code = h.lock().code.clone();
        let spaced = format!(" {} {}", &code[..1], &code[1..]);
        let s = h.pair(None, Some(&spaced), "My\n phone", "1").unwrap();
        assert_eq!(h.who(&s, "1").unwrap().name, "My phone");
        let wrong = if code == "000" { "001" } else { "000" };
        for _ in 0..4 {
            assert_eq!(h.pair(None, Some(wrong), "x", ""), Err(Refused::WrongCode));
        }
        assert_eq!(h.pair(None, Some(wrong), "x", ""), Err(Refused::TooManyTries));
        // The old number is void, and even the new one has to wait.
        let new = h.lock().code.clone();
        assert_eq!(h.pair(None, Some(&new), "x", ""), Err(Refused::TooManyTries));
        assert!(h.who(&s, "1").is_some());
        let key = h.lock().key.clone();
        h.new_key();
        assert_eq!(h.pair(Some(&key), None, "x", ""), Err(Refused::Unknown));
    }

    #[test]
    fn the_digits_cannot_be_tried_for_ever() {
        let d = TempDir::new("rounds");
        let h = hub(&d, false);
        let mut tries = 0;
        loop {
            // The pause between two rounds, without waiting for it.
            h.lock().pause = None;
            let code = h.lock().code.clone();
            let wrong = if code == "000" { "001" } else { "000" };
            tries += 1;
            assert!(tries < 100);
            if h.pair(None, Some(wrong), "x", "") == Err(Refused::DigitsOff) {
                break;
            }
        }
        assert_eq!(tries, 15);
        h.lock().pause = None;
        // No number is right any more, also not an empty one.
        for c in ["", "000", "x"] {
            assert_eq!(h.pair(None, Some(c), "x", ""), Err(Refused::DigitsOff));
        }
        let key = h.lock().key.clone();
        assert!(h.pair(Some(&key), None, "x", "").is_ok());
        h.new_key();
        let code = h.lock().code.clone();
        assert!(h.pair(None, Some(&code), "x", "").is_ok());
    }

    #[test]
    fn progress_of_several_connections_and_files() {
        let d = TempDir::new("progress");
        let h = hub(&d, false);
        let (p, other) = (phone(&h, "A"), phone(&h, "B"));
        for n in ["a", "b"] {
            std::fs::write(d.0.join(n), n).unwrap();
        }
        h.share(vec![d.0.join("a"), d.0.join("b")]);
        let ids: Vec<String> = h.shares(&p).unwrap().iter().map(|s| s.id.clone()).collect();
        let at = |i: usize| {
            let v = h.progress(&p);
            let x = v.iter().find(|x| x.share == ids[i]).cloned();
            x.map(|x| (x.done, x.total, x.going, x.complete))
        };
        let one = || vec![(ids[0].clone(), 0, 100)];
        assert_eq!(at(0), None);
        // Some browsers fetch the end while the start still comes.
        let mut first = h.send_begin(&p, one(), 0, 100);
        let mut last = h.send_begin(&p, one(), 60, 100);
        first.held = 30;
        last.held = 40;
        drop(last);
        assert_eq!(at(0), Some((40, 100, true, false)));
        drop(first);
        assert_eq!(at(0), Some((70, 100, false, false)));
        assert!(h.shares(&p).unwrap()[0].taken.is_empty());
        let mut rest = h.send_begin(&p, one(), 30, 100);
        rest.held = 30;
        drop(rest);
        assert_eq!(at(0), Some((100, 100, false, true)));
        assert_eq!(h.shares(&p).unwrap()[0].taken, ["A"]);
        // Both in one ZIP: the first is through, the second at its half.
        let mut zip = h.send_begin(&p, vec![(ids[0].clone(), 0, 50), (ids[1].clone(), 50, 90)], 0, 100);
        zip.told -= Duration::from_secs(1);
        assert!(zip.sent(70));
        assert_eq!(
            (at(0), at(1)),
            (Some((50, 50, true, false)), Some((20, 40, true, false)))
        );
        assert_eq!(h.shares(&p).unwrap()[1].going, Some((20, 40)));
        drop(zip);
        // Half a ZIP is of no use, so nothing in it counts as saved.
        assert_eq!(at(0), Some((50, 50, false, false)));
        assert!(h.shares(&p).unwrap()[1].taken.is_empty() && h.progress(&other).is_empty());
        h.unshare(Some(&ids[1]));
        assert!(h.progress(&p).is_empty());
    }

    #[test]
    fn asking_first_and_disconnecting() {
        let d = TempDir::new("ask");
        let h = hub(&d, true);
        let id = phone(&h, "A");
        assert_eq!(h.text(&id, "hello"), Err(Refused::Unknown));
        assert!(h.upload(&id, "a", 1, None).is_err() && h.shares(&id).is_err() && h.known().is_empty());
        h.allow(&id);
        h.text(&id, "hello").unwrap();
        let u = h.upload(&id, "a", 10, None).unwrap();
        h.remove_device(&id);
        assert_eq!(h.upload_part(&id, &u, 0, 1, &mut bytes(b"x")), Err(Refused::Unknown));
        assert_eq!(std::fs::read_dir(d.0.join("in")).unwrap().count(), 0);
    }

    #[test]
    fn known_phones_come_back() {
        let d = TempDir::new("known");
        let h = hub(&d, false);
        let key = h.lock().key.clone();
        let s = h.pair(Some(&key), None, "A", "1").unwrap();
        let k = h.known();
        assert!(!serde_json::to_string(&k).unwrap().contains(&s));
        let h2 = hub(&d, false);
        h2.load_known(&k);
        assert_eq!(h2.who(&s, "2").unwrap().name, "A");
    }

    #[test]
    fn a_file_in_parts_with_a_lost_connection() {
        let d = TempDir::new("parts");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        let other = phone(&h, "B");
        let u = h.upload(&p, "../Trip/a.bin", 10, Some(1_600_000_000_000)).unwrap();
        assert_eq!(h.upload_part(&p, &u, 0, 4, &mut bytes(b"0123")), Ok((4, false)));
        // Two of four bytes, then the connection is gone.
        assert_eq!(h.upload_part(&p, &u, 4, 4, &mut bytes(b"45")), Err(Refused::Connection));
        assert_eq!(h.lock().items[0].state, State::Waiting);
        assert_eq!(h.upload_state(&p, &u), Ok((6, false)));
        assert_eq!(
            h.upload_part(&p, &u, 4, 4, &mut bytes(b"4567")),
            Err(Refused::Offset(6))
        );
        assert!(h.upload_part(&p, &u, 6, 5, &mut bytes(b"6789x")).is_err());
        // Another phone can neither see nor touch it.
        assert_eq!(h.upload_state(&other, &u), Err(Refused::Gone));
        assert_eq!(h.cancel_upload(&other, &u), Err(Refused::Gone));
        assert_eq!(h.upload_part(&p, &u, 6, 4, &mut bytes(b"6789")), Ok((10, true)));
        let f = d.0.join("in").join("Trip").join("a.bin");
        assert_eq!(std::fs::read(&f).unwrap(), b"0123456789");
        let t = std::fs::metadata(&f).unwrap().modified().unwrap();
        assert_eq!(
            t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            1_600_000_000
        );
        assert!(h
            .events()
            .iter()
            .any(|e| matches!(e, Event::File(g) if g.path.as_ref() == Some(&f))));
        // The same name again gets a number.
        let u = h.upload(&p, "Trip/a.bin", 0, None).unwrap();
        assert_eq!(h.upload_state(&p, &u), Ok((0, true)));
        assert_eq!(h.upload_state(&other, &u), Err(Refused::Gone));
        assert!(d.0.join("in").join("Trip").join("a (2).bin").exists());
    }

    #[test]
    fn a_new_try_replaces_a_stuck_one() {
        let d = TempDir::new("turns");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        let u = h.upload(&p, "a", 6, None).unwrap();
        let mut n = 0;
        let r = h.upload_part(&p, &u, 0, 6, &mut |b| {
            n += 1;
            if n == 2 {
                // Meanwhile the phone starts over from where the PC is.
                assert_eq!(h.upload_part(&p, &u, 3, 3, &mut bytes(b"XYZ")), Ok((6, true)));
            }
            b[..3].copy_from_slice(b"abc");
            Ok(3)
        });
        assert_eq!(r, Err(Refused::Replaced));
        assert_eq!(std::fs::read(d.0.join("in").join("a")).unwrap(), b"abcXYZ");
    }

    #[test]
    fn programs_are_marked_and_leftovers_go() {
        let d = TempDir::new("mark");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        for n in ["run.exe", "photo.jpg", "old.doc"] {
            let u = h.upload(&p, n, 1, None).unwrap();
            h.upload_part(&p, &u, 0, 1, &mut bytes(b"x")).unwrap();
        }
        let zone = |n: &str| std::fs::read_to_string(d.0.join("in").join(format!("{n}:Zone.Identifier")));
        assert!(zone("run.exe").unwrap().contains("ZoneId=3") && zone("photo.jpg").is_err() && zone("old.doc").is_ok());
        let old = d.0.join("in").join(format!("{PART}{}.part", "a".repeat(24)));
        let mine = d.0.join("in").join(".sendforge-notes.part");
        for f in [&old, &mine] {
            std::fs::write(f, "x").unwrap();
            let t = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
            std::fs::File::options()
                .write(true)
                .open(f)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        sweep(&d.0.join("in"));
        assert!(!old.exists() && mine.exists());
        // Closing removes a file that is not complete.
        h.upload(&p, "half", 5, None).unwrap();
        assert_eq!(std::fs::read_dir(d.0.join("in")).unwrap().count(), 5);
        h.close();
        assert_eq!(std::fs::read_dir(d.0.join("in")).unwrap().count(), 4);
    }

    #[test]
    fn a_folder_named_like_a_file() {
        let d = TempDir::new("clash");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        for (n, to) in [
            ("Trip", "Trip"),
            ("Trip/a", "Trip (2)/a"),
            ("Trip/b", "Trip (2)/b"),
            ("x/y/z", "x/y/z"),
        ] {
            let u = h.upload(&p, n, 1, None).unwrap();
            assert_eq!(h.upload_part(&p, &u, 0, 1, &mut bytes(b"x")), Ok((1, true)));
            assert!(d.0.join("in").join(to).is_file(), "{to}");
        }
        // Renaming the phone does not hide what it sent.
        let u = h.upload(&p, "late", 0, None).unwrap();
        h.rename_device(&p, "B");
        assert_eq!(h.upload_state(&p, &u), Ok((0, true)));
    }

    #[test]
    fn a_quiet_phone_does_not_keep_the_pc_busy() {
        let d = TempDir::new("quiet");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        let u = h.upload(&p, "a", 4, None).unwrap();
        h.upload_part(&p, &u, 0, 2, &mut bytes(b"ab")).unwrap();
        h.expire();
        assert!(h.look(&Look::default()).unwrap().busy);
        h.expire_after(Duration::ZERO);
        let l = h.look(&Look::default()).unwrap();
        assert!(!l.busy && l.items[0].state == State::Waiting);
        assert_eq!(h.upload_part(&p, &u, 2, 2, &mut bytes(b"cd")), Ok((4, true)));
    }

    #[test]
    fn many_long_texts_can_be_loaded_again() {
        let d = TempDir::new("texts");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        // Quotes need twice the room in the file.
        for i in 0..12 {
            h.text(&p, &format!("{i}{}", "\"".repeat(1_000_000))).unwrap();
        }
        let f = crate::config::got_path(&d.0);
        crate::store::save(&f, &h.got()).unwrap();
        let s = crate::config::load(&d.0);
        assert!(s.notes.is_empty() && s.got.len() == 8);
        assert!(s.got[7].text.as_ref().unwrap().starts_with("11"));
    }

    #[test]
    fn no_room_is_said_before_sending() {
        let d = TempDir::new("room");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        assert!(matches!(h.upload(&p, "a", u64::MAX, None), Err(Refused::Full(_))));
        assert!(matches!(h.upload(&p, "a", 1 << 60, None), Err(Refused::Full(_))));
    }

    #[test]
    fn sharing() {
        let d = TempDir::new("share");
        let h = hub(&d, false);
        let p = phone(&h, "A");
        let f = d.0.join("f.txt");
        std::fs::write(&f, "abc").unwrap();
        let v = h.version();
        assert_eq!(h.share(vec![f.clone(), f.clone(), d.0.join("none"), d.0.clone()]), 1);
        h.share_text("  ");
        h.share_text("hello\nworld");
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let s = h.shares(&p).unwrap();
            assert_eq!(s.len(), 3);
            if matches!(s[1].what, What::Folder(_, Some((1, 3)))) {
                break;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(h.wait(v, Duration::from_secs(9)) > v);
        let id = h.shares(&p).unwrap()[0].id.clone();
        let get = |from, n| {
            let mut g = h.send_begin(&p, vec![(id.clone(), 0, 3)], from, 3);
            assert_eq!(h.shares(&p).unwrap()[0].going, Some((from, 3)));
            assert!(g.sent(n));
            drop(g);
            h.shares(&p).unwrap()[0].taken.len()
        };
        // Only the last byte, then the first one: not all of it yet.
        assert_eq!((get(2, 1), get(0, 1)), (0, 0));
        // Going on where it stopped.
        assert_eq!(get(1, 2), 1);
        let s = h.shares(&p).unwrap();
        assert!(s[0].going.is_none() && s[0].taken == ["A"] && s[1].taken.is_empty());
        // The same folder again is counted again.
        h.share(vec![d.0.clone()]);
        let end = Instant::now() + Duration::from_secs(5);
        while !matches!(h.shares(&p).unwrap()[1].what, What::Folder(_, Some((1, 3)))) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!h.share_text(&"y".repeat(MAX_TEXT + 1)) && h.share_text(&"ش".repeat(300_000)));
        assert_eq!(h.shares(&p).unwrap()[3].size, 600_000);
        h.unshare(Some(&id));
        assert_eq!(h.find_share(&p, &id).unwrap_err(), Refused::Gone);
        h.unshare(None);
        assert!(h.shares(&p).unwrap().is_empty());
    }
}
