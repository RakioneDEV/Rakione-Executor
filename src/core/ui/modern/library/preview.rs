// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(super) fn preview_pane(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.lib.selected.first().cloned().filter(|_| self.lib.selected.len() == 1) else {
            let hint = if self.lib.selected.len() > 1 { "Several scripts selected. Use the actions above." } else { "Select a script to preview it." };
            widgets::empty_state(ui, "No preview", hint);
            return;
        };
        let Some(entry) = self.lib.entry_of(&path).cloned() else {
            widgets::empty_state(ui, "Script not found", "It may have been moved or deleted.");
            return;
        };
        if self.lib.preview.as_ref().map_or(true, |(q, _)| *q != path) {
            let text = scripts::preview(&path, PREVIEW_LINES).unwrap_or_else(|e| format!("-- cannot read file: {e}"));
            self.lib.preview = Some((path.clone(), text));
        }
        let acc = theme::accent(ui);
        ui.label(egui::RichText::new(entry.name()).font(theme::head(15.0)).color(TEXT));
        ui.label(egui::RichText::new(entry.dir()).small().color(DIM));
        ui.label(egui::RichText::new(format!("{}  |  modified {}", human_size(entry.size), age(entry.modified))).small().color(DIM));
        ui.add_space(6.0);
        let is_fav = self.lib.is_fav(&path);
        let is_auto = self.settings.autoexec.iter().any(|x| Path::new(x) == path);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, Some(Icon::Play), "Execute", Style::Primary).clicked() {
                self.lib_run(&[path.clone()]);
            }
            if widgets::normal(ui, "Open in editor").clicked() {
                self.open_path(path.clone());
            }
            if widgets::chip(ui, "Favourite", is_fav).clicked() {
                self.lib_toggle_fav(&[path.clone()]);
            }
            if widgets::chip(ui, "Auto-exec", is_auto).on_hover_text("Send once when the game connects").clicked() {
                self.lib_toggle_autoexec(&[path.clone()]);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let tags = self.lib.tags.get(&path).to_vec();
            for t in &tags {
                widgets::badge(ui, t, acc.base);
            }
            if widgets::button(ui, None, if tags.is_empty() { "Add tags" } else { "Edit tags" }, Style::Ghost).clicked() {
                self.lib.prompt = Some(Prompt::Tags(vec![path.clone()], tags.join(", ")));
                self.lib.prompt_focus = true;
            }
        });
        ui.add_space(4.0);
        let text = self.lib.preview.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
        egui::Frame::new()
            .fill(theme::EDITOR_BG)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::both().id_salt("lib_preview_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    if text.is_empty() {
                        ui.label(egui::RichText::new("(empty file)").color(DIM));
                    } else {
                        let font = egui::FontId::monospace(self.settings.editor_font_size - 1.0);
                        ui.add(egui::Label::new(syntax::highlight(&text, &font, acc.base)).wrap_mode(egui::TextWrapMode::Extend));
                    }
                });
            });
    }
}
