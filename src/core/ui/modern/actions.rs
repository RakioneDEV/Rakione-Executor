// SPDX-License-Identifier: AGPL-3.0-or-later
use super::editor::Cmd;
use super::theme::{self, DIM, TEXT};
use super::widgets::{self, Style};
use super::{ModernApp, Page};
use crate::shared::Kind;
use eframe::egui::{self, Key, Modifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Execute,
    ExecuteSelection,
    ExecuteFile,
    NewTab,
    CloseTab,
    ReopenTab,
    Save,
    SaveAs,
    OpenFile,
    Find,
    Replace,
    FindNext,
    FindPrev,
    GotoLine,
    ToggleComment,
    DuplicateLine,
    Complete,
    ToggleWrap,
    ToggleLineNumbers,
    ToggleEditorConsole,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    PinTab,
    NextTab,
    PrevTab,
    GoHome,
    GoEditor,
    GoLibrary,
    GoConsole,
    GoSettings,
    ReloadLibrary,
    ImportScripts,
    OpenScriptsFolder,
    OpenConfigFolder,
    ClearConsole,
    PauseConsole,
    CopyConsole,
    SaveConsole,
    LaunchNightcap,
    Recheck,
    Help,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::Execute,
        Action::ExecuteSelection,
        Action::ExecuteFile,
        Action::NewTab,
        Action::CloseTab,
        Action::ReopenTab,
        Action::Save,
        Action::SaveAs,
        Action::OpenFile,
        Action::Find,
        Action::Replace,
        Action::FindNext,
        Action::FindPrev,
        Action::GotoLine,
        Action::ToggleComment,
        Action::DuplicateLine,
        Action::Complete,
        Action::ToggleWrap,
        Action::ToggleLineNumbers,
        Action::ToggleEditorConsole,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ZoomReset,
        Action::PinTab,
        Action::NextTab,
        Action::PrevTab,
        Action::GoHome,
        Action::GoEditor,
        Action::GoLibrary,
        Action::GoConsole,
        Action::GoSettings,
        Action::ReloadLibrary,
        Action::ImportScripts,
        Action::OpenScriptsFolder,
        Action::OpenConfigFolder,
        Action::ClearConsole,
        Action::PauseConsole,
        Action::CopyConsole,
        Action::SaveConsole,
        Action::LaunchNightcap,
        Action::Recheck,
        Action::Help,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::Execute => "Execute script",
            Action::ExecuteSelection => "Execute selection",
            Action::ExecuteFile => "Execute file from disk",
            Action::NewTab => "New tab",
            Action::CloseTab => "Close tab",
            Action::ReopenTab => "Reopen closed tab",
            Action::Save => "Save",
            Action::SaveAs => "Save as",
            Action::OpenFile => "Open file in editor",
            Action::Find => "Find",
            Action::Replace => "Find and replace",
            Action::FindNext => "Find next",
            Action::FindPrev => "Find previous",
            Action::GotoLine => "Go to line",
            Action::ToggleComment => "Toggle comment",
            Action::DuplicateLine => "Duplicate line",
            Action::Complete => "Show completions",
            Action::ToggleWrap => "Toggle word wrap",
            Action::ToggleLineNumbers => "Toggle line numbers",
            Action::ToggleEditorConsole => "Toggle console strip",
            Action::ZoomIn => "Increase editor font size",
            Action::ZoomOut => "Decrease editor font size",
            Action::ZoomReset => "Reset editor font size",
            Action::PinTab => "Pin or unpin tab",
            Action::NextTab => "Next tab",
            Action::PrevTab => "Previous tab",
            Action::GoHome => "Go to Home",
            Action::GoEditor => "Go to Editor",
            Action::GoLibrary => "Go to Library",
            Action::GoConsole => "Go to Console",
            Action::GoSettings => "Go to Settings",
            Action::ReloadLibrary => "Reload script library",
            Action::ImportScripts => "Import scripts into library",
            Action::OpenScriptsFolder => "Open scripts folder",
            Action::OpenConfigFolder => "Open config folder",
            Action::ClearConsole => "Clear console",
            Action::PauseConsole => "Pause or resume console",
            Action::CopyConsole => "Copy console lines",
            Action::SaveConsole => "Save console to file",
            Action::LaunchNightcap => "Launch Nightcap",
            Action::Recheck => "Re-check connection",
            Action::Help => "Keyboard shortcuts",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Action::Execute => "Ctrl+Enter",
            Action::ExecuteSelection => "Ctrl+Shift+Enter",
            Action::ExecuteFile => "Ctrl+Shift+O",
            Action::NewTab => "Ctrl+N",
            Action::CloseTab => "Ctrl+W",
            Action::ReopenTab => "Ctrl+Shift+T",
            Action::Save => "Ctrl+S",
            Action::SaveAs => "Ctrl+Shift+S",
            Action::OpenFile => "Ctrl+O",
            Action::Find => "Ctrl+F",
            Action::Replace => "Ctrl+H",
            Action::FindNext => "F3",
            Action::FindPrev => "Shift+F3",
            Action::GotoLine => "Ctrl+G",
            Action::ToggleComment => "Ctrl+/",
            Action::DuplicateLine => "Ctrl+D",
            Action::Complete => "Ctrl+Space",
            Action::ToggleWrap => "Alt+Z",
            Action::ZoomIn => "Ctrl+=",
            Action::ZoomOut => "Ctrl+-",
            Action::ZoomReset => "Ctrl+0",
            Action::NextTab => "Ctrl+PageDown",
            Action::PrevTab => "Ctrl+PageUp",
            Action::GoHome => "Ctrl+1",
            Action::GoEditor => "Ctrl+2",
            Action::GoLibrary => "Ctrl+3",
            Action::GoConsole => "Ctrl+4",
            Action::GoSettings => "Ctrl+6",
            Action::Help => "F1",
            _ => "",
        }
    }
}

