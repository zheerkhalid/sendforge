//! Files SendForge keeps for itself: written completely or not at all,
//! with the last good copy beside them. A damaged file is put aside, never
//! thrown away silently.

use serde::{de::DeserializeOwned, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MAX: u64 = 128 * 1024 * 1024;

/// Where settings and unsaved pages live: SENDFORGE_HOME, `data` next to
/// a portable EXE, or %LOCALAPPDATA%\SendForge.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SENDFORGE_HOME").filter(|p| !p.is_empty()) {
        return p.into();
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        if dir.join("portable").is_file() {
            return dir.join("data");
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("SendForge")
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A name for a half-written file, next to its target.
pub fn temp_beside(path: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let short: String = name.chars().take(60).collect();
    path.with_file_name(format!("~{short}.{}-{n}.tmp", std::process::id()))
}

/// Writes through `f` into a temporary file and moves it into place. Nothing
/// is left behind when it fails, and the old file stays.
pub fn write_atomic(
    path: &Path,
    f: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = temp_beside(path);
    let run = || -> std::io::Result<()> {
        let mut w = std::io::BufWriter::with_capacity(256 * 1024, std::fs::File::create(&tmp)?);
        f(&mut w)?;
        w.flush()?;
        w.get_ref().sync_all()?;
        drop(w);
        std::fs::rename(&tmp, path)
    };
    let r = run();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

fn backup(path: &Path) -> PathBuf {
    let mut n = path.file_name().unwrap_or_default().to_os_string();
    n.push(".bak");
    path.with_file_name(n)
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    // Only a readable file becomes the backup.
    if std::fs::read(path).is_ok_and(|b| serde_json::from_slice::<serde_json::Value>(&b).is_ok()) {
        let _ = std::fs::copy(path, backup(path));
    }
    write_atomic(path, |w| w.write_all(&text))
}

/// Reads a file. The note says in plain words when something was damaged.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<String>) {
    let read = |p: &Path| -> Result<Option<T>, ()> {
        match std::fs::metadata(p) {
            Err(_) => return Ok(None),
            Ok(m) if m.len() > MAX => return Err(()),
            Ok(_) => {}
        }
        let b = std::fs::read(p).map_err(|_| ())?;
        serde_json::from_slice(&b).map(Some).map_err(|_| ())
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    match read(path) {
        Ok(Some(v)) => (v, None),
        Ok(None) => match read(&backup(path)) {
            Ok(Some(v)) => (
                v,
                Some(format!("Your {name} file was missing; the last copy was used.")),
            ),
            _ => (T::default(), None),
        },
        Err(()) => {
            let aside = path.with_file_name(format!("{name}.damaged-{}.json", crate::clock::now().compact()));
            let _ = std::fs::rename(path, &aside);
            match read(&backup(path)) {
                Ok(Some(v)) => (
                    v,
                    Some(format!("Your {name} file was damaged; the last good copy was used.")),
                ),
                _ => (
                    T::default(),
                    Some(format!(
                        "Your {name} file was damaged and has been put aside. SendForge started fresh."
                    )),
                ),
            }
        }
    }
}

/// A folder under the temp folder that removes itself (tests and self-test).
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("sendforge-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        TempDir(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_falls_back_to_the_last_good_copy() {
        let d = TempDir::new("store");
        let p = d.0.join("settings.json");
        save(&p, &vec![1, 2]).unwrap();
        save(&p, &vec![1, 2, 3]).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), (vec![1, 2, 3], None));
        std::fs::write(&p, "{ broken").unwrap();
        let (v, note) = load::<Vec<i32>>(&p);
        assert_eq!(v, [1, 2]);
        assert!(note.unwrap().contains("last good copy"));
        // The damaged file was kept.
        assert!(std::fs::read_dir(&d.0)
            .unwrap()
            .any(|f| f.unwrap().file_name().to_string_lossy().contains("damaged")));
        // Both gone bad: a fresh start with a note.
        std::fs::write(&p, "\0\0").unwrap();
        std::fs::write(backup(&p), "[").unwrap();
        let (v, note) = load::<Vec<i32>>(&p);
        assert!(v.is_empty() && note.is_some());
        // Nothing there at all: a first start, without a note.
        assert_eq!(load::<Vec<i32>>(&d.0.join("none.json")), (vec![], None));
    }

    #[test]
    fn a_failed_write_leaves_the_old_file() {
        let d = TempDir::new("atomic");
        let p = d.0.join("a.txt");
        std::fs::write(&p, "old").unwrap();
        let r = write_atomic(&p, |w| {
            w.write_all(b"half")?;
            Err(std::io::Error::from_raw_os_error(112))
        });
        assert!(crate::sys::io_message(&r.unwrap_err()).contains("disk is full"));
        assert_eq!(std::fs::read(&p).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1);
    }
}
