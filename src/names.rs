//! Names that come from a phone. They are never trusted: no way out of the
//! folder, no names Windows treats specially, nothing that looks like another
//! kind of file than it is.

use std::path::{Path, PathBuf};

/// Windows counts in units of UTF-16; its own limit is 255.
const MAX: usize = 150;

fn hidden(c: char) -> bool {
    // Controls, and marks that turn text around ("exe.jpg" tricks).
    c.is_control()
        || matches!(c as u32, 0x200B | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFEFF | 0xFFFE | 0xFFFF)
}

/// Text to show: one line, no tricks, not endless.
pub fn clean_text(s: &str, max: usize) -> String {
    let t: String = s.chars().filter(|c| !hidden(*c)).take(max).collect();
    t.trim().to_string()
}

fn reserved(stem: &str) -> bool {
    let s = stem.trim_end().to_ascii_uppercase();
    let numbered = |p: &str| {
        s.strip_prefix(p)
            .is_some_and(|r| r.chars().count() == 1 && r.chars().all(|c| "123456789¹²³".contains(c)))
    };
    matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT")
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The beginning of a text, not cut inside a letter.
fn shorten(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

/// One name, without folders, that Windows can store.
pub fn safe_name(s: &str) -> String {
    // Zero-width non-joiners stay: Persian and Kurdish names need them.
    let mut t: String = s
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    t = t.trim().trim_end_matches(['.', ' ']).to_string();
    if t.is_empty() || t.chars().all(|c| c == '.') {
        t = "file".into();
    }
    let (stem, ext) = split(&t);
    if units(&t) > MAX {
        let ext = shorten(ext, 20);
        let stem = shorten(stem, MAX - units(&ext));
        // Windows drops spaces and dots at the end by itself; a name that still
        // had them would be another one on the drive than here.
        t = format!("{}{ext}", stem.trim_end())
            .trim_end_matches(['.', ' '])
            .to_string();
    }
    if reserved(t.split('.').next().unwrap_or_default()) {
        t.insert(0, '_');
    }
    t
}

/// Name and ending; ".gitignore" has no ending.
fn split(n: &str) -> (&str, &str) {
    match n.rfind('.') {
        Some(i) if i > 0 => n.split_at(i),
        _ => (n, ""),
    }
}

/// A path below the folder for received files, from "Trip/day 1/a.jpg".
pub fn safe_path(s: &str) -> PathBuf {
    let parts: Vec<&str> = s
        .split(['/', '\\'])
        .filter(|p| !matches!(p.trim(), "" | "." | ".."))
        .collect();
    let n = parts.len();
    // Very deep folders are put together near the file.
    let mut out = PathBuf::new();
    for (i, p) in parts.iter().enumerate() {
        if i < 8 || i + 1 == n {
            out.push(safe_name(p));
        }
    }
    if n == 0 {
        out.push("file");
    }
    out
}

/// "a.jpg", then "a (2).jpg" and so on.
pub fn numbered(p: &Path, n: u32) -> PathBuf {
    if n < 2 {
        return p.to_path_buf();
    }
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ext) = split(&name);
    p.with_file_name(format!("{stem} ({n}){ext}"))
}

fn ext(p: &str) -> String {
    split(p.trim_end_matches(['.', ' ']))
        .1
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

/// Files Windows should treat as downloaded: all but plain pictures, films and
/// music, whose previews would only suffer.
pub fn marked(name: &str) -> bool {
    !matches!(kind(name), Kind::Picture | Kind::Video | Kind::Sound)
}

/// Files that can run something when they are opened.
pub fn risky(name: &str) -> bool {
    const LIST: &str = " exe com scr pif msi msp msix msixbundle appx appxbundle appinstaller bat cmd ps1 psm1 psd1 ps1xml \
        vbs vbe js jse wsf wsh wsc hta cpl msc jar lnk url reg inf scf sct dll sys ocx gadget application xll xlam \
        docm dotm xlsm xltm xlsb pptm potm ppam ppsm sldm iso img vhd vhdx chm hlp one onepkg rdp settingcontent-ms \
        library-ms search-ms diagcab theme themepack website mht mhtml html htm xhtml svg py pyw rb pl sh jnlp cab zip 7z rar ";
    let e = ext(name);
    !e.is_empty() && LIST.split_whitespace().any(|x| x == e)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Picture,
    Video,
    Sound,
    Document,
    Archive,
    Program,
    Other,
}

pub fn kind(name: &str) -> Kind {
    match ext(name).as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "dng" => {
            Kind::Picture
        }
        "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" | "3gp" => Kind::Video,
        "mp3" | "m4a" | "aac" | "wav" | "ogg" | "opus" | "flac" => Kind::Sound,
        "pdf" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "csv" | "md" | "rtf"
        | "epub" => Kind::Document,
        "zip" | "7z" | "rar" | "tar" | "gz" => Kind::Archive,
        "exe" | "msi" | "apk" => Kind::Program,
        _ => Kind::Other,
    }
}

/// The type for the browser. Only what cannot run a script may be shown in
/// the page; everything else is `None` and is only ever saved.
pub fn viewable(name: &str) -> Option<&'static str> {
    Some(match ext(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "pdf" => "application/pdf",
        _ => return None,
    })
}

