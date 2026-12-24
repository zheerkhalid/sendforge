//! The SendForge window.

mod app;
mod bidi;
mod demo;
mod dialogs;
mod lists;
mod qr;
mod theme;
mod widgets;

pub use app::Options;
pub use demo::landscape;
use eframe::egui;
pub use qr::modules;

pub const ICON_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon-256.png"));

fn icon_image() -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(ICON_PNG)
        .map(|i| i.into_rgba8())
        .unwrap_or_default();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

fn logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("sendforge-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let (px, w, h) = icon_image();
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
    let t = ctx.load_texture("sendforge-logo", ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

pub fn run(options: Options) -> Result<(), String> {
    let title = if options.demo { "SendForge (demo)" } else { "SendForge" };
    let (rgba, width, height) = icon_image();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([1080.0, 760.0])
        .with_min_inner_size([820.0, 640.0])
        .with_icon(egui::IconData { rgba, width, height })
        .with_drag_and_drop(true);
    if options.screenshot.is_some() {
        // Pictures are taken without coming to the front.
        viewport = viewport.with_position([0.0, 0.0]).with_active(false);
    }
    let native = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        title,
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, options)))),
    )
    .map_err(|e| e.to_string())
}
