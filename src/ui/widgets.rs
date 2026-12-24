//! Small shared widgets in the Forge family style.

#![allow(dead_code)]

use super::theme::{pal, regular, semibold, Icon};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Sense, Stroke, Ui,
};

pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let p = pal(ui);
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(p.on_accent).font(semibold(14.0)))
            .fill(p.accent)
            .corner_radius(8),
    )
}

pub fn danger_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let p = pal(ui);
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(Color32::WHITE).font(semibold(14.0)))
            .fill(p.danger)
            .corner_radius(8),
    )
}

pub fn button(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(text).corner_radius(8))
}

pub fn button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.add_enabled(enabled, egui::Button::new(text).corner_radius(8))
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> Response {
    let p = pal(ui);
    let text = if icon.glyph().is_empty() {
        tooltip.chars().next().map(String::from).unwrap_or_default()
    } else {
        icon.glyph().to_string()
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0).color(p.muted))
            .frame(false)
            .min_size(vec2(28.0, 28.0)),
    )
    .named(tooltip)
    .on_hover_text(tooltip)
}

pub fn icon_button_enabled(ui: &mut Ui, icon: Icon, tooltip: &str, enabled: bool) -> Response {
    ui.add_enabled_ui(enabled, |ui| icon_button(ui, icon, tooltip)).inner
}

/// Tells screen readers what a picture-only button does.
pub trait Named {
    fn named(self, name: &str) -> Self;
}
impl Named for Response {
    fn named(self, name: &str) -> Response {
        let on = self.enabled();
        self.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, name));
        self
    }
}

pub fn chip(ui: &mut Ui, label: &str, active: bool, color: Option<Color32>) -> Response {
    let p = pal(ui);
    let fill = if active { p.selected } else { p.hover };
    let stroke = if active {
        Stroke::new(1.0_f32, p.accent)
    } else {
        Stroke::NONE
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(12.5).color(color.unwrap_or(p.text)))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(20)
            .min_size(vec2(0.0, 26.0)),
    )
}

pub fn tag(ui: &mut Ui, label: &str) {
    let p = pal(ui);
    Frame::new()
        .fill(p.hover)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).color(p.muted));
        });
}

pub fn section(ui: &mut Ui, title: &str) {
    let p = pal(ui);
    ui.add_space(4.0);
    ui.label(RichText::new(title.to_uppercase()).font(semibold(11.5)).color(p.faint));
}

pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, actions: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).font(semibold(24.0)));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).color(p.muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), actions);
    });
    ui.add_space(8.0);
}

pub fn setting_row(ui: &mut Ui, title: &str, text: &str, control: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 280.0).max(200.0));
            ui.label(RichText::new(title).font(semibold(14.0)));
            if !text.is_empty() {
                super::bidi::wrapped(ui, text, 12.5, p.muted);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(6.0);
}

pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    let p = pal(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        if !icon.glyph().is_empty() {
            ui.label(RichText::new(icon.glyph()).size(40.0).color(p.accent));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(title).font(semibold(18.0)));
        ui.label(RichText::new(text).color(p.muted));
        ui.add_space(12.0);
    });
}

pub fn note(ui: &mut Ui, icon: Icon, color: Color32, text: &str) {
    let p = pal(ui);
    Frame::new()
        .fill(color.gamma_multiply(if p.dark { 0.14 } else { 0.10 }))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
        .corner_radius(10)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if !icon.glyph().is_empty() {
                    ui.label(RichText::new(icon.glyph()).color(color));
                }
                super::bidi::wrapped(ui, text, 14.0, p.text);
            });
        });
}

/// What a modal's contents may return: `true` closes it.
pub trait CloseFlag {
    fn flag(self) -> bool;
}
impl CloseFlag for () {
    fn flag(self) -> bool {
        false
    }
}
impl CloseFlag for bool {
    fn flag(self) -> bool {
        self
    }
}

/// A modal dialog. Returns true when it should close (Esc, click outside, or the contents say so).
pub fn modal<R: CloseFlag>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> bool {
    let p = super::theme::pal_ctx(ctx);
    let r = egui::Modal::new(egui::Id::new(id))
        .frame(
            Frame::new()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(14)
                .inner_margin(Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui).flag()
        });
    r.should_close() || r.inner
}

pub fn modal_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(19.0)));
    ui.add_space(6.0);
}

pub fn para(ui: &mut Ui, text: &str) {
    let p = pal(ui);
    ui.label(RichText::new(text).color(p.muted));
}

/// Placeholder text in the faint colour (the theme's text colour override would
/// otherwise make it look like a real value).
pub fn hint_text(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(pal(ui).faint)
}

pub fn text_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let color = pal(ui).text;
    let h = hint_text(ui, hint);
    let r = super::bidi::show_edit(ui, value, 14.0, color, |e| {
        e.hint_text(h).desired_width(width).margin(vec2(8.0, 5.0))
    })
    .response;
    r.widget_info(|| {
        let mut i = egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, hint);
        i.current_text_value = Some(value.clone());
        i
    });
    r
}