/// "%D8%A7..." for a header line.
pub fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_or_trick() {
        for (a, b) in [
            ("photo.jpg", "photo.jpg"),
            ("a/b\\c:d?.txt", "a_b_c_d_.txt"),
            ("report.pdf:evil.exe", "report.pdf_evil.exe"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.tar.gz", "_com1.tar.gz"),
            ("COM²", "_COM²"),
            ("command.txt", "command.txt"),
            ("name.exe. . .", "name.exe"),
            ("   ", "file"),
            ("...", "file"),
            ("gpj\u{202E}.exe", "gpj.exe"),
            ("line\r\nbreak\0.txt", "linebreak.txt"),
            ("وێنەی گەشت.jpg", "وێنەی گەشت.jpg"),
            (".gitignore", ".gitignore"),
        ] {
            assert_eq!(safe_name(a), b, "{a:?}");
        }
        let long = safe_name(&format!("{}.jpeg", "ش".repeat(400)));
        assert!(long.ends_with(".jpeg") && long.chars().count() == MAX);
        assert!(safe_name(&"x.".repeat(400)).chars().count() <= MAX);
        // Spaces that hide the ending until Windows drops them.
        let n = safe_name(&format!("{}.cmd{}z", "a".repeat(150), " ".repeat(30)));
        assert!(n.ends_with(".cmd") && risky(&n) && risky("a.cmd . "));
        let n = safe_name(&format!("{}.jpg", "😀".repeat(140)));
        assert!(n.ends_with(".jpg") && units(&n) <= MAX);
    }

    #[test]
    fn paths_stay_below() {
        let p = |s: &str| safe_path(s).to_string_lossy().replace('\\', "/");
        assert_eq!(p("Trip/day 1/a.jpg"), "Trip/day 1/a.jpg");
        assert_eq!(p("../../Windows/../x"), "Windows/x");
        assert_eq!(p("C:\\Windows\\a.dll"), "C_/Windows/a.dll");
        assert_eq!(p("//server/share/f"), "server/share/f");
        assert_eq!(p(""), "file");
        assert_eq!(p(" .. / . /x"), "x");
        assert!(!safe_path("/etc/passwd").is_absolute());
        assert_eq!(safe_path(&"d/".repeat(100)).components().count(), 9);
    }

    #[test]
    fn numbers_kinds_and_types() {
        let n = |s: &str, i| numbered(Path::new(s), i).to_string_lossy().into_owned();
        assert_eq!((n("a.jpg", 1), n("a.jpg", 2)), ("a.jpg".into(), "a (2).jpg".into()));
        assert_eq!(n(".env", 3), ".env (3)");
        assert!(risky("A.EXE") && risky("x.docm") && risky("p.svg") && !risky("x.jpg") && !risky("exe"));
        assert_eq!((kind("a.HEIC"), kind("b")), (Kind::Picture, Kind::Other));
        for n in ["a.svg", "a.html", "a.xml", "a.js", "a"] {
            assert_eq!(viewable(n), None, "{n}");
        }
        assert_eq!(percent("a b\"ش.jpg"), "a%20b%22%D8%B4.jpg");
    }
}
