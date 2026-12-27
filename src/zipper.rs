//! A ZIP file that is made while it is sent. Its length is known before the
//! first byte, so the phone can show how far it is.
//!
//! Contents are put into "stored" Deflate blocks: photos and videos do not get
//! smaller, and unlike plain stored entries every unpacker accepts these with
//! the checksum behind the data.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const BLOCK: usize = 65_535;
const BIG: u64 = 0xFFFF_FFFF;
pub const MAX_ENTRIES: usize = 100_000;

pub struct Entry {
    pub path: PathBuf,
    /// With `/`, as it stands in the ZIP.
    pub name: String,
    pub size: u64,
    pub dir: bool,
    /// Date and time the way ZIP stores them.
    pub time: (u16, u16),
    /// Which of the things given to `collect` it belongs to.
    pub root: usize,
}

fn packed(size: u64) -> u64 {
    size + 5 * size.div_ceil(BLOCK as u64).max(1)
}

/// Whether the long form of sizes is needed for this entry.
fn long(e: &Entry) -> bool {
    !e.dir && packed(e.size) >= BIG
}

fn local_len(e: &Entry) -> u64 {
    let n = e.name.len() as u64;
    if e.dir {
        30 + n
    } else if long(e) {
        30 + n + 20 + packed(e.size) + 24
    } else {
        30 + n + packed(e.size) + 16
    }
}

fn central_len(e: &Entry, offset: u64) -> u64 {
    46 + e.name.len() as u64 + extra(e, offset).len() as u64
}

/// The long numbers that do not fit into the fields of the directory.
fn extra(e: &Entry, offset: u64) -> Vec<u8> {
    let mut v = Vec::new();
    if long(e) {
        v.extend_from_slice(&e.size.to_le_bytes());
        v.extend_from_slice(&packed(e.size).to_le_bytes());
    }
    if offset >= BIG {
        v.extend_from_slice(&offset.to_le_bytes());
    }
    if v.is_empty() {
        return v;
    }
    let mut x = vec![1, 0];
    x.extend_from_slice(&(v.len() as u16).to_le_bytes());
    x.extend(v);
    x
}

fn needs_long_end(count: usize, start: u64, size: u64) -> bool {
    count >= 0xFFFF || start >= BIG || size >= BIG
}

/// The exact number of bytes `write` will send.
pub fn length(entries: &[Entry]) -> u64 {
    let (mut at, mut dir) = (0u64, 0u64);
    for e in entries {
        dir += central_len(e, at);
        at += local_len(e);
    }
    let end = if needs_long_end(entries.len(), at, dir) {
        56 + 20 + 22
    } else {
        22
    };
    at + dir + end
}

/// Where each of the `n` things given to `collect` begins and ends in the ZIP.
pub fn spans(entries: &[Entry], n: usize) -> Vec<(u64, u64)> {
    let mut v = vec![(0, 0); n];
    let mut at = 0u64;
    for e in entries {
        let end = at + local_len(e);
        if let Some(s) = v.get_mut(e.root) {
            if s.1 == 0 {
                s.0 = at;
            }
            s.1 = end;
        }
        at = end;
    }
    v
}

/// Differs when the ZIP would. A download that was cut off may only go on
/// with exactly the same bytes.
pub fn mark(entries: &[Entry]) -> String {
    let mut s = String::new();
    for e in entries {
        s.push_str(&format!(
            "{}\n{}\n{} {} {}\n",
            e.path.display(),
            e.name,
            e.size,
            e.time.0,
            e.time.1
        ));
    }
    crate::secret::hash(&s)
}

fn head(e: &Entry, w: &mut Vec<u8>) {
    let version: u16 = if long(e) { 45 } else { 20 };
    // Names are UTF-8; sizes of files come behind the data.
    let flags: u16 = 0x0800 | if e.dir { 0 } else { 8 };
    let method: u16 = if e.dir { 0 } else { 8 };
    for v in [version, flags, method, e.time.1, e.time.0] {
        w.extend_from_slice(&v.to_le_bytes());
    }
}

