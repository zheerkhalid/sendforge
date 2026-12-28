//! Settings, help, and the questions SendForge asks.

use super::app::{App, Dialog, Msg};
use super::theme::{self, pal, semibold, Icon};
use super::widgets::*;
use super::{bidi, qr};
use crate::config::ThemeChoice;
use crate::firewall::{self, Verdict};
use crate::hotspot::Hotspot;
use crate::nets::Kind;
use eframe::egui::{self, vec2, Align, Layout, RichText, Ui};

pub fn show(app: &mut App, ctx: &egui::Context) {
    // A phone that waits at the door comes first.
    if app.dialog == Dialog::None {
        if let Some(d) = app.look.devices.iter().find(|d| !d.allowed && d.here()).cloned() {
            let close = modal(ctx, "ask", 420.0, |ui| {
                bidi::wrapped_title(ui, &format!("Let \"{}\" in?", d.name));
                para(
                    ui,
                    "It scanned the code or typed the digits. It will be able to send files here and to get the files you offer.",
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "Allow", true).clicked() {
                        app.hub.allow(&d.id);
                        app.changed();
                    }
                    button(ui, "Refuse").clicked()
                })
                .inner
            });
            if close {
                app.hub.remove_device(&d.id);
            }
        }
        return;
    }
    let mut dialog = std::mem::replace(&mut app.dialog, Dialog::None);
    let close = match &mut dialog {
        Dialog::None => true,
        Dialog::Settings => modal(ctx, "settings", 620.0, |ui| settings(app, ui)),
        Dialog::Help => modal(ctx, "help", 620.0, |ui| help(app, ui)),
        Dialog::Firewall => modal(ctx, "firewall", 480.0, |ui| fire(app, ui)) && !app.asking,
        Dialog::Wifi(w) => modal(ctx, "wifi", 380.0, |ui| wifi(ui, w)),
        Dialog::Faster(h) => modal(ctx, "faster", 460.0, |ui| faster(app, ui, h)),
        Dialog::Text(t) => modal(ctx, "text", 480.0, |ui| text(app, ui, t)),
        Dialog::Read(t) => modal(ctx, "read", 560.0, |ui| read(app, ui, t)),
        Dialog::OpenRisky(p) => {
            let p = p.clone();
            modal(ctx, "risky", 460.0, |ui| {
                modal_title(ui, "Open this file?");
                let n = p.file_name().unwrap_or_default().to_string_lossy();
                bidi::wrapped(
                    ui,
                    &format!(
                        "\"{n}\" came from a phone and can start a program or change this PC. Open it only when you know what it is."
                    ),
                    14.0,
                    pal(ui).muted,
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cancel = primary_button(ui, "Cancel", true).clicked();
                    let show = button(ui, "Show in folder").clicked();
                    let open = button(ui, "Open anyway").clicked();
                    if show {
                        app.reveal(&p);
                    }
                    if open && !crate::shell::open_path(&p) {
                        app.error("Windows could not open this file.");
                    }
                    cancel || show || open
                })
                .inner
            })
        }
        Dialog::Close => modal(ctx, "close", 440.0, |ui| {
            modal_title(ui, "Files are still on the way");
            para(
                ui,
                "When SendForge closes now, they are not finished and have to be sent again.",
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let stay = primary_button(ui, "Keep sending", true).clicked();
                if button(ui, "Close anyway").clicked() {
                    app.leave();
                }
                stay
            })
            .inner
        }),
    };
    if close {
        if dialog == Dialog::Firewall && !app.demo {
            // Asked once; from now on only a note beside the code.
            app.settings.firewall_later = true;
            app.changed();
            app.listen_if_needed();
        }
        if let Dialog::Text(t) = dialog {
            // Esc or a click beside it: what was typed comes back next time.
            app.draft = t;
        }
    } else if app.dialog == Dialog::None {
        app.dialog = dialog;
    }
}

