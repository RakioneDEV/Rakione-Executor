// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

fn names(paths: &[PathBuf]) -> String {
    match paths {
        [one] => one.file_name().map_or_else(|| "item".into(), |n| n.to_string_lossy().into_owned()),
        many => format!("{} items", many.len()),
    }
}

impl ModernApp {
    pub(in crate::modern) fn library_dialogs(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.lib.prompt.take() else { return };
        let mut keep = true;
        let mut commit = false;
        let focus = std::mem::take(&mut self.lib.prompt_focus);
        let mut prompt = prompt;
        let (title, hint): (&str, &str) = match &prompt {
            Prompt::NewScript(_) => ("New script", "folder/name (the .luau extension is added)"),
            Prompt::NewFolder(_) => ("New folder", "folder/subfolder"),
            Prompt::Rename(..) => ("Rename", "New name"),
            Prompt::Move(..) => ("Move to folder", "Folder relative to the library root; empty for the root"),
            Prompt::Tags(..) => ("Tags", "Comma separated tags"),
            Prompt::Delete(_) => ("Delete", ""),
        };

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("lib_dialog_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(165));
                if resp.clicked() {
                    keep = false;
                }
            });

        egui::Area::new(egui::Id::unique("lib_dialog_card"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .corner_radius(theme::radius(12))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width((screen.width() - 48.0).clamp(300.0, 400.0));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(title).font(theme::head(16.0)).color(TEXT));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icons::button(ui, Icon::Close, "Cancel").clicked() {
                                    keep = false;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        match &mut prompt {
                            Prompt::Delete(paths) => {
                                ui.label(egui::RichText::new(format!("Delete {}?", names(paths))).color(TEXT).strong());
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("This removes the files from disk. It cannot be undone.").color(DIM));
                                ui.add_space(14.0);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::button(ui, Some(Icon::Trash), "Delete", Style::Danger).clicked() {
                                        commit = true;
                                    }
                                    if widgets::normal(ui, "Cancel").clicked() {
                                        keep = false;
                                    }
                                });
                            }
                            Prompt::NewScript(s) | Prompt::NewFolder(s) | Prompt::Rename(_, s) | Prompt::Move(_, s) | Prompt::Tags(_, s) => {
                                let r = ui.add(
                                    egui::TextEdit::singleline(s)
                                        .hint_text(hint)
                                        .desired_width(f32::INFINITY)
                                        .margin(egui::Margin::symmetric(10, 7)),
                                );
                                if focus {
                                    r.request_focus();
                                }
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(hint).small().color(DIM));
                                ui.add_space(14.0);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::primary(ui, "OK").clicked() || enter {
                                        commit = true;
                                    }
                                    if widgets::normal(ui, "Cancel").clicked() {
                                        keep = false;
                                    }
                                });
                            }
                        }
                    });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep = false;
            commit = false;
        }
        if commit {
            match prompt {
                Prompt::NewScript(s) => self.lib_create_script(&s),
                Prompt::NewFolder(s) => self.lib_create_folder(&s),
                Prompt::Rename(p, s) => self.lib_rename(&p, &s),
                Prompt::Move(p, s) => self.lib_move(&p, &s),
                Prompt::Tags(p, s) => {
                    let tags = normalize_tags(&s);
                    for path in &p {
                        self.lib.tags.set(path, tags.clone());
                    }
                    self.lib.tags_dirty = true;
                }
                Prompt::Delete(p) => self.lib_delete(&p),
            }
        } else if keep {
            self.lib.prompt = Some(prompt);
        }
    }
}