pub const EDITING_SHORTCUTS: &[(&str, &str)] = &[
    ("Tab / Shift+Tab", "Indent or outdent the selection"),
    ("Enter", "New line with auto-indent"),
    ("Ctrl+P", "Command palette (actions and scripts)"),
    ("Ctrl+Shift+P", "Command palette, actions only"),
    ("Ctrl+Wheel", "Zoom the editor font"),
    ("Middle-click tab", "Close the tab"),
    ("Double-click tab", "Rename the tab"),
    ("Esc", "Close find, go to line, palette or completions"),
];

impl ModernApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));

        if hit(ctrl, Key::P) {
            self.palette.toggle(String::new());
        }
        if hit(cs, Key::P) {
            self.palette.toggle(">".into());
        }
        if hit(Modifiers::NONE, Key::F1) {
            self.help_open = !self.help_open;
        }
        if self.palette.open || self.help_open {
            if hit(Modifiers::NONE, Key::Escape) {
                self.palette.open = false;
                self.help_open = false;
            }
            return;
        }
        let mut act: Vec<Action> = Vec::new();
        let mut push = |cond: bool, a: Action| {
            if cond {
                act.push(a);
            }
        };
        if self.settings.exec_shortcut {
            push(hit(cs, Key::Enter), Action::ExecuteSelection);
            push(hit(ctrl, Key::Enter), Action::Execute);
        }
        push(hit(cs, Key::O), Action::ExecuteFile);
        push(hit(ctrl, Key::O), Action::OpenFile);
        push(hit(cs, Key::S), Action::SaveAs);
        push(hit(ctrl, Key::S), Action::Save);
        push(hit(cs, Key::T), Action::ReopenTab);
        push(hit(ctrl, Key::N), Action::NewTab);
        push(hit(ctrl, Key::W), Action::CloseTab);
        push(hit(ctrl, Key::F), Action::Find);
        push(hit(ctrl, Key::H), Action::Replace);
        push(hit(ctrl, Key::G), Action::GotoLine);
        push(hit(Modifiers::SHIFT, Key::F3), Action::FindPrev);
        push(hit(Modifiers::NONE, Key::F3), Action::FindNext);
        push(hit(Modifiers::ALT, Key::Z), Action::ToggleWrap);
        push(hit(ctrl, Key::PageDown), Action::NextTab);
        push(hit(ctrl, Key::PageUp), Action::PrevTab);
        push(hit(ctrl, Key::Num1), Action::GoHome);
        push(hit(ctrl, Key::Num2), Action::GoEditor);
        push(hit(ctrl, Key::Num3), Action::GoLibrary);
        push(hit(ctrl, Key::Num4), Action::GoConsole);
        push(hit(ctrl, Key::Num6), Action::GoSettings);
        let editor_page = matches!(self.page, Page::Editor | Page::Home);
        if editor_page {
            push(hit(ctrl, Key::Slash), Action::ToggleComment);
            push(hit(ctrl, Key::D), Action::DuplicateLine);
            push(hit(ctrl, Key::Space), Action::Complete);
            push(hit(ctrl, Key::Equals) || hit(ctrl, Key::Plus), Action::ZoomIn);
            push(hit(ctrl, Key::Minus), Action::ZoomOut);
            push(hit(ctrl, Key::Num0), Action::ZoomReset);
        }
        for a in act {
            self.run_action(ctx, a);
        }
        if editor_page {
            let zoom = ctx.input(|i| i.zoom_delta());
            if (zoom - 1.0).abs() > 0.001 && self.ed.hovered {
                self.zoom_editor(zoom);
            }
        }
    }

    pub(super) fn run_action(&mut self, ctx: &egui::Context, a: Action) {
        let to_editor = |s: &mut Self| s.page = Page::Editor;
        let keep_home = |s: &mut Self| {
            if s.page != Page::Home {
                s.page = Page::Editor;
            }
        };
        match a {
            Action::Execute => {
                keep_home(self);
                self.execute_active();
            }
            Action::ExecuteSelection => {
                keep_home(self);
                self.execute_selection(ctx);
            }
            Action::ExecuteFile => self.execute_file_from_disk(),
            Action::NewTab => {
                keep_home(self);
                self.new_tab();
            }
            Action::CloseTab => {
                keep_home(self);
                self.request_close(self.active);
            }
            Action::ReopenTab => {
                keep_home(self);
                self.reopen_closed();
            }
            Action::Save => self.save_active(false),
            Action::SaveAs => self.save_active(true),
            Action::OpenFile => self.open_file_dialog(),
            Action::Find | Action::Replace => {
                to_editor(self);
                self.open_find(ctx, a == Action::Replace);
            }
            Action::FindNext => self.find_step(ctx, true),
            Action::FindPrev => self.find_step(ctx, false),
            Action::GotoLine => {
                to_editor(self);
                self.ed.goto = Some(String::new());
                self.ed.find.open = false;
            }
            Action::ToggleComment => self.queue_cmd(Cmd::ToggleComment),
            Action::DuplicateLine => self.queue_cmd(Cmd::Duplicate),
            Action::Complete => self.queue_cmd(Cmd::TriggerComplete),
            Action::ToggleWrap => self.settings.word_wrap = !self.settings.word_wrap,
            Action::ToggleLineNumbers => self.settings.line_numbers = !self.settings.line_numbers,
            Action::ToggleEditorConsole => self.settings.editor_console = !self.settings.editor_console,
            Action::ZoomIn => self.zoom_editor(1.1),
            Action::ZoomOut => self.zoom_editor(1.0 / 1.1),
            Action::ZoomReset => self.settings.editor_font_size = 14.0,
            Action::PinTab => self.toggle_pin(self.active),
            Action::NextTab => self.cycle_tab(true),
            Action::PrevTab => self.cycle_tab(false),
            Action::GoHome => self.page = Page::Home,
            Action::GoEditor => self.page = Page::Editor,
            Action::GoLibrary => self.page = Page::Library,
            Action::GoConsole => self.page = Page::Console,
            Action::GoSettings => self.page = Page::Settings,
            Action::ReloadLibrary => {
                self.lib.mark_dirty();
                self.notify(Kind::Info, "Library reloaded");
            }
            Action::ImportScripts => self.import_dialog(),
            Action::OpenScriptsFolder => {
                let dir = self.settings.scripts_path();
                let _ = std::fs::create_dir_all(&dir);
                self.open_folder(&dir);
            }
            Action::OpenConfigFolder => {
                let dir = crate::config::config_dir();
                let _ = std::fs::create_dir_all(&dir);
                self.open_folder(&dir);
            }
            Action::ClearConsole => self.clear_console(),
            Action::PauseConsole => {
                if self.console.paused {
                    self.console_resume();
                } else {
                    self.console.paused = true;
                }
            }
            Action::CopyConsole => self.copy_console(ctx),
            Action::SaveConsole => self.save_console(),
            Action::LaunchNightcap => match crate::launch::start(&self.settings) {
                Ok(()) => self.notify(Kind::Info, "Starting Nightcap with Rakione"),
                Err(e) => self.notify(Kind::Err, e),
            },
            Action::Recheck => {
                let sock = self.settings.sock();
                self.conn.poll(ctx, &sock, true);
                self.set_status(Kind::Info, "Re-checking the socket");
            }
            Action::Help => self.help_open = true,
        }
    }

    pub(super) fn open_folder(&mut self, dir: &std::path::Path) {
        if let Err(e) = std::process::Command::new("xdg-open").arg(dir).spawn() {
            self.notify(Kind::Err, format!("xdg-open failed: {e} (folder: {})", dir.display()));
        }
    }

    pub(super) fn import_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new().add_filter("Luau scripts", &["lua", "luau", "txt"]).pick_files() {
            self.import_paths(&files);
        }
    }

    pub(super) fn overlays(&mut self, ctx: &egui::Context) {
        self.palette_ui(ctx);
        self.help_ui(ctx);
        self.confirm_close_ui(ctx);
        self.library_dialogs(ctx);
        self.drop_hint(ctx);
        self.toasts.show(ctx);
    }

    fn drop_hint(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            return;
        }
        let acc = theme::Accent::from(self.settings.accent_color());
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop_hint")));
        painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(190));
        painter.rect_stroke(rect.shrink(12.0), theme::radius(8), egui::Stroke::new(2.0, acc.base), egui::StrokeKind::Inside);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop scripts to import them into the library",
            egui::FontId::proportional(18.0),
            TEXT,
        );
    }

    fn help_ui(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("help_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(165));
                if resp.clicked() {
                    open = false;
                }
            });
        egui::Area::new(egui::Id::unique("help_modal_card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .corner_radius(theme::radius(12))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width((screen.width() - 48.0).clamp(320.0, 560.0));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Keyboard shortcuts").font(theme::head(16.0)).color(TEXT));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if super::icons::button(ui, super::Icon::Close, "Close").clicked() {
                                    open = false;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        egui::ScrollArea::vertical().max_height((screen.height() - 140.0).max(200.0)).show(ui, |ui| {
                            shortcut_table(ui);
                        });
                    });
            });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.help_open = false;
        }
    }

    fn confirm_close_ui(&mut self, ctx: &egui::Context) {
        let Some(id) = self.ed.confirm_close else { return };
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
            self.ed.confirm_close = None;
            return;
        };
        let title = self.tabs[idx].title.clone();
        let mut choice: Option<u8> = None;
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("confirm_close_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(165));
                if resp.clicked() {
                    choice = Some(2);
                }
            });
        egui::Area::new(egui::Id::unique("confirm_close_card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .corner_radius(theme::radius(12))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width((screen.width() - 48.0).clamp(300.0, 420.0));
                        ui.label(egui::RichText::new("Close tab with unsaved changes?").font(theme::head(16.0)).color(TEXT));
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(format!("\"{title}\" has changes that are not saved to disk.")).color(DIM));
                        ui.add_space(14.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, None, "Save and close", Style::Primary).clicked() {
                                choice = Some(0);
                            }
                            if widgets::button(ui, None, "Discard", Style::Danger).clicked() {
                                choice = Some(1);
                            }
                            if widgets::normal(ui, "Cancel").clicked() {
                                choice = Some(2);
                            }
                        });
                    });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            choice = Some(2);
        }
        match choice {
            Some(0) => {
                self.active = idx;
                self.save_active(false);
                if !self.tabs[idx].dirty() {
                    self.close_tab_now(idx);
                }
                self.ed.confirm_close = None;
            }
            Some(1) => {
                self.close_tab_now(idx);
                self.ed.confirm_close = None;
            }
            Some(_) => self.ed.confirm_close = None,
            None => {}
        }
    }
}

pub fn shortcut_table(ui: &mut egui::Ui) {
    egui::Grid::new("shortcuts").num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
        for a in Action::ALL {
            let sc = a.shortcut();
            if sc.is_empty() {
                continue;
            }
            ui.label(egui::RichText::new(sc).monospace().color(theme::accent(ui).hover));
            ui.label(egui::RichText::new(a.label()).color(TEXT));
            ui.end_row();
        }
        for (k, d) in EDITING_SHORTCUTS {
            ui.label(egui::RichText::new(*k).monospace().color(theme::accent(ui).hover));
            ui.label(egui::RichText::new(*d).color(TEXT));
            ui.end_row();
        }
    });
}