fn allow_button(app: &mut App, ui: &mut Ui) {
    let t = if app.asking {
        "Waiting for Windows…"
    } else {
        "Let phones in"
    };
    if primary_button(ui, &Icon::SHIELD.with(t), !app.asking).clicked() && !app.demo {
        app.asking = true;
        app.background(|| Some(Msg::Allowed(firewall::ask(true))));
    }
}

fn fire(app: &mut App, ui: &mut Ui) -> bool {
    modal_title(ui, "Let your phone reach this PC");
    para(
        ui,
        "Windows' firewall keeps other devices out until you say yes. SendForge needs one rule there: only for SendForge, \
         and only for devices on your own network. Nothing on the internet can use it.",
    );
    ui.add_space(6.0);
    para(ui, "Windows asks for your permission once.");
    ui.add_space(14.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        allow_button(app, ui);
        button_enabled(ui, "Not now", !app.asking).clicked()
    })
    .inner
}

fn wifi(ui: &mut Ui, w: &Option<Result<crate::wifi::Wifi, String>>) -> bool {
    let p = pal(ui);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("Connect a phone to this Wi-Fi").font(semibold(18.0)));
        ui.add_space(6.0);
        match w {
            None => {
                ui.add_space(30.0);
                ui.spinner();
                ui.add_space(30.0);
            }
            Some(Ok(w)) => {
                qr::show(ui, &w.code, 260.0, "QR code that joins the Wi-Fi");
                ui.add_space(4.0);
                bidi::wrapped(ui, &w.name, 16.0, p.text);
                ui.label(
                    RichText::new("Scan this first, then the code in the main window. It contains the Wi-Fi password, so show it only to people you would tell it to.")
                        .size(12.5)
                        .color(p.muted),
                );
            }
            Some(Err(e)) => {
                ui.add_space(10.0);
                ui.label(RichText::new(e).color(p.muted));
                ui.label(RichText::new("Choose the same Wi-Fi in the settings of your phone instead.").color(p.muted));
            }
        }
        ui.add_space(12.0);
        primary_button(ui, "Done", true).clicked()
    })
    .inner
}

