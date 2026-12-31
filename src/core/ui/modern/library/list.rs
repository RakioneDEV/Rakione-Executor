// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(super) fn script_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let acc = theme::accent(ui);
        let rows: Vec<Row> = self.lib.rows().to_vec();
        if rows.is_empty() {
            let (title, hint) = if self.lib.script_count() == 0 && !self.lib.filter.is_flat() {
                ("The library is empty".to_string(), format!("Create a script, import files, or drop them here. Folder: {}", self.lib.root().display()))
            } else {
                ("Nothing matches".to_string(), "Change the search, view or tag filter.".to_string())
            };
            widgets::empty_state(ui, &title, &hint);
            return;
        }
        let flat = self.lib.filter.is_flat();
        let selected: HashSet<PathBuf> = self.lib.selected.iter().cloned().collect();
        let autoexec: HashSet<String> = self.settings.autoexec.iter().cloned().collect();
        let mut clicked_file: Option<(usize, usize)> = None;
        let mut open_file: Option<PathBuf> = None;
        let mut toggle_dir: Option<String> = None;
        let mut fav: Option<PathBuf> = None;
        let mut ctx_act: Option<(Vec<PathBuf>, u8)> = None;
        let mut dir_act: Option<(String, u8)> = None;
        let rows_len = rows.len();
        egui::ScrollArea::vertical().id_salt("lib_list").auto_shrink([false, false]).show_rows(ui, ROW_H, rows_len, |ui, range| {
            for ri in range {
                let width = ui.available_width();
                match &rows[ri] {
                    Row::Dir { rel, depth, open, count } => {
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, ROW_H), egui::Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, theme::radius(8), theme::RAISED);
                        }
                        let x = rect.left() + 6.0 + *depth as f32 * 16.0;
                        let chev = if *open { Icon::ChevronDown } else { Icon::ChevronRight };
                        icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(x + 7.0, rect.center().y), egui::vec2(12.0, 12.0)), chev, DIM);
                        icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(x + 26.0, rect.center().y), egui::vec2(14.0, 14.0)), Icon::Folder, acc.base);
                        let name = rel.rsplit('/').next().unwrap_or(rel);
                        ui.painter().text(
                            egui::pos2(x + 40.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("{name}  ({count})"),
                            egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body)),
                            TEXT,
                        );
                        if resp.clicked() {
                            toggle_dir = Some(rel.clone());
                        }
                        resp.context_menu(|ui| {
                            for (n, label) in [(0u8, "New script here"), (1, "New folder here"), (2, "Rename"), (3, "Move"), (4, "Delete")] {
                                if ui.button(label).clicked() {
                                    dir_act = Some((rel.clone(), n));
                                    ui.close();
                                }
                            }
                        });
                    }
                    Row::File { idx, depth } => {
                        let e = &self.lib.scan.files[*idx];
                        let is_sel = selected.contains(&e.path);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, ROW_H), egui::Sense::click());
                        if is_sel {
                            ui.painter().rect_filled(rect, theme::radius(8), acc.muted);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, theme::radius(8), theme::RAISED);
                        }
                        let x = rect.left() + 6.0 + *depth as f32 * 16.0;
                        let is_fav = self.lib.is_fav(&e.path);
                        let star = egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), egui::vec2(16.0, 16.0));
                        let sr = ui.interact(star, egui::Id::new(("lib_star", *idx)), egui::Sense::click());
                        icons::paint(
                            ui.painter(),
                            star.shrink(2.0),
                            Icon::Star,
                            if is_fav { theme::WARN } else if sr.hovered() { TEXT } else { DIM.gamma_multiply(0.6) },
                        );
                        if sr.clicked() {
                            fav = Some(e.path.clone());
                        }
                        let font = egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body));
                        let mut tx = x + 24.0;
                        let shown = if flat { e.rel.clone() } else { e.name().to_string() };
                        let g = ui.painter().layout_no_wrap(shown, font.clone(), if is_sel { acc.hover } else { TEXT });
                        let name_w = g.size().x;
                        ui.painter().with_clip_rect(rect).galley(egui::pos2(tx, rect.center().y - g.size().y / 2.0), g, TEXT);
                        tx += name_w + 10.0;
                        if autoexec.contains(&*e.path.to_string_lossy()) {
                            ui.painter().text(egui::pos2(tx, rect.center().y), egui::Align2::LEFT_CENTER, "auto", egui::FontId::proportional(10.5), acc.base);
                            tx += 32.0;
                        }
                        for t in self.lib.tags.get(&e.path).iter().take(3) {
                            let g = ui.painter().layout_no_wrap(t.clone(), egui::FontId::proportional(10.5), DIM);
                            if tx + g.size().x + 12.0 < rect.right() - 150.0 {
                                let r = egui::Rect::from_min_size(egui::pos2(tx, rect.center().y - 8.0), egui::vec2(g.size().x + 10.0, 16.0));
                                ui.painter().rect_stroke(r, theme::radius(8), egui::Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
                                ui.painter().galley(r.min + egui::vec2(5.0, 1.5), g, DIM);
                                tx += r.width() + 4.0;
                            }
                        }
                        let meta = format!("{}   {}", human_size(e.size), age(e.modified));
                        ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, meta, egui::FontId::proportional(11.0), DIM);
                        if resp.clicked() && !sr.hovered() {
                            clicked_file = Some((ri, *idx));
                        }
                        if resp.double_clicked() {
                            open_file = Some(e.path.clone());
                        }
                        let target = if is_sel && selected.len() > 1 { self.lib.selected.clone() } else { vec![e.path.clone()] };
                        resp.context_menu(|ui| {
                            let single = target.len() == 1;
                            let items: &[(u8, &str)] = &[
                                (0, "Execute"),
                                (1, "Open in editor"),
                                (2, "Favourite"),
                                (3, "Auto-execute on connect"),
                                (4, "Tags"),
                                (5, "Duplicate"),
                                (6, "Rename"),
                                (7, "Move"),
                                (8, "Delete"),
                            ];
                            for (n, label) in items {
                                if !single && matches!(n, 1 | 5 | 6) {
                                    continue;
                                }
                                if ui.button(*label).clicked() {
                                    ctx_act = Some((target.clone(), *n));
                                    ui.close();
                                }
                            }
                        });
                    }
                }
            }
        });
        if let Some((ri, idx)) = clicked_file {
            self.lib.rows = rows.clone();
            self.lib_select(ctx, ri, idx, rows_len);
        }
        if let Some(rel) = toggle_dir {
            if !self.lib.open.remove(&rel) {
                self.lib.open.insert(rel.clone());
            }
            self.lib.cur_dir = rel;
        }
        if let Some(p) = fav {
            self.lib_toggle_fav(&[p]);
        }
        if let Some(p) = open_file {
            self.open_path(p);
        }
        if let Some((paths, n)) = ctx_act {
            self.lib_context_action(&paths, n);
        }
        if let Some((rel, n)) = dir_act {
            let abs = self.lib.root().join(&rel);
            match n {
                0 => self.lib.prompt = Some(Prompt::NewScript(format!("{rel}/"))),
                1 => self.lib.prompt = Some(Prompt::NewFolder(format!("{rel}/"))),
                2 => {
                    let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                    self.lib.prompt = Some(Prompt::Rename(abs, name));
                }
                3 => self.lib.prompt = Some(Prompt::Move(vec![abs], String::new())),
                _ => self.lib.prompt = Some(Prompt::Delete(vec![abs])),
            }
            self.lib.prompt_focus = true;
        }
    }

    fn lib_context_action(&mut self, paths: &[PathBuf], n: u8) {
        let first = paths[0].clone();
        match n {
            0 => self.lib_run(paths),
            1 => self.open_path(first),
            2 => self.lib_toggle_fav(paths),
            3 => self.lib_toggle_autoexec(paths),
            4 => {
                let cur = if paths.len() == 1 { self.lib.tags.get(&first).join(", ") } else { String::new() };
                self.lib.prompt = Some(Prompt::Tags(paths.to_vec(), cur));
                self.lib.prompt_focus = true;
            }
            5 => self.lib_duplicate(&first),
            6 => {
                let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.lib.prompt = Some(Prompt::Rename(first, name));
                self.lib.prompt_focus = true;
            }
            7 => {
                self.lib.prompt = Some(Prompt::Move(paths.to_vec(), String::new()));
                self.lib.prompt_focus = true;
            }
            _ => self.lib.prompt = Some(Prompt::Delete(paths.to_vec())),
        }
    }
}
