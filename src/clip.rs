//! What is on the clipboard, for "Paste": files, a picture, or text. It is
//! read only when the user pastes.

use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

pub enum Content {
    Files(Vec<PathBuf>),
    /// A picture file made from what was copied.
    Picture(Vec<u8>),
    Text(String),
}

const TEXT: u32 = 13;
const FILES: u32 = 15;
const DIB: u32 = 8;

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by us.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The bytes of one format. Call only while the clipboard is open.
fn bytes(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the memory belongs to the clipboard; it is locked, copied, unlocked.
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        let h = HGLOBAL(GetClipboardData(format).ok()?.0);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        let _ = GlobalUnlock(h);
        Some(v)
    }
}

pub fn read() -> Option<Content> {
    // Another program may hold the clipboard for a moment.
    // SAFETY: closed by `Open` when this function ends.
    let open = (0..10).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        unsafe { OpenClipboard(HWND::default()) }.is_ok()
    });
    if !open {
        return None;
    }
    let _open = Open;
    // SAFETY: the handle stays valid while the clipboard is open.
    unsafe {
        if IsClipboardFormatAvailable(FILES).is_ok() {
            if let Ok(h) = GetClipboardData(FILES) {
                let h = HDROP(h.0);
                let n = DragQueryFileW(h, u32::MAX, None);
                let mut v = Vec::new();
                for i in 0..n {
                    let len = DragQueryFileW(h, i, None) as usize;
                    let mut b = vec![0u16; len + 1];
                    DragQueryFileW(h, i, Some(&mut b));
                    b.truncate(len);
                    use std::os::windows::ffi::OsStringExt;
                    v.push(std::ffi::OsString::from_wide(&b).into());
                }
                if !v.is_empty() {
                    return Some(Content::Files(v));
                }
            }
        }
    }
    if let Some(t) = bytes(TEXT).map(|b| text(&b)).filter(|t| !t.trim().is_empty()) {
        return Some(Content::Text(t));
    }
    // SAFETY: registers or finds a name.
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if let Some(b) = bytes(png).filter(|b| b.starts_with(b"\x89PNG")) {
        return Some(Content::Picture(b));
    }
    bytes(DIB).and_then(|b| from_dib(&b)).map(Content::Picture)
}

fn text(b: &[u8]) -> String {
    let u: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|c| *c != 0)
        .collect();
    String::from_utf16_lossy(&u).replace("\r\n", "\n")
}

/// Windows' picture format is a BMP file without its first 14 bytes.
fn from_dib(b: &[u8]) -> Option<Vec<u8>> {
    let n = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let head = n(0)?;
    let bits = u16::from_le_bytes(b.get(14..16)?.try_into().ok()?);
    let (packing, used) = (n(16)?, n(32)?);
    let colors = if bits <= 8 && used == 0 {
        1 << bits
    } else {
        used.min(256)
    };
    let masks = if packing == 3 && head == 40 { 12 } else { 0 };
    let at = 14u32.checked_add(head)?.checked_add(masks + colors * 4)?;
    let mut f = b"BM".to_vec();
    f.extend_from_slice(&(b.len() as u32 + 14).to_le_bytes());
    f.extend_from_slice(&[0; 4]);
    f.extend_from_slice(&at.to_le_bytes());
    f.extend_from_slice(b);
    let i = image::load_from_memory_with_format(&f, image::ImageFormat::Bmp).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    // Transparency in this format is often left empty, which would hide all.
    i.to_rgb8().write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Puts a pasted picture into a file of its own, so that it can be sent.
pub fn keep_picture(dir: &Path, png: &[u8]) -> std::io::Result<PathBuf> {
    keep(dir, "Picture", "png", png)
}

pub fn keep(dir: &Path, what: &str, ending: &str, b: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let base = dir.join(format!("{what} {}.{ending}", crate::clock::now().compact()));
    for n in 1..1000 {
        let p = crate::names::numbered(&base, n);
        if !p.exists() {
            std::fs::write(&p, b)?;
            return Ok(p);
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_from_windows_format() {
        let mut i = image::RgbImage::new(3, 2);
        i.put_pixel(0, 0, image::Rgb([200, 10, 20]));
        let mut b = std::io::Cursor::new(Vec::new());
        i.write_to(&mut b, image::ImageFormat::Bmp).unwrap();
        let png = from_dib(&b.into_inner()[14..]).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgb8(), i);
        assert!(from_dib(&[]).is_none() && from_dib(&[0xff; 60]).is_none());
        assert_eq!(text(&[0x41, 0, 13, 0, 10, 0, 0x42, 0, 0, 0, 0x43, 0]), "A\nB");
        let d = crate::store::TempDir::new("pic");
        let (a, c) = (keep_picture(&d.0, b"1").unwrap(), keep_picture(&d.0, b"2").unwrap());
        assert!(a != c && std::fs::read(&a).unwrap() == b"1");
    }
}
