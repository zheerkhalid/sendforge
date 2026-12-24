//! Small pictures for the lists, here and on the phone.

use image::{DynamicImage, ImageDecoder, ImageReader};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const EDGE: u32 = 240;
/// Larger files take too long for a small picture.
const MAX_FILE: u64 = 60 * 1024 * 1024;
const KEEP: usize = 300;

/// Whether the name and size speak for a picture that can be read.
pub fn possible(name: &str, size: u64) -> bool {
    let n = name.to_lowercase();
    size <= MAX_FILE
        && [".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp"]
            .iter()
            .any(|e| n.ends_with(e))
}

/// The picture, small, turned the way the camera was held.
pub fn small(p: &Path) -> Option<DynamicImage> {
    if std::fs::metadata(p).ok()?.len() > MAX_FILE {
        return None;
    }
    // One after the other: decoding needs a lot of memory.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let r = std::panic::catch_unwind(|| {
        let mut r = ImageReader::open(p).ok()?.with_guessed_format().ok()?;
        let mut l = image::Limits::default();
        l.max_image_width = Some(30_000);
        l.max_image_height = Some(30_000);
        l.max_alloc = Some(700 * 1024 * 1024);
        r.limits(l);
        let mut d = r.into_decoder().ok()?;
        let turn = d.orientation().ok();
        let mut i = DynamicImage::from_decoder(d).ok()?.thumbnail(EDGE, EDGE);
        if let Some(t) = turn {
            i.apply_orientation(t);
        }
        Some(i)
    });
    r.ok().flatten()
}

/// For the phone; kept, because a page asks for it again and again.
pub fn jpeg(p: &Path) -> Option<Arc<Vec<u8>>> {
    type Kept = HashMap<(PathBuf, Option<std::time::SystemTime>), Option<Arc<Vec<u8>>>>;
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let key = (p.to_path_buf(), std::fs::metadata(p).and_then(|m| m.modified()).ok());
    if let Some(v) = kept.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return v.clone();
    }
    let v = small(p).and_then(|i| {
        // Clear parts become white instead of black.
        let mut out = image::RgbImage::new(i.width(), i.height());
        for (a, b) in i.to_rgba8().pixels().zip(out.pixels_mut()) {
            let k = a.0[3] as u32;
            for c in 0..3 {
                b.0[c] = ((a.0[c] as u32 * k + 255 * (255 - k)) / 255) as u8;
            }
        }
        let mut v = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 80)
            .encode_image(&out)
            .ok()?;
        Some(Arc::new(v.into_inner()))
    });
    let mut g = kept.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() >= KEEP {
        g.clear();
    }
    g.insert(key, v.clone());
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TempDir;

    #[test]
    fn small_pictures() {
        let d = TempDir::new("thumb");
        let p = d.0.join("a.png");
        image::RgbaImage::from_pixel(900, 300, image::Rgba([255, 0, 0, 0]))
            .save(&p)
            .unwrap();
        let j = jpeg(&p).unwrap();
        let i = image::load_from_memory(&j).unwrap().to_rgb8();
        assert_eq!(i.dimensions(), (240, 80));
        assert!(i.get_pixel(5, 5).0.iter().all(|c| *c > 250));
        std::fs::write(d.0.join("b.jpg"), "not a picture").unwrap();
        assert!(jpeg(&d.0.join("b.jpg")).is_none() && jpeg(&d.0.join("none.jpg")).is_none());
        assert!(possible("A.JPG", 5) && !possible("a.jpg", 1 << 40) && !possible("a.heic", 5));
    }
}