fn faster(app: &mut App, ui: &mut Ui, h: &mut Option<Result<Hotspot, String>>) -> bool {
    let p = pal(ui);
    modal_title(ui, "Faster transfers");
    let net = app.net().cloned();
    let link = if app.demo {
        Some(200_000_000)
    } else {
        net.as_ref().and_then(|n| crate::nets::speed(&n.guid))
    };
    let on = matches!(h, Some(Ok(Hotspot { join: Some(_), .. })));
    match (net.map(|n| n.kind), link) {
        _ if on => {}
        (Some(Kind::Wifi), Some(l)) => {
            let (a, b) = crate::hotspot::over_router(l);
            para(
                ui,
                &format!(
                    "Files now cross the air twice: from the phone to your router, and from there to this PC. This PC's Wi-Fi \
                     link is {} Mbps at the moment, which usually gives {a} to {b} MB per second.",
                    l / 1_000_000
                ),
            );
        }
        (Some(Kind::Cable), _) => para(
            ui,
            "This PC is connected by cable, which is good: only the phone's Wi-Fi counts. Stay near the router, and use its \
             5 GHz Wi-Fi on the phone.",
        ),
        _ => para(ui, "The way between the phone and this PC decides how fast files go."),
    }
    ui.add_space(6.0);
    let mut switch = None;
    match h {
        None => {
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                ui.spinner();
                ui.add_space(20.0);
            });
        }
        Some(Ok(s)) => match &s.join {
            Some(w) => {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("1. Join the hotspot of this PC").font(semibold(15.0)));
                    qr::show(ui, &w.code, 210.0, "QR code that joins the hotspot of this PC");
                    bidi::wrapped(ui, &w.name, 15.0, p.text);
                    ui.label(
                        RichText::new("This code contains the hotspot's password.")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("2. Press Done and scan the code in the main window").font(semibold(15.0)));
                });
                ui.add_space(6.0);
                if s.fast {
                    para(ui, "It uses the fast 5 GHz band. If the phone does not see it, choose 2.4 GHz in Windows' settings.");
                } else if s.can_fast {
                    note(ui, Icon::WARNING, p.warn, "It may be using the slow 2.4 GHz band.");
                    if button(ui, "Use 5 GHz")
                        .on_hover_text("Connected phones have to join again")
                        .clicked()
                    {
                        switch = Some(true);
                    }
                } else {
                    para(
                        ui,
                        "This PC's Wi-Fi can make a hotspot only on the slower 2.4 GHz band.",
                    );
                }
            }
            None => {
                para(
                    ui,
                    if s.can_fast {
                        "Usually faster: this PC makes its own 5 GHz Wi-Fi, and the phone connects straight to it."
                    } else {
                        "This PC can make its own Wi-Fi for the phone, but only on the slower 2.4 GHz band. That helps when the \
                         router is far away."
                    },
                );
                ui.add_space(4.0);
                para(
                    ui,
                    "SendForge switches on Windows' mobile hotspot for this. It stays on, and on 5 GHz, until you change it. \
                     While a phone is connected, it uses the internet of this PC.",
                );
            }
        },
        Some(Err(e)) => note(ui, Icon::WARNING, p.warn, e),
    }
    ui.add_space(12.0);
    let close = ui
        .with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = match h {
                Some(Ok(s)) if s.join.is_none() => {
                    if primary_button(ui, &Icon::BOLT.with("Turn on the hotspot"), true).clicked() {
                        switch = Some(true);
                    }
                    button(ui, "Not now").clicked()
                }
                Some(Ok(_)) => {
                    let done = primary_button(ui, "Done", true).clicked();
                    if button(ui, "Turn it off").clicked() {
                        switch = Some(false);
                    }
                    done
                }
                _ => button(ui, "Close").clicked(),
            };
            if h.is_some() && button(ui, "Windows' settings").clicked() {
                crate::shell::open("ms-settings:network-mobilehotspot");
            }
            close
        })
        .inner;
    if let Some(on) = switch {
        if app.demo {
            app.dialog = super::demo::faster(on);
            return true;
        }
        *h = None;
        app.background(move || {
            let r = if on {
                crate::hotspot::start()
            } else {
                crate::hotspot::stop()
            };
            Some(Msg::Hotspot(r, true))
        });
    }
    close
}

/// Several lines; a single right-to-left one is drawn by Windows.
fn text_box(ui: &mut Ui, t: &mut String) -> egui::Response {
    // One identity for both kinds: the caret and the focus stay.
    let id = ui.id().with("message");
    let color = pal(ui).text;
    let hint = hint_text(ui, "Type or paste here");
    if bidi::needs_native(t) && !t.contains('\n') {
        let r = bidi::show_edit(ui, t, 14.0, color, |e| {
            e.id(id)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .margin(vec2(8.0, 6.0))
        })
        .response;
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.command) {
            // From here on it has several lines.
            let mut s = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
            let at = s.cursor.char_range().map_or(usize::MAX, |c| c.primary.index);
            let byte = t.char_indices().nth(at).map_or(t.len(), |c| c.0);
            t.insert(byte, '\n');
            let after = egui::text::CCursor::new(t[..=byte].chars().count());
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(after)));
            s.store(ui.ctx(), r.id);
            r.request_focus();
        }
        r
    } else {
        ui.add(
            egui::TextEdit::multiline(t)
                .id(id)
                .hint_text(hint)
                .desired_rows(6)
                .desired_width(f32::INFINITY)
                .margin(vec2(8.0, 6.0)),
        )
    }
}

