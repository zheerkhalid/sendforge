//! Small things only Windows knows.

use std::path::Path;
use windows::core::PCWSTR;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A path for Windows' own functions, also when it is longer than 260 letters.
pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let v: Vec<u16> = p.as_os_str().encode_wide().collect();
    let s = p.to_string_lossy();
    let long: Vec<u16> = if v.len() < 240 || s.starts_with("\\\\?\\") {
        v
    } else {
        let tail = v.iter().map(|&c| if c == b'/' as u16 { b'\\' as u16 } else { c });
        if s.starts_with("\\\\") {
            "\\\\?\\UNC".encode_utf16().chain(tail.skip(1)).collect()
        } else {
            "\\\\?\\".encode_utf16().chain(tail).collect()
        }
    };
    long.into_iter().chain(std::iter::once(0)).collect()
}

pub fn pcw(v: &[u16]) -> PCWSTR {
    PCWSTR(v.as_ptr())
}

/// File errors in plain words.
pub fn io_message(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(112) | Some(39) => "The disk is full. Free some space or choose another folder.".into(),
        Some(32) | Some(33) => "The file is open in another program. Close it there and try again.".into(),
        Some(5) | Some(19) => "Windows does not allow writing here. Choose another folder.".into(),
        Some(2) | Some(3) => "The file or folder does not exist any more.".into(),
        Some(53) | Some(67) | Some(64) => "The network folder cannot be reached.".into(),
        _ if e.kind() == std::io::ErrorKind::StorageFull => {
            "The disk is full. Free some space or choose another folder.".into()
        }
        _ => format!("Windows reported a file problem ({}).", e.kind()),
    }
}

/// Free space for this user in the folder's drive.
pub fn free_space(dir: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = wide_path(dir);
    let mut free = 0u64;
    // SAFETY: the string and the number live for the call.
    unsafe { GetDiskFreeSpaceExW(pcw(&w), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Moves a file to a name that is still free. `Ok(false)`: the name is taken.
/// (`std::fs::rename` would silently replace what is there.)
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<bool> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, WIN32_ERROR};
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
    let (a, b) = (wide_path(from), wide_path(to));
    // SAFETY: both strings live for the call.
    match unsafe { MoveFileExW(pcw(&a), pcw(&b), MOVE_FILE_FLAGS(0)) } {
        Ok(()) => Ok(true),
        Err(e) => match WIN32_ERROR::from_error(&e) {
            Some(ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS) => Ok(false),
            // A folder with that name is reported as "access denied".
            _ if to.exists() => Ok(false),
            Some(w) => Err(std::io::Error::from_raw_os_error(w.0 as i32)),
            None => Err(std::io::Error::other("move")),
        },
    }
}

/// The name of this PC.
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "this PC".into())
}

/// Keeps the PC awake while files are on their way.
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    let f = if on {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: only a request, taken back when the program ends.
    unsafe {
        SetThreadExecutionState(f);
    }
}

fn known(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    // SAFETY: Windows gives us a string that is copied and freed here.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        (!s.is_empty()).then(|| s.into())
    }
}

pub fn downloads() -> std::path::PathBuf {
    known(&windows::Win32::UI::Shell::FOLDERID_Downloads).unwrap_or_else(std::env::temp_dir)
}

/// Sizes as people read them.
pub fn size_text(n: u64) -> String {
    const U: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if n < 1000 {
        return format!("{n} B");
    }
    let (mut v, mut i) = (n as f64 / 1024.0, 0);
    while v >= 999.5 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v < 9.95 {
        format!("{v:.1} {}", U[i])
    } else {
        format!("{v:.0} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    #[test]
    fn moving_never_replaces() {
        let d = TempDir::new("move");
        let (a, b) = (d.0.join("a"), d.0.join("b"));
        std::fs::write(&a, "new").unwrap();
        std::fs::write(&b, "old").unwrap();
        std::fs::create_dir(d.0.join("dir")).unwrap();
        assert!(!move_new(&a, &b).unwrap() && !move_new(&a, &d.0.join("dir")).unwrap());
        assert_eq!(std::fs::read(&b).unwrap(), b"old");
        assert!(move_new(&a, &d.0.join("c")).unwrap());
        assert!(!a.exists() && move_new(&a, &d.0.join("e")).is_err());
    }

    #[test]
    fn sizes() {
        let t: Vec<String> = [0, 999, 1000, 1536, 10 * 1024, 1023 * 1024, 5 << 30]
            .into_iter()
            .map(size_text)
            .collect();
        assert_eq!(t, ["0 B", "999 B", "1.0 KB", "1.5 KB", "10 KB", "1.0 MB", "5.0 GB"]);
        assert!(free_space(&std::env::temp_dir()).unwrap() > 0);
    }
}
