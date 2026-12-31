// SPDX-License-Identifier: AGPL-3.0-or-later
use super::console;
use super::icons::{self, Icon};
use super::theme::{self, BORDER, DIM, EDITOR_BG, ERR, PANEL, TEXT};
use super::widgets::{self, Style};
use super::{ModernApp, Page, RunState};
use crate::shared::Kind;
use eframe::egui;
use std::path::{Path, PathBuf};

enum Pick {
    RunFile(PathBuf),
    OpenFile(PathBuf),
    RunAgain(usize),
    Reopen(usize),
}

impl ModernApp {
    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) {
        let tail = if ui.available_height() < 430.0 { 96.0 } else { 164.0 };
        egui::Panel::bottom("home_tail")
            .resizable(false)
            .exact_size(tail)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { top: 10, ..Default::default() }))
            .show(ui, |ui| self.home_console(ui));
        egui::Panel::right("home_side")
            .resizable(false)
            .exact_size(280.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 10, ..Default::default() }))
            .show(ui, |ui| self.home_side(ui));
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.home_quick(ui));
    }

    fn home_quick(&mut self, ui: &mut egui::Ui) {
        self.tab_strip(ui);
        ui.add_space(8.0);
        egui::Panel::bottom("home_actions")
            .resizable(false)
            .exact_size(44.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { top: 8, ..Default::default() }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if widgets::big_button(ui, Icon::Play, "Execute").clicked() {
                        self.execute_active();
                    }
                    if self.settings.exec_shortcut {
                        ui.label(egui::RichText::new("Ctrl+Enter").monospace().size(11.0).color(DIM));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::button(ui, Some(Icon::Editor), "Open in editor", Style::Normal).clicked() {
                            self.page = Page::Editor;
                            self.ed.focus_editor = true;
                        }
                        if widgets::button(ui, Some(Icon::File), "Run file", Style::Normal).on_hover_text("Execute a file from disk without opening it").clicked() {
                            self.execute_file_from_disk();
                        }
                    });
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.code_area(ui));
    }

    fn home_side(&mut self, ui: &mut egui::Ui) {
        let favourites: Vec<(PathBuf, String, String)> = self
            .lib
            .favourites
            .iter()
            .filter_map(|f| self.lib.entry_of(Path::new(f)))
            .map(|e| {
                let dir = if e.dir().is_empty() { "library" } else { e.dir() };
                (e.path.clone(), e.name().to_string(), dir.to_string())
            })
            .collect();
        let mut pick = None;
        egui::Frame::new()
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .inner_margin(egui::Margin::symmetric(8, 10))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let list = (ui.available_height() - 36.0).max(0.0);
                egui::ScrollArea::vertical().id_salt("home_side_list").max_height(list).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    section(ui, "Favourites");
                    if favourites.is_empty() {
                        hint(ui, "Star a script in the Library.");
                    }
                    for (i, (path, name, dir)) in favourites.iter().enumerate() {
                        let resp = quick_row(ui, ("home_fav", i), name, dir, DIM);
                        if resp.clicked() {
                            pick = Some(Pick::RunFile(path.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open in tab").clicked() {
                                pick = Some(Pick::OpenFile(path.clone()));
                                ui.close();
                            }
                            if ui.button("Run again").clicked() {
                                pick = Some(Pick::RunFile(path.clone()));
                                ui.close();
                            }
                        });
                    }
                    ui.add_space(8.0);
                    section(ui, "Recent runs");
                    if self.history.is_empty() {
                        hint(ui, "Nothing run yet this session.");
                    }
                    for (i, r) in self.history.iter().enumerate().rev() {
                        let (meta, color) = match &r.state {
                            RunState::Pending => ("sending", DIM),
                            RunState::Sent => (r.time.as_str(), DIM),
                            RunState::Failed(_) => ("failed", ERR),
                        };
                        let mut resp = quick_row(ui, ("home_run", r.id), &r.title, meta, color);
                        if let RunState::Failed(e) = &r.state {
                            resp = resp.on_hover_text(e);
                        }
                        if resp.clicked() {
                            pick = Some(Pick::RunAgain(i));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open in tab").clicked() {
                                pick = Some(Pick::Reopen(i));
                                ui.close();
                            }
                            if ui.button("Run again").clicked() {
                                pick = Some(Pick::RunAgain(i));
                                ui.close();
                            }
                        });
                    }
                });
                ui.horizontal(|ui| {
                    if widgets::button(ui, Some(Icon::Library), "Library", Style::Ghost).clicked() {
                        self.page = Page::Library;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("right-click for more").small().color(DIM));
                    });
                });
            });
        match pick {
            Some(Pick::RunFile(p)) => self.run_path(&p),
            Some(Pick::OpenFile(p)) => self.open_path(p),
            Some(Pick::RunAgain(i)) => self.rerun(i),
            Some(Pick::Reopen(i)) => self.reopen_run(i),
            None => {}
        }
    }

    fn home_console(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Console").small().color(DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button(ui, Some(Icon::Console), "Open console", Style::Ghost).clicked() {
                    self.page = Page::Console;
                }
            });
        });
        egui::Frame::new()
            .fill(EDITOR_BG)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .inner_margin(egui::Margin::symmetric(0, 4))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if let Some(line) = console::tail_view(ui, &self.model, 12.0) {
                    ui.ctx().copy_text(line);
                    self.set_status(Kind::Ok, "Line copied");
                }
            });
    }

    fn reopen_run(&mut self, i: usize) {
        let Some(r) = self.history.get(i) else { return };
        match r.source.clone() {
            Some(src) => {
                let title = format!("{} (run {})", r.title, r.time);
                self.open_tab(title, None, src);
                self.page = Page::Editor;
            }
            None => self.notify(Kind::Warn, "The source of this run was too large to keep"),
        }
    }

    fn rerun(&mut self, i: usize) {
        let Some(r) = self.history.get(i) else { return };
        match r.source.clone() {
            Some(src) => {
                let title = r.title.clone();
                self.execute_source(&src, &title);
            }
            None => self.notify(Kind::Warn, "The source of this run was too large to keep"),
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(title).font(theme::head(12.0)).color(TEXT));
    });
    ui.add_space(4.0);
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(text).small().color(DIM));
    });
}

fn quick_row(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, name: &str, meta: &str, meta_color: egui::Color32) -> egui::Response {
    let acc = theme::accent(ui);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::hover());
    let resp = ui.interact(rect, ui.id().with(salt), egui::Sense::click());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if resp.hovered() {
        p.rect_filled(rect, theme::radius(8), theme::RAISED);
    }
    let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), egui::Vec2::splat(12.0));
    icons::paint(&p, icon, Icon::Play, acc.base);
    let note = p.text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        meta,
        egui::FontId::proportional(11.0),
        meta_color,
    );
    let room = egui::Rect::from_min_max(rect.min, egui::pos2(note.left() - 8.0, rect.bottom()));
    p.with_clip_rect(room.intersect(p.clip_rect())).text(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body) * 0.92),
        TEXT,
    );
    resp
}
