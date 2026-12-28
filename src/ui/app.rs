//! The window: one page that shows the code to scan, what goes to the phone
//! and what came from it.

use super::theme::{self, pal_ctx, semibold, Icon};
use super::widgets::*;
use super::{bidi, demo, dialogs, lists, qr};
use crate::clip::Content;
use crate::config::{self, Settings, ThemeChoice};
use crate::firewall::Verdict;
use crate::hotspot::Hotspot;
use crate::hub::{Event, Hub, Look, Rules};
use crate::nets::{self, Net};
use crate::server::{self, Server};
use crate::sys::io_message;
use crate::wifi::Wifi;
use eframe::egui::{self, vec2, Align, Color32, Frame, Key, Layout, Margin, RichText, Sense, Stroke, Ui};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub struct Options {
    pub demo: bool,
    pub light: bool,
    pub screenshot: Option<PathBuf>,
    pub view: Option<String>,
    pub files: Vec<PathBuf>,
    pub first: Option<crate::single::First>,
}

pub enum Msg {
    Nets(Vec<Net>),
    /// The verdict for a network, and whether Windows calls it public.
    Fire(Verdict, bool),
    Files(Vec<PathBuf>),
    Folder(PathBuf),
    Thumb(PathBuf, Option<egui::ColorImage>),
    /// Started again, with these files.
    Again(Vec<PathBuf>),
    Allowed(Result<bool, String>),
    Removed(Result<bool, String>),
    Wifi(Result<Wifi, String>),
    /// The hotspot was looked at, or switched on or off by the user.
    Hotspot(Result<Hotspot, String>, bool),
    Pasted(Option<Content>),
}

#[derive(Clone, PartialEq)]
pub enum Dialog {
    None,
    Settings,
    Help,
    /// The question before the first start.
    Firewall,
    Wifi(Option<Result<Wifi, String>>),
    /// How files go faster. Nothing yet: Windows is busy.
    Faster(Option<Result<Hotspot, String>>),
    Text(String),
    /// A whole text that came from the phone.
    Read(String),
    OpenRisky(PathBuf),
    Close,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    until: f64,
    pub file: Option<PathBuf>,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
}

