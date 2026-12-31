// SPDX-License-Identifier: AGPL-3.0-or-later
mod actions;
mod complete;
pub(super) mod conn;
mod console;
mod discord_rpc;
mod editor;
mod find;
mod fuzzy;
mod home;
mod icons;
mod library;
mod palette;
mod scripts;
mod settings;
mod shell;
mod syntax;
mod textops;
pub(super) mod theme;
mod toasts;
mod util;
mod widgets;

use super::config::{Session, Settings, TabData};
use super::shared::{send_script, Kind, LogTail};
use eframe::egui;
use icons::Icon;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use theme::{DIM, ERR, PANEL, TEXT, WARN};

const MAX_SCRIPT_BYTES: usize = 16 * 1024 * 1024;
const HISTORY_CAP: usize = 100;
const KEEP_SOURCE_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Editor,
    Library,
    Console,
    Settings,
}

impl Page {
    pub const MAIN: [Page; 4] = [Page::Home, Page::Editor, Page::Library, Page::Console];

    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Editor => "Editor",
            Page::Library => "Library",
            Page::Console => "Console",
            Page::Settings => "Settings",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::Editor => Icon::Editor,
            Page::Library => Icon::Library,
            Page::Console => Icon::Console,
            Page::Settings => Icon::Settings,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Editor => "editor",
            Page::Library => "library",
            Page::Console => "console",
            Page::Settings => "settings",
        }
    }

    fn from_key(k: &str) -> Page {
        [Page::Home, Page::Editor, Page::Library, Page::Console, Page::Settings]
            .into_iter()
            .find(|p| p.key() == k)
            .unwrap_or(Page::Editor)
    }
}

pub struct Tab {
    id: u64,
    title: String,
    path: Option<PathBuf>,
    source: String,
    saved: String,
    pinned: bool,
}

impl Tab {
    fn dirty(&self) -> bool {
        self.source != self.saved
    }
}

#[derive(Clone)]
pub struct ClosedTab {
    title: String,
    path: Option<PathBuf>,
    source: String,
}

#[derive(Clone, PartialEq)]
pub enum RunState {
    Pending,
    Sent,
    Failed(String),
}

#[derive(Clone)]
pub struct RunRecord {
    id: u64,
    time: String,
    title: String,
    bytes: usize,
    state: RunState,
    source: Option<String>,
}

pub struct ModernApp {
    settings: Settings,
    saved_settings: String,
    saved_session: String,
    last_session_save: Instant,
    look: (usize, f32, bool, f32),
    page: Page,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,
    closed: Vec<ClosedTab>,
    ed: editor::State,
    console: console::State,
    model: console::Model,
    log: LogTail,
    lib: library::Library,
    history: Vec<RunRecord>,
    next_run_id: u64,
    runs_tx: Sender<(u64, Result<rakione::core::ipc::status::Outcome, String>)>,
    runs_rx: Receiver<(u64, Result<rakione::core::ipc::status::Outcome, String>)>,
    palette: palette::Palette,
    set_ui: settings::State,
    toasts: toasts::Toasts,
    conn: conn::Conn,
    status: String,
    status_kind: Kind,
    help_open: bool,
    autoexec_done: bool,
    rpc_enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    updated: Receiver<String>,
}

