// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(in crate::modern) fn editor_page(&mut self, ui: &mut egui::Ui) {
        self.tab_strip(ui);
        ui.add_space(6.0);
        self.toolbar(ui);
        self.find_bar(ui);
        self.goto_bar(ui);
        ui.add_space(6.0);
        if self.settings.editor_console {
            let max = (ui.available_height() - 80.0).clamp(90.0, 600.0);
            let strip = egui::Panel::bottom("editor_console")
                .resizable(false)
                .exact_size(self.settings.console_height.clamp(90.0, max))
                .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { top: 6, ..Default::default() }))
                .show(ui, |ui| self.console_strip(ui));
            let rect = strip.response.rect;
            let grip = console_grip(ui, rect);
            if grip.dragged()
                && let Some(pointer) = grip.interact_pointer_pos()
            {
                self.settings.console_height = (rect.bottom() - pointer.y).clamp(90.0, max).round();
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.code_area(ui));
    }

    fn console_strip(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Console").small().color(DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, "Hide console strip").clicked() {
                    self.settings.editor_console = false;
                }
                if icons::button(ui, Icon::Clear, "Clear console").clicked() {
                    self.clear_console();
                }
                let width = (ui.available_width() - 16.0).clamp(60.0, 180.0);
                widgets::search_field(ui, &mut self.console.filter, "Search console", width);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let summary = egui::RichText::new(self.console_summary()).small().color(DIM);
                    ui.add(egui::Label::new(summary).truncate());
                });
            });
        });
        egui::Frame::new()
            .fill(EDITOR_BG)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.console_lines(ui, "console_strip");
            });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let card = egui::Frame::new()
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .inner_margin(egui::Margin::symmetric(8, 6));
        card.show(ui, |ui| self.toolbar_buttons(ui));
    }

    fn toolbar_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.set_width(ui.available_width());
            let ctx = ui.ctx().clone();
            if widgets::button(ui, Some(Icon::Play), "Execute", Style::Primary).on_hover_text("Ctrl+Enter").clicked() {
                self.execute_active();
            }
            if widgets::button(ui, None, "Selection", Style::Normal).on_hover_text("Ctrl+Shift+Enter").clicked() {
                self.execute_selection(&ctx);
            }
            if widgets::button(ui, Some(Icon::Close), "Stop", Style::Normal).on_hover_text("Stop the scripts sent so far and clear their drawings").clicked() {
                self.stop_scripts();
            }
            if widgets::button(ui, Some(Icon::File), "Run file", Style::Normal).on_hover_text("Execute a file from disk without opening it").clicked() {
                self.execute_file_from_disk();
            }
            ui.separator();
            if icons::button(ui, Icon::Save, "Save (Ctrl+S)").clicked() {
                self.save_active(false);
            }
            if icons::button(ui, Icon::Folder, "Open file (Ctrl+O)").clicked() {
                self.open_file_dialog();
            }
            ui.separator();
            let open = self.ed.find.open;
            if icons::toggle(ui, Icon::Search, open, "Find and replace (Ctrl+F, Ctrl+H)").clicked() {
                if open {
                    self.ed.find.open = false;
                } else {
                    self.open_find(&ctx, false);
                }
            }
            if icons::toggle(ui, Icon::Wrap, self.settings.word_wrap, "Word wrap (Alt+Z)").clicked() {
                self.settings.word_wrap = !self.settings.word_wrap;
            }
            if icons::toggle(ui, Icon::Console, self.settings.editor_console, "Console strip").clicked() {
                self.settings.editor_console = !self.settings.editor_console;
            }
            ui.separator();
            if widgets::button(ui, None, "-", Style::Ghost).on_hover_text("Smaller font (Ctrl+-)").clicked() {
                self.zoom_editor(1.0 / 1.1);
            }
            ui.label(egui::RichText::new(format!("{:.0}", self.settings.editor_font_size)).color(DIM));
            if widgets::button(ui, None, "+", Style::Ghost).on_hover_text("Larger font (Ctrl+=)").clicked() {
                self.zoom_editor(1.1);
            }
        });
    }

    fn find_bar(&mut self, ui: &mut egui::Ui) {
        if !self.ed.find.open {
            return;
        }
        let ctx = ui.ctx().clone();
        let text = self.tabs[self.active].source.clone();
        self.ed.find.refresh(&text);
        let qid = egui::Id::new("find_query");
        let mut step: Option<bool> = None;
        let mut close = false;
        let mut do_replace = false;
        let mut do_all = false;
        egui::Frame::new()
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.ed.find.query)
                            .id(qid)
                            .hint_text("Find")
                            .desired_width(220.0)
                            .margin(egui::Margin::symmetric(8, 4)),
                    );
                    if self.ed.find.focus {
                        r.request_focus();
                        self.ed.find.focus = false;
                    }
                    if r.changed() {
                        self.ed.find.current = None;
                        let t = &self.tabs[self.active].source;
                        let ms = find::matches(t, &self.ed.find.query, self.ed.find.case_sensitive);
                        let caret = caret_range(&ctx, editor_id(self.tabs[self.active].id)).map_or(0, |(a, b)| a.min(b));
                        if let Some(i) = find::next(&ms, caret) {
                            let m = ms[i].clone();
                            self.ed.find.current = Some(i);
                            self.select_range(&ctx, m.start, m.end);
                        }
                    }
                    if r.has_focus() {
                        let (enter, shift) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                        if enter {
                            step = Some(!shift);
                            r.request_focus();
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                    }
                    if widgets::chip(ui, "Aa", self.ed.find.case_sensitive).on_hover_text("Match case").clicked() {
                        self.ed.find.case_sensitive = !self.ed.find.case_sensitive;
                    }
                    ui.label(egui::RichText::new(self.ed.find.summary()).small().color(DIM));
                    if widgets::button(ui, None, "Prev", Style::Normal).on_hover_text("Shift+F3").clicked() {
                        step = Some(false);
                    }
                    if widgets::button(ui, None, "Next", Style::Normal).on_hover_text("F3").clicked() {
                        step = Some(true);
                    }
                    let mode = self.ed.find.replace_mode;
                    if widgets::chip(ui, "Replace", mode).clicked() {
                        self.ed.find.replace_mode = !mode;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button(ui, Icon::Close, "Close (Esc)").clicked() {
                            close = true;
                        }
                    });
                });
                if self.ed.find.replace_mode {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ed.find.replace)
                                .id(egui::Id::new("replace_text"))
                                .hint_text("Replace with")
                                .desired_width(220.0)
                                .margin(egui::Margin::symmetric(8, 4)),
                        );
                        if widgets::normal(ui, "Replace").clicked() {
                            do_replace = true;
                        }
                        if widgets::normal(ui, "Replace all").clicked() {
                            do_all = true;
                        }
                    });
                }
            });
        if let Some(fwd) = step {
            self.find_step(&ctx, fwd);
        }
        if do_replace {
            self.replace_current(&ctx);
        }
        if do_all {
            self.replace_everything(&ctx);
        }
        if close {
            self.ed.find.open = false;
            self.ed.focus_editor = true;
        }
    }

    fn goto_bar(&mut self, ui: &mut egui::Ui) {
        let Some(mut text) = self.ed.goto.take() else { return };
        let ctx = ui.ctx().clone();
        let total = self.tabs[self.active].source.split('\n').count();
        let mut keep = true;
        let mut go: Option<usize> = None;
        egui::Frame::new()
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(egui::Id::new("goto_line"))
                            .hint_text(format!("Line 1-{total}"))
                            .desired_width(120.0)
                            .margin(egui::Margin::symmetric(8, 4)),
                    );
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    text.retain(|c| c.is_ascii_digit());
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if (enter || widgets::normal(ui, "Go").clicked()) && !text.is_empty() {
                        go = Some(text.parse::<usize>().unwrap_or(1).clamp(1, total));
                    }
                    if ui.input(|i| i.key_pressed(Key::Escape)) || icons::button(ui, Icon::Close, "Close").clicked() {
                        keep = false;
                    }
                });
            });
        if let Some(l) = go {
            self.goto_line(&ctx, l);
            keep = false;
        }
        if keep {
            self.ed.goto = Some(text);
        }
    }
}