pub struct App {
    pub ctx: egui::Context,
    pub hub: Arc<Hub>,
    pub look: Look,
    pub settings: Settings,
    pub dialog: Dialog,
    pub nets: Vec<Net>,
    pub fire: Option<(Verdict, bool)>,
    /// None in the demo: nothing is stored and no network is used.
    pub data: Option<PathBuf>,
    pub demo: bool,
    /// The buttons of the administrator question wait for Windows.
    pub asking: bool,
    /// The hotspot was just switched on; its network is chosen when it shows up.
    to_hotspot: bool,
    pub port_text: String,
    /// A text that was typed but not sent yet.
    pub draft: String,
    server: Option<Server>,
    server_error: Option<String>,
    toasts: Vec<Toast>,
    pub thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
    thumb_jobs: Sender<PathBuf>,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    watch: Sender<()>,
    watched: Arc<std::sync::Mutex<(String, u16)>>,
    shot: Option<Shot>,
    dirty: bool,
    saved_got: u64,
    last_save: f64,
    awake: bool,
    leaving: bool,
    _tmp: Option<crate::store::TempDir>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, o: Options) -> App {
        let ctx = cc.egui_ctx.clone();
        theme::setup(&ctx);
        let (tx, rx) = channel();
        let mut settings = Settings::default();
        let (mut data, mut known, mut got, mut notes) = (None, vec![], vec![], vec![]);
        if !o.demo {
            let d = crate::store::data_dir();
            let s = config::load(&d);
            (settings, known, got, notes) = (s.settings, s.known, s.got, s.notes);
            data = Some(d);
        }
        if o.light {
            settings.theme = ThemeChoice::Light;
        } else if o.screenshot.is_some() {
            settings.theme = ThemeChoice::Dark;
        }
        theme::apply_choice(&ctx, settings.theme);
        let c = ctx.clone();
        let rules = Rules {
            folder: settings.save_folder(),
            ask: settings.ask,
            remember: settings.remember,
        };
        let pc = if o.demo {
            "Home PC".into()
        } else {
            crate::sys::pc_name()
        };
        let hub = Hub::new(rules, pc, Box::new(move || c.request_repaint()));
        if settings.remember {
            hub.load_known(&known);
        }
        hub.load_got(got);
        let (watch, wake) = channel();
        let mut app = App {
            look: Look::default(),
            dialog: Dialog::None,
            nets: vec![],
            fire: None,
            demo: o.demo,
            asking: false,
            to_hotspot: false,
            port_text: settings.port.to_string(),
            draft: String::new(),
            server: None,
            server_error: None,
            toasts: vec![],
            thumbs: HashMap::new(),
            thumb_jobs: thumb_worker(tx.clone(), ctx.clone()),
            watch,
            watched: Arc::default(),
            shot: o.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
            }),
            dirty: false,
            saved_got: 0,
            last_save: 0.0,
            awake: false,
            leaving: false,
            _tmp: None,
            data,
            settings,
            hub,
            rx,
            tx: tx.clone(),
            ctx: ctx.clone(),
        };
        for n in notes {
            app.error(n);
        }
        if app.demo {
            app._tmp = demo::fill(&mut app, o.view.as_deref().unwrap_or("main"));
        } else {
            app.nets = nets::list();
            app.look_at_firewall();
            let blocked = matches!(app.fire, Some((Verdict::NoRule | Verdict::Blocked, _)));
            if blocked && !app.settings.firewall_later {
                // First our own question; Windows' harder one then never comes.
                app.dialog = Dialog::Firewall;
            } else {
                app.listen();
            }
            let folder = app.settings.save_folder();
            let _ = std::thread::Builder::new()
                .name("sweep".into())
                .spawn(move || crate::hub::sweep(&folder));
            // Also when no phone is there and the window is hidden.
            let h = Arc::downgrade(&app.hub);
            let _ = std::thread::Builder::new().name("clock".into()).spawn(move || {
                while let Some(h) = h.upgrade() {
                    h.expire();
                    drop(h);
                    std::thread::sleep(Duration::from_secs(5));
                }
            });
            let (t, c) = (tx.clone(), ctx.clone());
            let w = app.watched.clone();
            let _ = std::thread::Builder::new()
                .name("networks".into())
                .spawn(move || watch_networks(t, c, w, wake));
            if let Some(f) = o.first {
                f.listen(move |files| {
                    let _ = tx.send(Msg::Again(files));
                    ctx.request_repaint();
                });
            }
        }
        app.share(o.files);
        app
    }

    // ---- The network ---------------------------------------------------------

    pub fn net(&self) -> Option<&Net> {
        self.nets
            .iter()
            .find(|n| n.name == self.settings.network)
            .or(self.nets.first())
    }

    pub fn port(&self) -> u16 {
        self.server.as_ref().map_or(self.settings.port, |s| s.port)
    }

    fn look_at_firewall(&mut self) {
        let Some(n) = self.net().cloned() else { return };
        let (port, exe) = (self.port(), std::env::current_exe().unwrap_or_default());
        // COM wants a thread of its own; the window's is set up differently.
        let r = std::thread::spawn(move || {
            let public = nets::is_public(&n.guid).unwrap_or(false);
            (crate::firewall::check(&exe, port, public), public)
        })
        .join();
        self.fire = r.ok();
    }

    /// Starts to answer phones. Not in the demo.
    pub fn listen(&mut self) {
        if self.demo {
            return;
        }
        self.server = None;
        match Server::start(self.hub.clone(), Ipv4Addr::UNSPECIFIED, self.settings.port) {
            Ok(s) => {
                self.server = Some(s);
                self.server_error = None;
            }
            Err(_) => {
                self.server_error = Some(format!(
                "SendForge could not start on port {}. Another program may use it; choose another number in Settings.",
                self.settings.port
            ))
            }
        }
        self.tell_watcher();
    }

    /// After a question was answered; a server that runs keeps running.
    pub fn listen_if_needed(&mut self) {
        if self.server.is_none() {
            self.listen();
        }
    }

    fn use_hotspot(&mut self, on: bool) {
        let there = self
            .nets
            .iter()
            .find(|n| n.kind == nets::Kind::Hotspot)
            .map(|n| n.name.clone());
        self.to_hotspot = on && there.is_none();
        if on {
            if let Some(n) = there {
                self.settings.network = n;
            }
        } else if there.is_some_and(|n| n == self.settings.network) {
            // Back to what fits best.
            self.settings.network.clear();
        }
        self.changed();
        self.tell_watcher();
    }

    pub fn tell_watcher(&self) {
        let n = self.net().map(|n| n.guid.clone()).unwrap_or_default();
        *self.watched.lock().unwrap_or_else(|e| e.into_inner()) = (n, self.port());
        let _ = self.watch.send(());
    }

    pub fn link(&self) -> Option<String> {
        if !self.demo && self.server.is_none() {
            return None;
        }
        self.net()
            .map(|n| server::link(&n.ip.to_string(), self.port(), &self.look.key))
    }

    // ---- Doing things ----------------------------------------------------------

    pub fn toast(&mut self, t: impl Into<String>) {
        self.push(t.into(), false, None);
    }
    pub fn error(&mut self, t: impl Into<String>) {
        self.push(t.into(), true, None);
    }
    fn push(&mut self, text: String, error: bool, file: Option<PathBuf>) {
        if self.toasts.iter().any(|t| t.text == text) {
            return;
        }
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast {
            text,
            error,
            until: f64::MAX,
            file,
        });
    }

    pub fn share(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        match self.hub.share(files) {
            0 => {}
            1 => self.error("One of these cannot be read, so it was left out."),
            n => self.error(format!("{n} of these cannot be read, so they were left out.")),
        }
    }

    /// The folder for pasted things that become files.
    fn pasted(&self) -> PathBuf {
        self.data
            .clone()
            .or_else(|| self._tmp.as_ref().map(|t| t.0.clone()))
            .unwrap_or_else(std::env::temp_dir)
            .join("pasted")
    }

    pub fn share_text(&mut self, t: &str) {
        if self.hub.share_text(t) {
            return;
        }
        // Too long to show on a phone's page.
        match crate::clip::keep(&self.pasted(), "Text", "txt", t.as_bytes()) {
            Ok(f) => {
                self.share(vec![f]);
                self.toast("This text is very long, so it is offered as a file.");
            }
            Err(e) => self.error(format!("The text could not be kept. {}", io_message(&e))),
        }
    }

    pub fn background(&self, f: impl FnOnce() -> Option<Msg> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let _ = std::thread::Builder::new().name("work".into()).spawn(move || {
            if let Some(m) = f() {
                let _ = tx.send(m);
            }
            ctx.request_repaint();
        });
    }

    pub fn paste(&self) {
        self.background(|| Some(Msg::Pasted(crate::clip::read())));
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.hub.set_rules(Rules {
            folder: self.settings.save_folder(),
            ask: self.settings.ask,
            remember: self.settings.remember,
        });
    }

    /// Opens a received file; programs and the like only after a question.
    pub fn open(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !p.exists() {
            self.error("This file is not there any more. It was moved or deleted.");
        } else if crate::names::risky(&name) {
            self.dialog = Dialog::OpenRisky(p.into());
        } else if !crate::shell::open_path(p) {
            self.error("Windows has no program that opens this file.");
        }
    }

    pub fn reveal(&mut self, p: &Path) {
        if !crate::shell::reveal(p) {
            self.error("This file is not there any more. It was moved or deleted.");
        }
    }

    pub fn thumb(&mut self, p: &Path) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(p) {
            return t.clone();
        }
        if self.thumbs.len() > 400 {
            self.thumbs.clear();
        }
        self.thumbs.insert(p.into(), None);
        let _ = self.thumb_jobs.send(p.into());
        None
    }

    fn message(&mut self, m: Msg) {
        match m {
            Msg::Nets(n) => {
                if n != self.nets {
                    self.nets = n;
                    // The one just switched on is meant to be used.
                    if let Some(h) = self
                        .nets
                        .iter()
                        .find(|n| n.kind == nets::Kind::Hotspot)
                        .filter(|_| self.to_hotspot)
                    {
                        self.settings.network = h.name.clone();
                        self.to_hotspot = false;
                        self.changed();
                    }
                    self.tell_watcher();
                }
            }
            Msg::Fire(v, p) => self.fire = Some((v, p)),
            Msg::Files(f) => self.share(f),
            Msg::Folder(f) => {
                self.settings.folder = Some(f);
                self.changed();
            }
            Msg::Thumb(p, i) => {
                let t = i.map(|i| self.ctx.load_texture("thumb", i, egui::TextureOptions::LINEAR));
                self.thumbs.insert(p, t);
            }
            Msg::Again(files) => {
                self.share(files);
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Msg::Allowed(r) => {
                self.asking = false;
                match r {
                    Ok(true) => {
                        self.look_at_firewall();
                        self.toast("Phones on your network can reach SendForge now.");
                        if self.dialog == Dialog::Firewall {
                            self.dialog = Dialog::None;
                        }
                    }
                    Ok(false) => self.toast("Nothing was changed: Windows' question was answered with No."),
                    Err(e) => self.error(e),
                }
                if self.server.is_none() && self.dialog != Dialog::Firewall {
                    self.listen();
                }
            }
            Msg::Removed(r) => {
                self.asking = false;
                match r {
                    Ok(true) => {
                        self.look_at_firewall();
                        if matches!(self.fire, Some((Verdict::Open, _))) {
                            self.error("A rule for SendForge is still there. You can remove it in Windows Security.");
                        } else {
                            self.toast("The firewall rule is gone.");
                        }
                    }
                    Ok(false) => {}
                    Err(e) => self.error(e),
                }
            }
            Msg::Hotspot(h, switched) => {
                if switched {
                    self.use_hotspot(h.as_ref().is_ok_and(|h| h.join.is_some()));
                }
                if matches!(self.dialog, Dialog::Faster(_)) {
                    self.dialog = Dialog::Faster(Some(h));
                }
            }
            Msg::Wifi(w) => {
                if matches!(self.dialog, Dialog::Wifi(_)) {
                    self.dialog = Dialog::Wifi(Some(w));
                }
            }
            Msg::Pasted(None) => self.toast("There is nothing on the clipboard that can be sent."),
            Msg::Pasted(Some(Content::Files(f))) => self.share(f),
            Msg::Pasted(Some(Content::Text(t))) => self.share_text(&t),
            Msg::Pasted(Some(Content::Picture(p))) => match crate::clip::keep_picture(&self.pasted(), &p) {
                Ok(f) => self.share(vec![f]),
                Err(e) => self.error(format!("The picture could not be kept. {}", io_message(&e))),
            },
        }
    }

    fn events(&mut self) {
        let e = self.hub.events();
        if e.is_empty() {
            return;
        }
        let mut files = vec![];
        for e in e {
            match e {
                Event::NewDevice(n) => {
                    self.dirty = true;
                    if !self.settings.ask {
                        self.toast(format!("{n} is connected."));
                    }
                }
                Event::File(g) => files.push(g),
                Event::Text(g) => {
                    let t = g.text.unwrap_or_default();
                    if self.settings.copy_text {
                        self.ctx.copy_text(t.to_string());
                        self.toast(format!("Text from {} is on the clipboard.", g.from));
                    }
                }
                Event::Failed(n, why) => self.error(format!("{n}: {why}")),
            }
        }
        if let Some(last) = files.last() {
            let text = if files.len() == 1 {
                format!("{} arrived from {}.", last.name, last.from)
            } else {
                format!("{} files arrived from {}.", files.len(), last.from)
            };
            // Many files one after the other: one message, brought up to date.
            self.toasts.retain(|t| t.file.is_none());
            self.push(text, false, last.path.clone());
        }
        if !self.ctx.input(|i| i.focused) {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
    }

    fn save(&mut self) {
        self.dirty = false;
        let Some(d) = self.data.clone() else { return };
        let mut r = crate::store::save(&config::settings_path(&d), &self.settings);
        r = r.and_then(|()| {
            if self.settings.remember {
                crate::store::save(&config::known_path(&d), &self.hub.known())
            } else {
                config::erase(&config::known_path(&d))
            }
        });
        r = r.and_then(|()| {
            if self.settings.history {
                crate::store::save(&config::got_path(&d), &self.hub.got())
            } else {
                config::erase(&config::got_path(&d))
            }
        });
        if let Err(e) = r {
            self.error(format!("The settings could not be saved. {}", io_message(&e)));
        }
    }

    /// Forgets the list, on the disk as well. The files stay.
    pub fn clear_received(&mut self) {
        self.hub.forget(None);
        if let Some(d) = &self.data {
            if let Err(e) = config::erase(&config::got_path(d)) {
                let m = io_message(&e);
                self.error(format!("The list could not be deleted. {m}"));
            }
        }
    }

    // ---- Drawing ---------------------------------------------------------------

    fn top(&mut self, ctx: &egui::Context) {
        let p = pal_ctx(ctx);
        egui::TopBottomPanel::top("top")
            .frame(Frame::new().fill(p.rail).inner_margin(Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let logo = super::logo_texture(ctx);
                    ui.add(egui::Image::new(&logo).fit_to_exact_size(vec2(30.0, 30.0)));
                    ui.label(RichText::new("SendForge").font(semibold(17.0)));
                    ui.label(
                        RichText::new(if self.demo {
                            "Demo: invented phones and files"
                        } else {
                            "Straight between your phone and this PC. No cloud, no account."
                        })
                        .size(12.5)
                        .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, &Icon::SETTINGS.with("Settings")).clicked() {
                            self.dialog = Dialog::Settings;
                        }
                        if button(ui, &Icon::INFO.with("Phone can't connect?")).clicked() {
                            self.dialog = Dialog::Help;
                        }
                    });
                });
            });
    }

    fn side(&mut self, ctx: &egui::Context) {
        let p = pal_ctx(ctx);
        egui::SidePanel::left("side")
            .exact_width(336.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.bg).inner_margin(Margin {
                left: 18,
                right: 8,
                top: 16,
                bottom: 16,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    card(ui, |ui| self.connect_card(ui));
                    ui.add_space(10.0);
                    self.phones(ui);
                });
            });
    }

    fn connect_card(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Scan with your phone's camera").font(semibold(17.0)));
            ui.add_space(4.0);
            match self.link() {
                Some(l) => {
                    qr::show(ui, &l, 236.0, "QR code that connects your phone");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("No app needed: a page opens in the browser.")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.add_space(6.0);
                    let ip = self.net().map(|n| n.ip.to_string()).unwrap_or_default();
                    ui.label(
                        RichText::new("Or open this address in its browser")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.label(RichText::new(format!("{ip}:{}", self.port())).font(semibold(17.0)));
                    let c = &self.look.code;
                    if c.is_empty() {
                        ui.label(
                            RichText::new("Too many wrong digits were typed, so only the code above works. Press New code to get new digits.")
                                .size(12.5)
                                .color(p.muted),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            // Centred by hand: two texts of different colour.
                            ui.add_space((ui.available_width() - 92.0).max(0.0) / 2.0);
                            ui.label(RichText::new("and type").size(12.5).color(p.muted));
                            ui.label(
                                RichText::new(c)
                                    .font(semibold(21.0))
                                    .color(p.accent),
                            );
                        });
                    }
                }
                None => {
                    ui.add_space(30.0);
                    let (title, text) = match &self.server_error {
                        Some(e) => ("SendForge is not ready", e.clone()),
                        None if self.net().is_none() => (
                            "No network",
                            "Connect this PC to your Wi-Fi or router. Without one, switch on Windows' mobile hotspot \
                             and connect your phone to it."
                                .into(),
                        ),
                        None => ("One more step", "Answer the question about the firewall first.".into()),
                    };
                    ui.label(RichText::new(title).font(semibold(16.0)));
                    ui.label(RichText::new(text).color(p.muted));
                    ui.add_space(8.0);
                    if self.net().is_none() && self.server_error.is_none() {
                        if button(ui, "Open hotspot settings").clicked() {
                            crate::shell::open("ms-settings:network-mobilehotspot");
                        }
                    } else if self.server.is_none() && button(ui, "Try again").clicked() {
                        self.listen();
                    }
                    ui.add_space(20.0);
                }
            }
        });
        if self.link().is_some() {
            ui.add_space(6.0);
            if self.nets.len() > 1 {
                let now = self.net().map(Net::label).unwrap_or_default();
                let all: Vec<String> = self.nets.iter().map(Net::label).collect();
                let w = ui.available_width();
                if let Some(i) = choose(ui, "net", "Network", &now, w, &all) {
                    self.settings.network = self.nets[i].name.clone();
                    self.changed();
                    self.tell_watcher();
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let w = (ui.available_width() - 6.0) / 2.0;
                let b = |ui: &mut Ui, t: String| ui.add_sized([w, 30.0], egui::Button::new(t).corner_radius(8));
                if b(ui, Icon::GLOBE.with("Join my Wi-Fi"))
                    .on_hover_text("Shows a second code that connects a phone to this Wi-Fi")
                    .clicked()
                {
                    self.dialog = Dialog::Wifi(None);
                    if self.demo {
                        self.dialog = demo::wifi();
                    } else if let Some(n) = self.net().cloned() {
                        self.background(move || Some(Msg::Wifi(crate::wifi::current(&n.guid))));
                    }
                }
                if b(ui, Icon::REFRESH.with("New code"))
                    .on_hover_text("The code shown now stops working. Phones that are connected stay connected.")
                    .clicked()
                {
                    self.hub.new_key();
                    self.toast("A new code is shown. The old one no longer works.");
                }
            });
        }
        if self.link().is_some() {
            ui.add_space(2.0);
            let w = ui.available_width();
            if ui
                .add_sized(
                    [w, 30.0],
                    egui::Button::new(Icon::BOLT.with("Faster transfers")).corner_radius(8),
                )
                .on_hover_text("Skip the router: the phone connects straight to this PC")
                .clicked()
            {
                self.dialog = Dialog::Faster(None);
                if self.demo {
                    self.dialog = demo::faster(false);
                } else {
                    self.background(|| Some(Msg::Hotspot(crate::hotspot::read(), false)));
                }
            }
        }
        if matches!(self.fire, Some((Verdict::Blocked | Verdict::NoRule, _))) && self.link().is_some() {
            ui.add_space(6.0);
            note(
                ui,
                Icon::WARNING,
                p.warn,
                "Windows' firewall may keep phones out. One click lets them in.",
            );
            if button(ui, "Let phones in…").clicked() {
                self.dialog = Dialog::Firewall;
            }
        }
    }

    fn phones(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui);
        let (here, away): (Vec<_>, Vec<_>) = self
            .look
            .devices
            .iter()
            .filter(|d| d.allowed)
            .cloned()
            .partition(|d| d.here());
        if here.is_empty() && away.is_empty() {
            return;
        }
        card(ui, |ui| {
            section(ui, "Phones");
            for (d, on) in here.iter().map(|d| (d, true)).chain(away.iter().map(|d| (d, false))) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let c = if on { p.ok } else { p.faint };
                ui.painter().circle_filled(r.left_center() + vec2(6.0, 0.0), 5.0, c);
                let mut t = r;
                t.min.x += 20.0;
                t.max.x -= 34.0 + if on { 0.0 } else { 44.0 };
                bidi::text(ui, t, &d.name, 14.0, on, if on { p.text } else { p.muted });
                if !on {
                    ui.painter().text(
                        r.right_center() - vec2(36.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        "away",
                        theme::regular(12.0),
                        p.faint,
                    );
                }
                let x = egui::Rect::from_center_size(r.right_center() - vec2(14.0, 0.0), vec2(28.0, 28.0));
                let mut u = ui.new_child(egui::UiBuilder::new().max_rect(x));
                if icon_button(&mut u, Icon::CLOSE, &format!("Disconnect {}", d.name)).clicked() {
                    self.hub.remove_device(&d.id);
                    self.dirty = true;
                    self.toast(format!("{} was disconnected. It has to scan the code again.", d.name));
                }
            }
        });
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for t in &mut self.toasts {
            if t.until == f64::MAX {
                t.until = now + if t.error || t.file.is_some() { 9.0 } else { 4.5 };
            }
        }
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        let p = pal_ctx(ctx);
        let (mut dismiss, mut open, mut reveal) = (None, None, None);
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    let edge = if t.error { p.danger } else { p.ok };
                    let r = Frame::new()
                        .fill(p.card)
                        .stroke(Stroke::new(1.5_f32, edge))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(400.0);
                            ui.horizontal(|ui| {
                                let i = if t.error { Icon::WARNING } else { Icon::CHECK };
                                ui.label(RichText::new(i.glyph()).color(edge));
                                ui.vertical(|ui| {
                                    bidi::wrapped(ui, &t.text, 14.0, p.text);
                                    if let Some(f) = &t.file {
                                        ui.horizontal(|ui| {
                                            if button(ui, "Open").clicked() {
                                                open = Some(f.clone());
                                            }
                                            if button(ui, "Show in folder").clicked() {
                                                reveal = Some(f.clone());
                                            }
                                        });
                                    }
                                });
                            });
                        });
                    if r.response.interact(Sense::click()).clicked() {
                        dismiss = Some(i);
                    }
                }
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
        if let Some(f) = open {
            self.open(&f);
        }
        if let Some(f) = reveal {
            self.reveal(&f);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn drops(&mut self, ctx: &egui::Context) {
        let (hovering, dropped) = ctx.input(|i| {
            let paths: Vec<PathBuf> = i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect();
            (!i.raw.hovered_files.is_empty(), paths)
        });
        self.share(dropped);
        if hovering {
            let p = pal_ctx(ctx);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            let rect = ctx.screen_rect();
            painter.rect_filled(rect, 0.0, p.bg.gamma_multiply(0.88));
            painter.rect_stroke(
                rect.shrink(14.0),
                14.0,
                Stroke::new(2.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to send to your phone",
                semibold(26.0),
                p.text,
            );
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.dialog != Dialog::None {
            return;
        }
        // egui reports pasted text, but for files only that the key came up.
        let (paste, open) = ctx.input_mut(|i| {
            let text = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
            let up = i.events.iter().any(
                |e| matches!(e, egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } if modifiers.command),
            );
            let was = i.time;
            ((text, up, was), i.consume_key(egui::Modifiers::COMMAND, Key::O))
        });
        let id = egui::Id::new("last-paste");
        let last: f64 = ctx.data(|d| d.get_temp(id)).unwrap_or(-9.0);
        if paste.0 {
            ctx.data_mut(|d| d.insert_temp(id, paste.2));
            self.paste();
        } else if paste.1 && paste.2 - last > 1.0 {
            self.paste();
        }
        if open {
            lists::pick_files(self);
        }
    }

    fn picture(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let [w, h] = img.size;
            let buf: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
            if let Some(dir) = shot.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = image::save_buffer(&shot.path, &buf, w as u32, h as u32, image::ColorType::Rgb8) {
                eprintln!("screenshot failed: {e}");
            }
            self.leaving = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        shot.frames += 1;
        ctx.request_repaint();
        if ctx.input(|i| i.time) > 2.0 && shot.frames > 25 && !shot.requested {
            shot.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }

    pub fn leave(&mut self) {
        self.leaving = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Makes small pictures one after the other.
fn thumb_worker(tx: Sender<Msg>, ctx: egui::Context) -> Sender<PathBuf> {
    let (jobs, work) = channel::<PathBuf>();
    let _ = std::thread::Builder::new().name("pictures".into()).spawn(move || {
        while let Ok(p) = work.recv() {
            let i = crate::thumbs::small(&p).map(|i| {
                let i = i.to_rgba8();
                egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
            });
            if tx.send(Msg::Thumb(p, i)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    jobs
}

/// Notices another Wi-Fi, a cable or a changed firewall.
fn watch_networks(
    tx: Sender<Msg>,
    ctx: egui::Context,
    watched: Arc<std::sync::Mutex<(String, u16)>>,
    wake: Receiver<()>,
) {
    let exe = std::env::current_exe().unwrap_or_default();
    let (mut before, mut fire) = (None, None);
    loop {
        if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) = wake.recv_timeout(Duration::from_secs(4)) {
            return;
        }
        while wake.try_recv().is_ok() {}
        let n = nets::list();
        if before.as_ref() != Some(&n) {
            before = Some(n.clone());
            if tx.send(Msg::Nets(n)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
        let (guid, port) = watched.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if guid.is_empty() {
            continue;
        }
        let public = nets::is_public(&guid).unwrap_or(false);
        let v = (crate::firewall::check(&exe, port, public), public);
        if fire != Some(v) {
            fire = Some(v);
            let _ = tx.send(Msg::Fire(v.0, v.1));
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        if self.shot.is_some() {
            // The mouse must not leave marks in pictures.
            raw.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::MouseMoved(_)
                )
            });
        }
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            self.message(m);
        }
        self.events();
        if let Some(l) = self.hub.look(&self.look) {
            self.look = l;
        }
        self.keys(ctx);
        self.top(ctx);
        self.side(ctx);
        let p = pal_ctx(ctx);
        let frame = Frame::new().fill(p.bg).inner_margin(Margin {
            left: 8,
            right: 18,
            top: 16,
            bottom: 16,
        });
        egui::CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| lists::ui(self, ui));
        dialogs::show(self, ctx);
        self.drops(ctx);
        self.show_toasts(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && self.look.busy && !self.leaving && !self.demo {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Dialog::Text(t) = &mut self.dialog {
                self.draft = std::mem::take(t);
            }
            self.dialog = Dialog::Close;
        }
        if self.awake != self.look.busy && !self.demo {
            self.awake = self.look.busy;
            crate::sys::keep_awake(self.awake);
        }
        let now = ctx.input(|i| i.time);
        if self.look.listed != self.saved_got {
            self.saved_got = self.look.listed;
            self.dirty = true;
        }
        if self.dirty && now - self.last_save > 1.5 && !ctx.input(|i| i.pointer.any_down()) {
            self.last_save = now;
            self.save();
        } else if self.dirty {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if self.look.devices.iter().any(|d| d.here()) && !self.demo {
            // Notices when a phone goes away.
            ctx.request_repaint_after(Duration::from_secs(3));
        }
        self.picture(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.server = None;
        self.hub.close();
        self.save();
        if self.awake {
            crate::sys::keep_awake(false);
        }
    }

    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        Color32::to_normalized_gamma_f32(v.panel_fill)
    }
}