fn text(app: &mut App, ui: &mut Ui, t: &mut String) -> bool {
    modal_title(ui, "Send text or a link");
    let color = pal(ui).text;
    let r = text_box(ui, t);
    if t.is_empty() {
        r.request_focus();
    }
    if bidi::needs_native(t) && t.contains('\n') {
        // Several lines are typed in a plain box; this is how they arrive.
        ui.add_space(8.0);
        ui.label(RichText::new("On the phone").size(12.5).color(pal(ui).muted));
        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for l in t.lines().take(200) {
                bidi::wrapped(ui, if l.is_empty() { " " } else { l }, 14.0, color);
            }
        });
    }
    ui.add_space(12.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let keys = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        let ok = !t.trim().is_empty();
        if primary_button(ui, "Send", ok).clicked() || (keys && ok) {
            app.share_text(&std::mem::take(t));
            return true;
        }
        let cancel = button(ui, "Cancel").clicked();
        if cancel {
            t.clear();
        }
        cancel
    })
    .inner
}

fn read(app: &mut App, ui: &mut Ui, t: &str) -> bool {
    modal_title(ui, "Text from your phone");
    let color = pal(ui).text;
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for l in t.lines().take(2000) {
            if l.is_empty() {
                ui.add_space(10.0);
            } else {
                bidi::wrapped(ui, l, 14.0, color);
            }
        }
    });
    ui.add_space(12.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if primary_button(ui, "Copy", true).clicked() {
            app.ctx.copy_text(t.into());
            app.toast("Copied.");
        }
        button(ui, "Close").clicked()
    })
    .inner
}

fn settings(app: &mut App, ui: &mut Ui) -> bool {
    modal_title(ui, "Settings");
    let mut changed = false;
    let folder = app.settings.save_folder();
    setting_row(ui, "Folder for received files", &folder.to_string_lossy(), |ui| {
        if button(ui, "Change…").clicked() {
            app.background(|| rfd::FileDialog::new().pick_folder().map(Msg::Folder));
        }
        if app.settings.folder.is_some() && button(ui, "Usual").on_hover_text("Downloads\\SendForge").clicked() {
            app.settings.folder = None;
            changed = true;
        }
    });
    setting_row(
        ui,
        "Ask before a new phone connects",
        "Even with the right code, you press Allow here first.",
        |ui| changed |= check(ui, &mut app.settings.ask, "Ask me").changed(),
    );
    setting_row(
        ui,
        "Remember phones",
        "A phone that was connected can come back without scanning, for 60 days.",
        |ui| changed |= check(ui, &mut app.settings.remember, "Remember").changed(),
    );
    setting_row(
        ui,
        "Text from the phone",
        "Puts it on the clipboard, ready to paste.",
        |ui| changed |= check(ui, &mut app.settings.copy_text, "Copy by itself").changed(),
    );
    setting_row(
        ui,
        "Keep the list of received files",
        "Only names and texts, only on this PC.",
        |ui| changed |= check(ui, &mut app.settings.history, "Keep").changed(),
    );
    setting_row(ui, "Theme", "", |ui| {
        let items = [
            (ThemeChoice::Light, "Light"),
            (ThemeChoice::Dark, "Dark"),
            (ThemeChoice::System, "Like Windows"),
        ];
        if segments(ui, &mut app.settings.theme, &items) {
            theme::apply_choice(ui.ctx(), app.settings.theme);
            changed = true;
        }
    });
    let used = app.port();
    setting_row(
        ui,
        "Port",
        &format!("The number at the end of the address. In use now: {used}."),
        |ui| {
            let new = app.port_text.parse::<u16>().ok().filter(|p| *p >= 1024);
            let ok = new.is_some_and(|p| p != app.settings.port);
            if button_enabled(ui, "Use", ok).clicked() {
                if let Some(p) = new {
                    app.settings.port = p;
                    changed = true;
                    app.listen();
                }
            }
            text_field(ui, &mut app.port_text, "5725", 70.0);
        },
    );
    if !app.demo && matches!(app.fire, Some((Verdict::Open, _))) {
        setting_row(ui, "Firewall", "Phones on your network may reach SendForge.", |ui| {
            if button_enabled(ui, "Remove the rule", !app.asking).clicked() {
                app.asking = true;
                app.background(|| Some(Msg::Removed(firewall::ask(false))));
            }
        });
    }
    if changed {
        app.changed();
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        small(ui, &format!("SendForge {} by Zheer Khalid,", env!("CARGO_PKG_VERSION")));
        if link(ui, "zheer.dev").clicked() {
            crate::shell::open("https://zheer.dev");
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            primary_button(ui, "Done", true).clicked()
        })
        .inner
    })
    .inner
}

