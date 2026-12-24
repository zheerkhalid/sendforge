//! The two lists: to the phone, and from the phone.

use super::app::{App, Dialog, Msg};
use super::bidi;
use super::theme::{pal, regular, semibold, Icon, Palette};
use super::widgets::*;
use crate::hub::{Item, Share, State, What};
use crate::names::{self, Kind};
use crate::sys::size_text;
use eframe::egui::{self, vec2, Align, Color32, Layout, Margin, Rect, RichText, Sense, Stroke, Ui};
use std::path::Path;

const ROW: f32 = 58.0;

pub fn pick_files(app: &App) {
    app.background(|| rfd::FileDialog::new().pick_files().map(Msg::Files));
}

pub fn ui(app: &mut App, ui: &mut Ui) {
    let h = ui.available_height();
    let half = ((h - 12.0) / 2.0).floor();
    panel(ui, half, |ui| to_phone(app, ui));
    ui.add_space(12.0 - ui.spacing().item_spacing.y);
    panel(ui, half, |ui| from_phone(app, ui));
}

fn panel(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(14)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height - 34.0);
            add(ui)
        });
}

fn heading(ui: &mut Ui, icon: Icon, title: &str, actions: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon.glyph()).size(17.0).color(p.accent));
        ui.label(RichText::new(title).font(semibold(18.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), actions);
    });
    ui.add_space(2.0);
}

fn to_phone(app: &mut App, ui: &mut Ui) {
    let any = !app.look.shares.is_empty();
    heading(ui, Icon::UPLOAD, "Send to your phone", |ui| {
        if any {
            if button(ui, "Clear")
                .on_hover_text("Stops offering these. Your files stay where they are.")
                .clicked()
            {
                app.hub.unshare(None);
            }
            if primary_button(ui, &Icon::ADD.with("Add files"), true).clicked() {
                pick_files(app);
            }
            more(app, ui);
        }
    });
    if !any {
        drop_zone(app, ui);
        return;
    }
    let shares = app.look.shares.clone();
    egui::ScrollArea::vertical()
        .id_salt("to")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, shares.len(), |ui, range| {
            for i in range {
                share_row(app, ui, &shares[shares.len() - 1 - i]);
            }
        });
}

/// The other things that can be sent.
fn more(app: &mut App, ui: &mut Ui) {
    if button(ui, "Text")
        .on_hover_text("Write or paste text or a link")
        .clicked()
    {
        app.dialog = Dialog::Text(std::mem::take(&mut app.draft));
    }
    if button(ui, "Folder").clicked() {
        app.background(|| rfd::FileDialog::new().pick_folder().map(|f| Msg::Files(vec![f])));
    }
    if button(ui, "Paste")
        .on_hover_text("Files, a picture or text from the clipboard (Ctrl+V)")
        .clicked()
    {
        app.paste();
    }
}

fn drop_zone(app: &mut App, ui: &mut Ui) {
    let p = pal(ui);
    let r = ui.available_rect_before_wrap();
    let hit = ui.interact(r, ui.id().with("zone"), Sense::click());
    let edge = if hit.hovered() || hit.has_focus() {
        p.accent
    } else {
        p.faint
    };
    if hit.hovered() {
        ui.painter().rect_filled(r, 12.0, p.hover);
    }
    dashed(ui, r.shrink(1.0), edge);
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r));
    u.vertical_centered(|ui| {
        ui.add_space(((r.height() - 150.0) / 2.0).max(6.0));
        ui.label(RichText::new(Icon::UPLOAD.glyph()).size(34.0).color(p.accent));
        ui.label(RichText::new("Drop files or folders here").font(semibold(18.0)));
        ui.label(RichText::new("They appear on your phone at once. Click to choose files.").color(p.muted));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - 176.0) / 2.0).max(0.0));
            more(app, ui);
        });
    });
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Choose files for your phone"));
    if hit.clicked() {
        pick_files(app);
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand);
}

fn dashed(ui: &Ui, r: Rect, color: Color32) {
    let c = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    ui.painter()
        .extend(egui::Shape::dashed_line(&c, Stroke::new(1.5_f32, color), 7.0, 6.0));
}

fn kind_look(p: &Palette, name: &str) -> (Icon, Color32) {
    match names::kind(name) {
        Kind::Picture => (Icon::PICTURE, p.info),
        Kind::Video => (Icon::PLAY, p.accent),
        Kind::Sound => (Icon("\u{E8D6}"), p.ok),
        Kind::Archive => (Icon("\u{F012}"), p.warn),
        Kind::Program => (Icon::CODE, p.danger),
        _ => (Icon::DOCUMENT, p.muted),
    }
}