pub fn password_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint_text(ui, hint))
            .password(true)
            .desired_width(width)
            .margin(vec2(8.0, 5.0)),
    )
}

pub fn label_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(92.0, 28.0), Sense::hover());
        ui.painter().text(
            r.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            regular(13.0),
            p.muted,
        );
        add(ui);
    });
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(r.center(), size / 2.0, color);
}

pub fn small(ui: &mut Ui, text: &str) {
    let p = pal(ui);
    ui.label(RichText::new(text).font(regular(12.0)).color(p.muted));
}

/// `text` shortened with an ellipsis to fit `max` points.
pub fn elide(ui: &Ui, text: &str, font: egui::FontId, max: f32) -> String {
    let width = |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    if width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&s) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// A small coloured label.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = egui::FontId::proportional(11.5);
    let g = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 21.0), Sense::hover());
    draw_pill(ui, r, g, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    resp
}

fn draw_pill(ui: &Ui, r: egui::Rect, g: std::sync::Arc<egui::Galley>, color: Color32) {
    let p = pal(ui);
    ui.painter().rect(
        r,
        r.height() / 2.0,
        color.gamma_multiply(if p.dark { 0.18 } else { 0.12 }),
        Stroke::new(1.0_f32, color.gamma_multiply(0.55)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
}

/// On or off, with its text.
pub fn check(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let p = pal(ui);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), egui::FontId::proportional(13.5), p.text);
    let size = vec2(26.0 + g.size().x, g.size().y.max(24.0));
    let (r, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let b = egui::Rect::from_center_size(egui::pos2(r.left() + 9.0, r.center().y), vec2(17.0, 17.0));
    let edge = if resp.hovered() || resp.has_focus() || *on {
        p.accent
    } else {
        p.faint
    };
    let fill = if *on { p.accent } else { p.hover };
    ui.painter()
        .rect(b, 5.0, fill, Stroke::new(1.3_f32, edge), egui::StrokeKind::Inside);
    if *on {
        let at = |x: f32, y: f32| b.min + vec2(x, y) * b.width();
        ui.painter().add(egui::Shape::line(
            vec![at(0.24, 0.52), at(0.43, 0.70), at(0.76, 0.32)],
            Stroke::new(2.0_f32, p.on_accent),
        ));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            b.expand(3.0),
            7.0,
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    let y = r.center().y - g.size().y / 2.0;
    ui.painter().galley(egui::pos2(r.left() + 26.0, y), g, p.text);
    let state = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, state, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A slider with a knob that fits the rows around it.
pub fn slide(ui: &mut Ui, s: egui::Slider) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 22.0;
        ui.spacing_mut().button_padding.y = 1.0;
        ui.spacing_mut().slider_rail_height = 5.0;
        let track = pal(ui).track();
        ui.visuals_mut().widgets.inactive.bg_fill = track;
        ui.add(s)
    })
    .inner
}

pub fn link(ui: &mut Ui, text: &str) -> Response {
    let c = pal(ui).accent;
    ui.link(RichText::new(text).size(12.5).color(c))
}

/// Paints a pill at a position (for cards drawn with the painter); returns its rect.
pub fn paint_pill(ui: &Ui, right_top: egui::Pos2, text: &str, color: Color32) -> egui::Rect {
    let font = egui::FontId::proportional(11.0);
    let g = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = g.size() + vec2(14.0, 4.0);
    let rect = egui::Rect::from_min_size(egui::pos2(right_top.x - size.x, right_top.y), size);
    draw_pill(ui, rect, g, color);
    rect
}

/// A list to choose from; shows right-to-left names properly.
pub fn choose(ui: &mut Ui, id: &str, label: &str, now: &str, width: f32, items: &[String]) -> Option<usize> {
    let mut picked = None;
    let p = pal(ui);
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text("")
        .width(width)
        .height(360.0)
        .show_ui(ui, |ui| {
            ui.set_min_width(width.max(160.0));
            for (i, t) in items.iter().enumerate() {
                if name_item(ui, t, t == now).clicked() {
                    picked = Some(i);
                    ui.close();
                }
            }
        })
        .response;
    let mut inside = r.rect.shrink2(vec2(10.0, 0.0));
    inside.max.x -= 18.0;
    super::bidi::text(ui, inside, now, 14.0, false, p.text);
    r.widget_info(|| {
        let mut i = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label);
        i.current_text_value = Some(now.to_string());
        i
    });
    picked
}

/// One line of a list.
pub fn name_item(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let p = pal(ui);
    let w = ui.available_width();
    let r = ui.add(
        egui::Button::new("")
            .fill(if selected { p.selected } else { Color32::TRANSPARENT })
            .stroke(Stroke::NONE)
            .corner_radius(6)
            .min_size(vec2(w, 30.0)),
    );
    super::bidi::text(ui, r.rect.shrink2(vec2(10.0, 0.0)), text, 14.0, false, p.text);
    r.named(text)
}

/// Buttons side by side of which one is chosen.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let before = *value;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, name) in items {
            if chip(ui, name, *value == *v, None).clicked() {
                *value = *v;
            }
        }
    });
    *value != before
}
