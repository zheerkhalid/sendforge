//! One window at a time. Started again ("Send to", files dropped on the
//! icon), the program hands the files to the window that is open already.

use crate::sys::{pcw, wide};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};

/// The first window; the names last as long as the program runs.
pub struct First {
    event: isize,
    dir: PathBuf,
}

fn name(dir: &Path, what: &str) -> Vec<u16> {
    let d = crate::secret::hash(&dir.to_string_lossy().to_lowercase());
    wide(&format!("Local\\SendForge-{what}-{}", &d[..24]))
}

/// `None`: another window is open; it got the files and comes to the front.
pub fn first(dir: &Path, files: &[PathBuf]) -> Option<First> {
    let (m, e) = (name(dir, "one"), name(dir, "wake"));
    // SAFETY: the handles are kept until the program ends on purpose.
    unsafe {
        let event = CreateEventW(None, false, false, pcw(&e)).unwrap_or_default();
        let mutex = CreateMutexW(None, false, pcw(&m));
        let taken = mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS;
        if taken {
            let full: Vec<PathBuf> = files
                .iter()
                .map(|f| std::path::absolute(f).unwrap_or_else(|_| f.clone()))
                .collect();
            let p = dir.join(format!("open-{}.json", crate::secret::id()));
            let _ = crate::store::write_atomic(&p, |w| serde_json::to_writer(w, &full).map_err(Into::into));
            use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
            return None;
        }
        Some(First {
            event: event.0 as isize,
            dir: dir.into(),
        })
    }
}

/// Files another start left for this window.
pub fn collect(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("open-") && n.ends_with(".json") {
            let v = std::fs::read(e.path()).ok();
            out.extend(
                v.and_then(|b| serde_json::from_slice::<Vec<PathBuf>>(&b).ok())
                    .unwrap_or_default(),
            );
            let _ = std::fs::remove_file(e.path());
        }
    }
    out
}

impl First {
    /// Calls `f` each time the program is started again.
    pub fn listen(self, f: impl Fn(Vec<PathBuf>) + Send + 'static) {
        if self.event == 0 {
            return;
        }
        let _ = std::thread::Builder::new().name("again".into()).spawn(move || loop {
            // SAFETY: the event is never closed.
            unsafe {
                WaitForSingleObject(HANDLE(self.event as *mut _), INFINITE);
            }
            f(collect(&self.dir));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    #[test]
    fn the_second_start_hands_over() {
        let d = TempDir::new("single");
        let one = first(&d.0, &[]).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        one.listen(move |f| tx.send(f).unwrap());
        assert!(first(&d.0, &["C:\\a b.txt".into()]).is_none());
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got, [PathBuf::from("C:\\a b.txt")]);
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 0);
        // Another data folder (a portable copy) is a program of its own.
        assert!(first(&d.0.join("other"), &[]).is_some());
    }
}