/// A row's frame. Returns the place for its text and the place for its buttons.
fn row(ui: &mut Ui, buttons: f32) -> (Rect, Rect, Rect) {
    let p = pal(ui);
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let r = full.shrink2(vec2(0.0, 1.0));
    ui.painter().line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0_f32, p.border.gamma_multiply(0.7)),
    );
    let pic = Rect::from_min_size(r.min + vec2(2.0, 7.0), vec2(42.0, 42.0));
    let mut text = r;
    text.min.x += 56.0;
    text.max.x -= buttons + 8.0;
    let mut b = r;
    b.min.x = b.max.x - buttons;
    (pic, text, b)
}

fn picture(app: &mut App, ui: &Ui, r: Rect, path: Option<&Path>, name: &str, size: u64, icon: Option<(Icon, Color32)>) {
    let p = pal(ui);
    if let Some(path) = path.filter(|_| crate::thumbs::possible(name, size)) {
        if let Some(t) = app.thumb(path) {
            let s = t.size_vec2();
            // The middle of the picture fills the square.
            let k = (s.x / s.y).max(0.01);
            let uv = if k > 1.0 {
                Rect::from_center_size(egui::pos2(0.5, 0.5), vec2(1.0 / k, 1.0))
            } else {
                Rect::from_center_size(egui::pos2(0.5, 0.5), vec2(1.0, k))
            };
            ui.painter()
                .add(egui::epaint::RectShape::filled(r, 8.0, Color32::WHITE).with_texture(t.id(), uv));
            return;
        }
    }
    let (i, c) = icon.unwrap_or_else(|| kind_look(&p, name));
    ui.painter()
        .rect_filled(r, 8.0, c.gamma_multiply(if p.dark { 0.18 } else { 0.12 }));
    ui.painter()
        .text(r.center(), egui::Align2::CENTER_CENTER, i.glyph(), regular(18.0), c);
}