impl ModernApp {
    pub fn new(ctx: &egui::Context, settings: Settings) -> Self {
        let session = Session::load();
        let look = Self::look_of(&settings);
        theme::apply(ctx, settings.accent_color(), settings.ui_font_size, settings.compact, settings.ui_scale);
        let (runs_tx, runs_rx) = channel();
        let mut next_tab_id = 1;
        let mut tabs: Vec<Tab> = session
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t): (usize, &TabData)| {
                let id = next_tab_id;
                next_tab_id += 1;
                Tab {
                    id,
                    title: t.title.clone(),
                    path: t.path.as_ref().map(PathBuf::from),
                    saved: if t.path.is_some() { String::new() } else { t.source.clone() },
                    source: t.source.clone(),
                    pinned: session.pinned.contains(&i),
                }
            })
            .collect();
        for t in &mut tabs {
            if let Some(p) = &t.path {
                t.saved = std::fs::read_to_string(p).unwrap_or_else(|_| t.source.clone());
            }
        }
        if tabs.is_empty() {
            tabs.push(Tab {
                id: next_tab_id,
                title: "Script 1".into(),
                path: None,
                source: "print(\"Hello from Rakione\")\n".into(),
                saved: "print(\"Hello from Rakione\")\n".into(),
                pinned: false,
            });
            next_tab_id += 1;
        }
        let console_state = console::State::new(settings.timestamps, settings.autoscroll);
        let lib = library::Library::new(&settings, &session);
        let page = if session.page.is_empty() { Page::Editor } else { Page::from_key(&session.page) };
        let installed = std::env::current_exe().is_ok_and(|exe| crate::update::is_installed(&exe));
        let launch = settings.launch_nightcap && installed && crate::launch::state() == crate::launch::Nightcap::Stopped;
        let rpc_enabled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(settings.discord_rpc));
        let mut app = Self {
            saved_settings: settings.serialize(),
            saved_session: session.serialize(),
            last_session_save: Instant::now(),
            look,
            page,
            active: session.active.min(tabs.len() - 1),
            tabs,
            next_tab_id,
            closed: Vec::new(),
            ed: editor::State::default(),
            console: console_state,
            model: console::Model::default(),
            log: LogTail::new(),
            lib,
            history: Vec::new(),
            next_run_id: 1,
            runs_tx,
            runs_rx,
            palette: palette::Palette::default(),
            set_ui: settings::State::default(),
            toasts: toasts::Toasts::default(),
            conn: conn::Conn::new(),
            status: "Ready".into(),
            status_kind: Kind::Info,
            help_open: false,
            autoexec_done: false,
            rpc_enabled: std::sync::Arc::clone(&rpc_enabled),
            updated: crate::update::start(settings.auto_update),
            settings,
        };
        if launch {
            app.run_action(ctx, actions::Action::LaunchNightcap);
        }
        discord_rpc::start(rpc_enabled);
        app
    }

    fn look_of(s: &Settings) -> (usize, f32, bool, f32) {
        (s.accent, s.ui_font_size, s.compact, s.ui_scale)
    }

    fn set_status(&mut self, kind: Kind, text: impl Into<String>) {
        self.status = text.into();
        self.status_kind = kind;
    }

    fn notify(&mut self, kind: Kind, text: impl Into<String>) {
        let text = text.into();
        self.toasts.push(kind, text.clone());
        self.set_status(kind, text);
    }

    pub(super) fn execute_source(&mut self, src: &str, label: &str) {
        if src.trim().is_empty() {
            self.notify(Kind::Warn, "Nothing to execute: the script is empty");
            return;
        }
        if src.len() > MAX_SCRIPT_BYTES {
            self.notify(Kind::Err, "Script is larger than the 16 MB limit");
            return;
        }
        let id = self.next_run_id;
        self.next_run_id += 1;
        self.history.push(RunRecord {
            id,
            time: util::now_hms(),
            title: label.to_string(),
            bytes: src.len(),
            state: RunState::Pending,
            source: (src.len() <= KEEP_SOURCE_BYTES).then(|| src.to_string()),
        });
        if self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
        let sock = self.settings.sock();
        let tx = self.runs_tx.clone();
        let body = src.to_string();
        let spawned = std::thread::Builder::new().name("rakione-send".into()).spawn(move || {
            let res = send_script(&sock, &body).map_err(|e| format!("{e} (is the game injected? socket {sock})"));
            let _ = tx.send((id, res));
        });
        if let Err(e) = spawned {
            let _ = self.runs_tx.send((id, Err(format!("cannot start sender thread: {e}"))));
        }
        self.set_status(Kind::Info, format!("Sending {label}"));
    }

    pub(super) fn stop_scripts(&mut self) {
        match rakione::core::ipc::status::stop(&self.settings.sock()) {
            Ok(()) => self.notify(Kind::Ok, "Stopping scripts"),
            Err(e) => self.notify(Kind::Err, format!("Stop failed: {e}")),
        }
    }

    fn poll_runs(&mut self) {
        while let Ok((id, res)) = self.runs_rx.try_recv() {
            let Some(rec) = self.history.iter_mut().find(|r| r.id == id) else { continue };
            let (title, bytes) = (rec.title.clone(), rec.bytes);
            use rakione::core::ipc::status::Outcome;
            let res = res.and_then(|outcome| match outcome {
                Outcome::Failed(e) => Err(e),
                Outcome::Returned(values) if !values.is_empty() => Ok(format!("{title} returned {}", values.chars().take(120).collect::<String>())),
                Outcome::Returned(_) => Ok(format!("{title} finished")),
                Outcome::Running => Ok(format!("{title} is running")),
                Outcome::NoAnswer => Ok(format!("Sent {title} ({})", util::human_size(bytes as u64))),
            });
            match res {
                Ok(message) => {
                    rec.state = RunState::Sent;
                    self.notify(Kind::Ok, message);
                }
                Err(e) => {
                    rec.state = RunState::Failed(e.clone());
                    self.notify(Kind::Err, format!("{title} failed: {e}"));
                }
            }
        }
    }

    fn run_autoexec(&mut self) {
        self.autoexec_done = true;
        let list = self.settings.autoexec.clone();
        let mut sent = 0;
        for p in &list {
            match std::fs::read_to_string(p) {
                Ok(src) => {
                    let name = std::path::Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
                    self.execute_source(&src, &format!("auto: {name}"));
                    sent += 1;
                }
                Err(e) => self.notify(Kind::Err, format!("Auto-execute skipped {p}: {e}")),
            }
        }
        if sent > 0 {
            self.notify(Kind::Info, format!("Auto-executed {sent} script{}", if sent == 1 { "" } else { "s" }));
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        self.pump_log();
        self.poll_runs();
        let sock = self.settings.sock();
        if let Some(prev) = self.conn.poll(ctx, &sock, false) {
            use conn::ConnState::*;
            match self.conn.state {
                Ready => {
                    self.set_status(Kind::Ok, "Connected to the game");
                    if self.settings.autoexec_enabled && !self.autoexec_done {
                        self.run_autoexec();
                    }
                }
                Unsupported => self.notify(Kind::Err, "Rakione does not support this Roblox version, so it is off"),
                Missing | Refused if prev == Ready => {
                    self.autoexec_done = false;
                    self.set_status(Kind::Warn, "Connection to the game lost");
                }
                _ => {}
            }
        }
        if crate::launch::take_failure() {
            self.notify(Kind::Err, "Nightcap stopped with an error. The console shows its last output");
        }
        if let Ok(version) = self.updated.try_recv() {
            self.notify(Kind::Ok, format!("Rakione {version} is installed. Restart Rakione to use it"));
        }
        self.handle_drops(ctx);
        if self.lib.needs_rescan(&self.settings, self.page == Page::Library) {
            self.lib.rescan(&self.settings);
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        use egui::DroppedFile as _;
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let dropped: Vec<PathBuf> = dropped.into_iter().filter(|p| !p.as_os_str().is_empty()).collect();
        if !dropped.is_empty() {
            self.import_paths(&dropped);
        }
    }

    pub(super) fn import_paths(&mut self, paths: &[PathBuf]) {
        let root = self.settings.scripts_path();
        match scripts::import(&root, "", paths) {
            Ok(0) => self.notify(Kind::Warn, "Nothing imported: only .lua, .luau and .txt files are accepted"),
            Ok(n) => {
                self.lib.mark_dirty();
                self.notify(Kind::Ok, format!("Imported {n} script{} into the library", if n == 1 { "" } else { "s" }));
            }
            Err(e) => self.notify(Kind::Err, format!("Import failed: {e}")),
        }
    }

    fn persist(&mut self, ctx: &egui::Context, force: bool) {
        let st = self.settings.serialize();
        if st != self.saved_settings && (force || !ctx.input(|i| i.pointer.any_down())) {
            match self.settings.save() {
                Ok(()) => self.saved_settings = st,
                Err(e) => {
                    self.saved_settings = st;
                    self.notify(Kind::Err, format!("Cannot save settings: {e}"));
                }
            }
        }
        self.lib.save_tags_if_dirty();
        if !force && self.last_session_save.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_session_save = Instant::now();
        let (size, pos) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.inner_rect.map(|r| [r.width(), r.height()]), vp.outer_rect.map(|r| [r.min.x, r.min.y]))
        });
        let old = Session::parse(&self.saved_session);
        let session = Session {
            tabs: self
                .tabs
                .iter()
                .map(|t| TabData {
                    title: t.title.clone(),
                    path: t.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    source: t.source.clone(),
                })
                .collect(),
            active: self.active,
            pinned: self.tabs.iter().enumerate().filter(|(_, t)| t.pinned).map(|(i, _)| i).collect(),
            favourites: self.lib.favourites.clone(),
            recent: self.lib.recent.clone(),
            page: self.page.key().to_string(),
            window_size: size.or(old.window_size),
            window_pos: pos.or(old.window_pos),
        };
        let text = session.serialize();
        if text != self.saved_session {
            match session.save() {
                Ok(()) => {}
                Err(e) => self.set_status(Kind::Err, format!("Cannot save session: {e}")),
            }
            self.saved_session = text;
        }
    }
}

