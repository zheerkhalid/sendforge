//! QR codes, always dark on white: many phones cannot read them the other way.

use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense, Ui};
use qrcodegen::{QrCode, QrCodeEcc};

/// The dark squares, row by row.
pub fn modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let q = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let n = q.size();
    let v = (0..n).flat_map(|y| (0..n).map(move |x| (x, y)));
    Some((n as usize, v.map(|(x, y)| q.get_module(x, y)).collect()))
}

/// Draws the code `size` points wide with the white edge it needs.
pub fn show(ui: &mut Ui, text: &str, size: f32, name: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, name));
    ui.painter().rect_filled(r, 14.0, Color32::WHITE);
    let Some((n, m)) = modules(text) else { return };
    // Whole pixels, so that no thin lines appear between the squares.
    let ppp = ui.ctx().pixels_per_point();
    let step = (size * ppp / (n as f32 + 8.0)).floor().max(1.0) / ppp;
    let snap = |v: f32| (v * ppp).round() / ppp;
    let start = pos2(
        snap(r.center().x - step * n as f32 / 2.0),
        snap(r.center().y - step * n as f32 / 2.0),
    );
    let mut mesh = egui::Mesh::default();
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let run = (x..n).take_while(|x| m[y * n + x]).count();
            if run > 0 {
                let min = start + vec2(x as f32 * step, y as f32 * step);
                mesh.add_colored_rect(
                    Rect::from_min_size(min, vec2(run as f32 * step, step)),
                    Color32::from_rgb(0x10, 0x12, 0x1a),
                );
            }
            x += run.max(1);
        }
    }
    ui.painter().add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_reader_understands_the_code() {
        for t in [
            "http://192.168.100.200:5725/#ABCDEFGHJKLMNPQRSTUVWXYZ",
            "WIFI:T:WPA;S:ماڵەوە\\; 5G;P:a\\:b\\\\c;;",
        ] {
            let (n, m) = modules(t).unwrap();
            let side = (n + 8) * 4;
            let mut img = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| {
                let (x, y) = ((x / 4).wrapping_sub(4), (y / 4).wrapping_sub(4));
                if x < n && y < n && m[y * n + x] {
                    0
                } else {
                    255
                }
            });
            let g = img.detect_grids();
            assert_eq!(g[0].decode().unwrap().1, t);
        }
    }
}