/// Sends the ZIP. A file that became shorter or unreadable meanwhile is an
/// error: the download then fails visibly instead of being quietly wrong.
pub fn write(entries: &[Entry], out: &mut dyn Write) -> io::Result<()> {
    let mut at = 0u64;
    let mut dir = Vec::new();
    let mut buf = vec![0u8; BLOCK + 5];
    for e in entries {
        let (big, pk) = (long(e), packed(e.size));
        let mut h = b"PK\x03\x04".to_vec();
        head(e, &mut h);
        // Without a checksum yet. Long entries must say so in both places.
        let s32: u32 = if big { u32::MAX } else { 0 };
        for v in [0, s32, s32] {
            h.extend_from_slice(&v.to_le_bytes());
        }
        h.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        h.extend_from_slice(&(if big { 20u16 } else { 0 }).to_le_bytes());
        h.extend_from_slice(e.name.as_bytes());
        if big {
            h.extend_from_slice(&[1, 0, 16, 0]);
            h.extend_from_slice(&[0; 16]);
        }
        out.write_all(&h)?;
        let mut crc = crc32fast::Hasher::new();
        if !e.dir {
            let mut f = std::fs::File::open(&e.path)?;
            let mut left = e.size;
            loop {
                let n = left.min(BLOCK as u64) as usize;
                f.read_exact(&mut buf[5..5 + n])?;
                crc.update(&buf[5..5 + n]);
                left -= n as u64;
                buf[0] = u8::from(left == 0);
                buf[1..3].copy_from_slice(&(n as u16).to_le_bytes());
                buf[3..5].copy_from_slice(&(!(n as u16)).to_le_bytes());
                out.write_all(&buf[..5 + n])?;
                if left == 0 {
                    break;
                }
            }
        }
        let crc = crc.finalize();
        if !e.dir {
            let mut d = b"PK\x07\x08".to_vec();
            d.extend_from_slice(&crc.to_le_bytes());
            if big {
                d.extend_from_slice(&pk.to_le_bytes());
                d.extend_from_slice(&e.size.to_le_bytes());
            } else {
                d.extend_from_slice(&(pk as u32).to_le_bytes());
                d.extend_from_slice(&(e.size as u32).to_le_bytes());
            }
            out.write_all(&d)?;
        }
        let x = extra(e, at);
        dir.extend_from_slice(b"PK\x01\x02");
        dir.extend_from_slice(&45u16.to_le_bytes());
        head(e, &mut dir);
        dir.extend_from_slice(&(if e.dir { 0 } else { crc }).to_le_bytes());
        let size32 = |v: u64| {
            if e.dir {
                0
            } else if big {
                u32::MAX
            } else {
                v as u32
            }
        };
        dir.extend_from_slice(&size32(pk).to_le_bytes());
        dir.extend_from_slice(&size32(e.size).to_le_bytes());
        dir.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        dir.extend_from_slice(&(x.len() as u16).to_le_bytes());
        dir.extend_from_slice(&[0; 6]);
        dir.extend_from_slice(&(if e.dir { 0x10u32 } else { 0 }).to_le_bytes());
        dir.extend_from_slice(&(at.min(BIG) as u32).to_le_bytes());
        dir.extend_from_slice(e.name.as_bytes());
        dir.extend_from_slice(&x);
        at += local_len(e);
    }
    out.write_all(&dir)?;
    let (n, size) = (entries.len(), dir.len() as u64);
    let mut end = Vec::new();
    if needs_long_end(n, at, size) {
        end.extend_from_slice(b"PK\x06\x06");
        end.extend_from_slice(&44u64.to_le_bytes());
        end.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for v in [n as u64, n as u64, size, at] {
            end.extend_from_slice(&v.to_le_bytes());
        }
        end.extend_from_slice(b"PK\x06\x07\0\0\0\0");
        end.extend_from_slice(&(at + size).to_le_bytes());
        end.extend_from_slice(&1u32.to_le_bytes());
    }
    end.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    let n16 = n.min(0xFFFF) as u16;
    end.extend_from_slice(&n16.to_le_bytes());
    end.extend_from_slice(&n16.to_le_bytes());
    end.extend_from_slice(&(size.min(BIG) as u32).to_le_bytes());
    end.extend_from_slice(&(at.min(BIG) as u32).to_le_bytes());
    end.extend_from_slice(&[0, 0]);
    out.write_all(&end)
}

fn dos_time(t: Option<std::time::SystemTime>) -> (u16, u16) {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    use windows::Win32::System::Time::FileTimeToSystemTime;
    let first = (0x21, 0);
    let Some(d) = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) else {
        return first;
    };
    let n = (d.as_secs() + 11_644_473_600) * 10_000_000;
    let f = FILETIME {
        dwLowDateTime: n as u32,
        dwHighDateTime: (n >> 32) as u32,
    };
    let (mut l, mut s) = (FILETIME::default(), SYSTEMTIME::default());
    // SAFETY: plain structures that live for the calls.
    if unsafe { FileTimeToLocalFileTime(&f, &mut l).and_then(|()| FileTimeToSystemTime(&l, &mut s)) }.is_err()
        || !(1980..2108).contains(&s.wYear)
    {
        return first;
    }
    (
        ((s.wYear - 1980) << 9) | (s.wMonth << 5) | s.wDay,
        (s.wHour << 11) | (s.wMinute << 5) | (s.wSecond / 2),
    )
}