impl eframe::App for ModernApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let look = Self::look_of(&self.settings);
        if look != self.look {
            self.look = look;
            let s = &self.settings;
            theme::apply(&ctx, s.accent_color(), s.ui_font_size, s.compact, s.ui_scale);
        }
        self.pump(&ctx);
        self.handle_shortcuts(&ctx);

        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(72.0)
            .frame(egui::Frame::new().fill(PANEL))
            .show(ui, |ui| self.nav(ui));
        egui::Panel::bottom("status")
            .resizable(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::top("header")
            .resizable(false)
            .exact_size(52.0)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(18, 0)))
            .show(ui, |ui| self.header_bar(ui));
        self.nightcap_bar(ui);
        egui::CentralPanel::default().frame(widgets::page_frame()).show(ui, |ui| match self.page {
            Page::Home => self.home_page(ui),
            Page::Editor => self.editor_page(ui),
            Page::Library => self.library_page(ui),
            Page::Console => self.console_page(ui),
            Page::Settings => self.settings_page(ui),
        });

        self.overlays(&ctx);
        let closing = ctx.input(|i| i.viewport().close_requested());
        self.rpc_enabled.store(self.settings.discord_rpc, std::sync::atomic::Ordering::Relaxed);
        self.persist(&ctx, closing);
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