fn step(ui: &mut Ui, n: usize, ok: Option<bool>, title: &str, text: &str, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
        let (c, t) = match ok {
            Some(true) => (p.ok, Icon::CHECK.glyph().to_string()),
            Some(false) => (p.warn, "!".to_string()),
            None => (p.accent, n.to_string()),
        };
        ui.painter().circle_filled(r.center(), 13.0, c.gamma_multiply(0.2));
        ui.painter()
            .text(r.center(), egui::Align2::CENTER_CENTER, t, semibold(13.0), c);
        ui.vertical(|ui| {
            ui.label(RichText::new(title).font(semibold(14.5)));
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(p.muted)).wrap());
            add(ui);
        });
    });
    ui.add_space(8.0);
}

fn help(app: &mut App, ui: &mut Ui) -> bool {
    modal_title(ui, "When the phone can't connect");
    let net = app.net().cloned();
    step(
        ui,
        1,
        Some(net.is_some()),
        "This PC is on a network",
        &net.as_ref().map_or(
            "No network was found. Connect to Wi-Fi or plug in the cable.".to_string(),
            |n| format!("It uses {}.", n.label()),
        ),
        |_| {},
    );
    let (ok, text) = match app.fire {
        Some((Verdict::Open, _)) => (Some(true), "Windows' firewall lets phones in."),
        Some((Verdict::Off, _)) => (Some(true), "Windows' firewall is switched off for this network."),
        Some((Verdict::Blocked, _)) => (
            Some(false),
            "Windows blocks SendForge. That happens when its question was answered with Cancel.",
        ),
        Some((Verdict::NoRule, _)) => (Some(false), "Windows has no rule yet that lets phones in."),
        None => (None, "Not checked yet."),
    };
    step(ui, 2, ok, "The firewall", text, |ui| {
        if ok == Some(false) {
            allow_button(app, ui);
        }
    });
    step(
        ui,
        3,
        None,
        "The phone is on the same Wi-Fi",
        "Not on mobile data and not on a guest Wi-Fi: guest networks keep devices apart. Some hotels, schools and offices do that too. A VPN on the phone or this PC can also be in the way.",
        |_| {},
    );
    step(
        ui,
        4,
        None,
        "The page opened in a real browser",
        "Some scanner apps show pages inside themselves, where files cannot be chosen. Use the camera app, or copy the address into Safari or Chrome.",
        |_| {},
    );
    step(
        ui,
        5,
        None,
        "Still nothing? Skip the router",
        "Switch on the mobile hotspot of this PC, connect the phone to it and choose \"Mobile hotspot\" under the code. This works anywhere, also without internet.",
        |ui| {
            if button(ui, "Open hotspot settings").clicked() {
                crate::shell::open("ms-settings:network-mobilehotspot");
            }
        },
    );
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        primary_button(ui, "Done", true).clicked()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types into the box: each step is one frame.
    fn typed(steps: &[&str]) -> String {
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let mut t = String::new();
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = text_box(ui, &mut t);
                    if t.is_empty() {
                        r.request_focus();
                    }
                });
            });
        };
        frame(vec![]);
        frame(vec![]);
        for s in steps {
            let e = if *s == "\n" {
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }
            } else {
                egui::Event::Text(s.to_string())
            };
            frame(vec![e]);
            frame(vec![]);
        }
        t
    }

    #[test]
    fn several_lines_in_every_language() {
        assert_eq!(typed(&["a", "\n", "b", "\n", "c"]), "a\nb\nc");
        assert_eq!(typed(&["سڵاو", "\n", "چۆنی", "\n", "x"]), "سڵاو\nچۆنی\nx");
    }
}