/// Whether something can go into a ZIP: it is there, and no link.
pub fn fits(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink())
}

/// Everything in `roots`, folders with their contents. Links are left out:
/// they could lead anywhere on this PC.
pub fn collect(roots: &[PathBuf]) -> io::Result<Vec<Entry>> {
    let mut out: Vec<Entry> = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (i, r) in roots.iter().enumerate() {
        let from = out.len();
        let base = r
            .file_name()
            .map_or_else(|| "Drive".into(), |n| n.to_string_lossy().into_owned());
        let mut name = base.clone();
        let mut n = 2;
        // Two shared files may have the same name.
        while !used.insert(name.to_lowercase()) {
            name = crate::names::numbered(Path::new(&base), n)
                .to_string_lossy()
                .into_owned();
            n += 1;
        }
        add(r, name, 0, &mut out)?;
        out[from..].iter_mut().for_each(|e| e.root = i);
    }
    Ok(out)
}

fn add(p: &Path, name: String, depth: usize, out: &mut Vec<Entry>) -> io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    if m.file_type().is_symlink() || (name.len() > 60_000) {
        return Ok(());
    }
    if out.len() >= MAX_ENTRIES || depth > 200 {
        return Err(io::Error::other("too many files"));
    }
    let time = dos_time(m.modified().ok());
    if m.is_dir() {
        out.push(Entry {
            path: p.into(),
            name: format!("{name}/"),
            size: 0,
            dir: true,
            time,
            root: 0,
        });
        let mut inside: Vec<_> = std::fs::read_dir(p)?.collect::<io::Result<_>>()?;
        inside.sort_by_key(|e| e.file_name());
        for e in inside {
            add(
                &e.path(),
                format!("{name}/{}", e.file_name().to_string_lossy()),
                depth + 1,
                out,
            )?;
        }
    } else {
        out.push(Entry {
            path: p.into(),
            name,
            size: m.len(),
            dir: false,
            time,
            root: 0,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    fn read_all(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut z = zip::ZipArchive::new(io::Cursor::new(b)).unwrap();
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).unwrap();
                let mut v = Vec::new();
                f.read_to_end(&mut v).unwrap();
                (f.name().unwrap().to_string(), v)
            })
            .collect()
    }

    #[test]
    fn another_reader_gets_the_same_files() {
        let d = TempDir::new("zip");
        let t = d.0.join("گەشت");
        std::fs::create_dir_all(t.join("empty")).unwrap();
        std::fs::write(t.join("none.txt"), "").unwrap();
        let big: Vec<u8> = (0..BLOCK * 2 + 77).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(t.join("big.bin"), &big).unwrap();
        std::fs::write(t.join("exact.bin"), &big[..BLOCK]).unwrap();
        let other = d.0.join("x").join("گەشت");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "same name").unwrap();
        let e = collect(&[t, other]).unwrap();
        let mut out = Vec::new();
        write(&e, &mut out).unwrap();
        assert_eq!(out.len() as u64, length(&e));
        let r = read_all(&out);
        let names: Vec<&str> = r.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "گەشت/",
                "گەشت/big.bin",
                "گەشت/empty/",
                "گەشت/exact.bin",
                "گەشت/none.txt",
                "گەشت (2)"
            ]
        );
        assert!(r[1].1 == big && r[3].1 == big[..BLOCK] && r[4].1.is_empty() && r[5].1 == b"same name");
    }

    #[test]
    fn a_file_that_shrank_is_an_error() {
        let d = TempDir::new("zip-shrink");
        let p = d.0.join("a");
        std::fs::write(&p, "12345").unwrap();
        let e = collect(std::slice::from_ref(&p)).unwrap();
        std::fs::write(&p, "1").unwrap();
        assert!(write(&e, &mut Vec::new()).is_err());
    }

    #[test]
    fn more_files_than_the_old_format_can_count() {
        let e: Vec<Entry> = (0..70_000)
            .map(|i| Entry {
                path: PathBuf::new(),
                name: format!("{i}/"),
                size: 0,
                dir: true,
                time: (0x21, 0),
                root: 0,
            })
            .collect();
        let mut out = Vec::new();
        write(&e, &mut out).unwrap();
        assert_eq!(out.len() as u64, length(&e));
        assert_eq!(zip::ZipArchive::new(io::Cursor::new(&out)).unwrap().len(), 70_000);
    }
}