fn two_lines(ui: &mut Ui, r: Rect, name: &str, sub: &str, color: Color32, progress: Option<f32>) {
    let p = pal(ui);
    let top = if progress.is_some() { 4.0 } else { 9.0 };
    let line = |y: f32, h: f32| Rect::from_min_size(r.min + vec2(0.0, y), vec2(r.width(), h));
    bidi::text(ui, line(top, 20.0), name, 14.0, true, p.text);
    bidi::text(ui, line(top + 20.0, 17.0), sub, 12.5, false, color);
    if let Some(v) = progress {
        let b = line(46.0, 5.0);
        ui.painter().rect_filled(b, 2.5, p.track());
        let mut f = b;
        f.set_width(b.width() * v.clamp(0.0, 1.0));
        ui.painter().rect_filled(f, 2.5, p.accent);
    }
    // The painted text, for screen readers.
    ui.interact(r, ui.id().with((r.min.y as i32, "text")), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{name}. {sub}")));
}

fn buttons(ui: &mut Ui, r: Rect, add: impl FnOnce(&mut Ui)) {
    let mut u = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(Layout::right_to_left(Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 4.0;
    add(&mut u);
}

fn share_row(app: &mut App, ui: &mut Ui, s: &Share) {
    let p = pal(ui);
    let (pic, text, b) = row(ui, 34.0);
    let (path, icon) = match &s.what {
        What::File(f) => (Some(f.as_path()), None),
        What::Folder(..) => (None, Some((Icon("\u{F12B}"), p.warn))),
        What::Text(_) => (None, Some((Icon::FONT, p.accent))),
    };
    picture(app, ui, pic, path, &s.name, s.size, icon);
    let about = match &s.what {
        What::File(_) => size_text(s.size),
        What::Folder(_, None) => "Counting…".into(),
        What::Folder(_, Some((n, size))) => {
            format!(
                "Folder, {n} {}, {}",
                if *n == 1 { "file" } else { "files" },
                size_text(*size)
            )
        }
        What::Text(_) => "Text".into(),
    };
    let (sub, color, bar) = match (s.going, s.taken.as_slice()) {
        (Some((a, b)), _) => (
            format!("Sending: {} of {}", size_text(a.min(b)), size_text(b)),
            p.accent,
            Some(if b == 0 { 0.0 } else { a as f32 / b as f32 }),
        ),
        (None, []) => (about, p.muted, None),
        (None, who) => (format!("{about}. Saved on {}", who.join(", ")), p.ok, None),
    };
    two_lines(ui, text, &s.name, &sub, color, bar);
    buttons(ui, b, |ui| {
        if icon_button(ui, Icon::CLOSE, &format!("Stop offering {}", s.name)).clicked() {
            app.hub.unshare(Some(&s.id));
        }
    });
}

fn from_phone(app: &mut App, ui: &mut Ui) {
    let folder = app.settings.save_folder();
    let done = app
        .look
        .items
        .iter()
        .any(|i| !matches!(i.state, State::Coming | State::Waiting));
    heading(ui, Icon::DOWNLOAD, "From your phone", |ui| {
        if done
            && button(ui, "Clear list")
                .on_hover_text("Empties this list. The files stay in the folder.")
                .clicked()
        {
            app.clear_received();
        }
        if button(ui, &Icon("\u{ED25}").with("Open folder")).clicked() {
            let _ = std::fs::create_dir_all(&folder);
            if !crate::shell::open_path(&folder) {
                app.error("The folder for received files cannot be opened. Choose another one in Settings.");
            }
        }
    });
    let items = app.look.items.clone();
    if items.is_empty() {
        let p = pal(ui);
        ui.vertical_centered(|ui| {
            ui.add_space(((ui.available_height() - 96.0) / 2.0).max(4.0));
            ui.label(RichText::new(Icon("\u{E8EA}").glyph()).size(34.0).color(p.faint));
            ui.label(RichText::new("Nothing has arrived yet").font(semibold(16.0)));
            ui.label(RichText::new("Scan the code, then tap \"Send photos & files\" on your phone.").color(p.muted));
        });
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("from")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, items.len(), |ui, range| {
            for i in range {
                item_row(app, ui, &items[items.len() - 1 - i]);
            }
        });
}

fn left(i: &Item) -> String {
    if i.speed < 1.0 {
        return String::new();
    }
    let s = (i.got.size.saturating_sub(i.done)) as f64 / i.speed;
    let t = match s as u64 {
        0..=59 => format!("{} s", s.ceil()),
        60..=3599 => format!("{} min", (s / 60.0).ceil()),
        _ => format!("{:.1} h", s / 3600.0),
    };
    format!(", {}/s, {t} left", size_text(i.speed as u64))
}

fn item_row(app: &mut App, ui: &mut Ui, i: &Item) {
    let p = pal(ui);
    let g = &i.got;
    let going = matches!(i.state, State::Coming | State::Waiting);
    let url = g.text.as_deref().map(str::trim).filter(|t| is_link(t));
    let (pic, text, b) = row(ui, if i.state == State::Done { 176.0 } else { 40.0 });
    let icon = g.text.is_some().then_some((Icon::FONT, p.accent));
    picture(app, ui, pic, g.path.as_deref(), &g.name, g.size, icon);
    let when = if g.when.date() == crate::clock::now().date() {
        g.when.time()
    } else {
        g.when.date()
    };
    let (sub, color) = match &i.state {
        State::Coming => (
            format!("{} of {}{}", size_text(i.done), size_text(g.size), left(i)),
            p.muted,
        ),
        State::Waiting => ("Waiting for the phone to go on…".into(), p.warn),
        State::Failed(e) => (e.clone(), p.danger),
        State::Done if g.text.is_some() => (format!("Text from {}, {when}", g.from), p.muted),
        State::Done => (format!("{}, from {}, {when}", size_text(g.size), g.from), p.muted),
    };
    let bar = going.then(|| {
        if g.size == 0 {
            0.0
        } else {
            i.done as f32 / g.size as f32
        }
    });
    two_lines(ui, text, &g.name, &sub, color, bar);
    buttons(ui, b, |ui| {
        if going {
            if icon_button(ui, Icon::CLOSE, &format!("Stop {}", g.name)).clicked() {
                app.hub.stop_item(&i.id);
            }
            return;
        }
        if icon_button(ui, Icon::CLOSE, "Take off this list (the file stays)").clicked() {
            app.hub.forget(Some(&i.id));
        }
        if let Some(f) = &g.path {
            if icon_button(ui, Icon("\u{ED25}"), "Show in folder").clicked() {
                app.reveal(f);
            }
            if button(ui, "Open").clicked() {
                app.open(f);
            }
        }
        if let Some(t) = &g.text {
            if button(ui, "Copy").clicked() {
                app.ctx.copy_text(t.to_string());
                app.toast("Copied.");
            }
            match url {
                Some(u) => {
                    if button(ui, "Open").on_hover_text(u).clicked() {
                        crate::shell::open(u);
                    }
                }
                None => {
                    if button(ui, "Read").clicked() {
                        app.dialog = Dialog::Read(t.to_string());
                    }
                }
            }
        }
    });
}

/// Only plain web addresses are opened with one click.
pub fn is_link(t: &str) -> bool {
    // First its length: this runs for every row of the list.
    if t.len() >= 2000 {
        return false;
    }
    let l = t.to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://"))
        && t.is_ascii()
        && !t.contains(|c: char| c.is_whitespace() || c.is_control() || "\"<>^`{|}\\".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert!(is_link("https://zheer.dev/a?b=1") && is_link("HTTP://x"));
        for t in [
            "file:///C:/x",
            "https://a b",
            "ms-settings:x",
            "see https://x",
            "https://x\" -a",
            "javascript:x",
        ] {
            assert!(!is_link(t), "{t}");
        }
    }
}
