// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(super) fn tab_id(&self) -> u64 {
        self.tabs[self.active].id
    }

    pub(in crate::modern) fn new_tab(&mut self) {
        let used: Vec<&str> = self.tabs.iter().map(|t| t.title.as_str()).collect();
        let n = (1..).find(|n| !used.contains(&format!("Script {n}").as_str())).unwrap_or(1);
        self.push_tab(format!("Script {n}"), None, String::new());
    }

    fn push_tab(&mut self, title: String, path: Option<PathBuf>, source: String) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab { id, title, path, saved: source.clone(), source, pinned: false });
        self.active = self.tabs.len() - 1;
        self.ed.scroll_to_tab = true;
        self.ed.focus_editor = true;
    }

    pub(in crate::modern) fn open_tab(&mut self, title: String, path: Option<PathBuf>, source: String) {
        if let Some(p) = &path {
            if let Some(i) = self.tabs.iter().position(|t| t.path.as_ref() == Some(p)) {
                self.active = i;
                self.ed.scroll_to_tab = true;
                return;
            }
        }
        if self.tabs.len() == 1 && self.tabs[0].path.is_none() && self.tabs[0].source.trim().is_empty() && !self.tabs[0].dirty() {
            let id = self.tabs[0].id;
            self.tabs[0] = Tab { id, title, path, saved: source.clone(), source, pinned: false };
            self.active = 0;
            return;
        }
        self.push_tab(title, path, source);
    }

    pub(in crate::modern) fn open_path(&mut self, path: PathBuf) {
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > MAX_OPEN_BYTES => {
                self.notify(Kind::Err, format!("{} is larger than 8 MB", path.display()));
                return;
            }
            Err(e) => {
                self.notify(Kind::Err, format!("Open failed: {e}"));
                return;
            }
            _ => {}
        }
        match std::fs::read_to_string(&path) {
            Ok(src) => {
                let title = path.file_name().map_or_else(|| "Script".into(), |n| n.to_string_lossy().into_owned());
                self.lib.touch_recent(&path);
                self.open_tab(title, Some(path), src);
                self.page = Page::Editor;
            }
            Err(e) => self.notify(Kind::Err, format!("Open failed: {e}")),
        }
    }

    pub(in crate::modern) fn open_file_dialog(&mut self) {
        if let Some(p) = crate::shared::pick_open() {
            self.open_path(p);
        }
    }

    pub(in crate::modern) fn request_close(&mut self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        if t.pinned {
            self.notify(Kind::Info, "Unpin the tab before closing it");
        } else if t.dirty() {
            self.ed.confirm_close = Some(t.id);
        } else {
            self.close_tab_now(i);
        }
    }

    pub(in crate::modern) fn close_tab_now(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let t = self.tabs.remove(i);
        if !t.source.trim().is_empty() || t.path.is_some() {
            self.closed.push(ClosedTab { title: t.title, path: t.path, source: t.source });
            if self.closed.len() > CLOSED_CAP {
                self.closed.remove(0);
            }
        }
        if self.tabs.is_empty() {
            self.new_tab();
        } else if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.ed.ac = None;
        self.ed.scroll_to_tab = true;
    }

    pub(in crate::modern) fn reopen_closed(&mut self) {
        match self.closed.pop() {
            Some(c) => {
                let title = c.title.clone();
                self.push_tab(c.title, c.path, c.source);
                self.set_status(Kind::Info, format!("Reopened {title}"));
            }
            None => self.notify(Kind::Info, "No closed tabs to reopen"),
        }
    }

    pub(in crate::modern) fn toggle_pin(&mut self, i: usize) {
        let Some(t) = self.tabs.get_mut(i) else { return };
        t.pinned = !t.pinned;
        let active_id = self.tabs[self.active].id;
        self.tabs.sort_by_key(|t| !t.pinned);
        self.active = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(0);
        self.ed.scroll_to_tab = true;
    }

    pub(in crate::modern) fn cycle_tab(&mut self, forward: bool) {
        let n = self.tabs.len();
        self.active = if forward { (self.active + 1) % n } else { (self.active + n - 1) % n };
        self.ed.scroll_to_tab = true;
        self.ed.focus_editor = true;
        if self.page != Page::Home {
            self.page = Page::Editor;
        }
    }

    fn move_tab(&mut self, from: usize, to: usize) {
        let pinned = self.tabs.iter().filter(|t| t.pinned).count();
        let (lo, hi) = if self.tabs[from].pinned { (0, pinned.max(1) - 1) } else { (pinned, self.tabs.len() - 1) };
        let to = to.clamp(lo, hi.max(lo));
        if from == to {
            return;
        }
        let active_id = self.tabs[self.active].id;
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.active = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(0);
    }

    fn commit_rename(&mut self, tab_id: u64, name: String) {
        let name = name.trim().to_string();
        let Some(i) = self.tabs.iter().position(|t| t.id == tab_id) else { return };
        if name.is_empty() || name == self.tabs[i].title {
            return;
        }
        match self.tabs[i].path.clone() {
            Some(old) => match scripts::rename(&old, &name) {
                Ok(new) => {
                    self.tabs[i].title = new.file_name().map_or(name, |n| n.to_string_lossy().into_owned());
                    self.path_moved(&old, &new);
                    self.tabs[i].path = Some(new);
                    self.notify(Kind::Ok, "Renamed file");
                }
                Err(e) => self.notify(Kind::Err, format!("Rename failed: {e}")),
            },
            None => self.tabs[i].title = name,
        }
    }

    pub(in crate::modern) fn save_active(&mut self, save_as: bool) {
        let tab = &self.tabs[self.active];
        let path = match (&tab.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let mut name = tab.title.clone();
                if !scripts::is_script(std::path::Path::new(&name)) {
                    name.push_str(".luau");
                }
                match crate::shared::pick_save(&name) {
                    Some(p) => p,
                    None => return,
                }
            }
        };
        match std::fs::write(&path, &self.tabs[self.active].source) {
            Ok(()) => {
                let tab = &mut self.tabs[self.active];
                tab.saved = tab.source.clone();
                tab.title = path.file_name().map_or_else(|| tab.title.clone(), |n| n.to_string_lossy().into_owned());
                tab.path = Some(path.clone());
                self.lib.mark_dirty();
                self.notify(Kind::Ok, format!("Saved {}", path.display()));
            }
            Err(e) => self.notify(Kind::Err, format!("Save failed: {e}")),
        }
    }

    pub(in crate::modern) fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let acc = theme::accent(ui);
        let mut act: Option<TabAct> = None;
        let mut rects: Vec<egui::Rect> = Vec::new();
        let scroll_to_tab = std::mem::take(&mut self.ed.scroll_to_tab);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        ui.horizontal(|ui| {
            let avail = (ui.available_width() - 34.0).max(80.0);
            egui::ScrollArea::horizontal()
                .id_salt("tab_strip")
                .max_width(avail)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for i in 0..self.tabs.len() {
                            let rect = self.tab_item(ui, i, &mut act);
                            if i == self.active && scroll_to_tab {
                                ui.scroll_to_rect(rect, None);
                            }
                            rects.push(rect);
                        }
                    });
                });
            if icons::button(ui, Icon::Plus, "New tab (Ctrl+N)").clicked() {
                act = Some(TabAct::Activate(usize::MAX));
            }
        });
        if let (Some(from), Some(p)) = (self.ed.drag, pointer) {
            let to = rects.iter().position(|r| p.x < r.center().x).unwrap_or(rects.len().saturating_sub(1));
            if let Some(r) = rects.get(to) {
                let x = if p.x < r.center().x { r.left() - 1.0 } else { r.right() + 1.0 };
                ui.painter().line_segment([egui::pos2(x, r.top()), egui::pos2(x, r.bottom())], egui::Stroke::new(2.0, acc.base));
            }
            if ui.input(|i| i.pointer.any_released()) {
                self.ed.drag = None;
                if from != to {
                    act = Some(TabAct::Move(from, to));
                }
            }
        }
        match act {
            Some(TabAct::Activate(usize::MAX)) => self.new_tab(),
            Some(TabAct::Activate(i)) => {
                self.active = i;
                self.ed.ac = None;
                self.ed.focus_editor = true;
            }
            Some(TabAct::Close(i)) => self.request_close(i),
            Some(TabAct::Pin(i)) => self.toggle_pin(i),
            Some(TabAct::Rename(i)) => {
                let t = &self.tabs[i];
                self.ed.rename = Some((t.id, t.title.clone()));
            }
            Some(TabAct::CloseOthers(i)) => {
                let keep = self.tabs[i].id;
                let ids: Vec<u64> = self.tabs.iter().filter(|t| t.id != keep && !t.pinned && !t.dirty()).map(|t| t.id).collect();
                for id in ids {
                    if let Some(j) = self.tabs.iter().position(|t| t.id == id) {
                        self.close_tab_now(j);
                    }
                }
                self.active = self.tabs.iter().position(|t| t.id == keep).unwrap_or(0);
                self.set_status(Kind::Info, "Closed other tabs (pinned and unsaved tabs were kept)");
            }
            Some(TabAct::Move(a, b)) => self.move_tab(a, b),
            None => {}
        }
    }

    fn tab_item(&mut self, ui: &mut egui::Ui, i: usize, act: &mut Option<TabAct>) -> egui::Rect {
        let acc = theme::accent(ui);
        let (id, pinned, dirty, active) = {
            let t = &self.tabs[i];
            (t.id, t.pinned, t.dirty(), i == self.active)
        };
        let renaming = self.ed.rename.as_ref().is_some_and(|(rid, _)| *rid == id);
        let title = short_title(&self.tabs[i].title, if pinned { 12 } else { 26 });
        let font = egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body));
        let color = if active { acc.hover } else { DIM };
        let galley = ui.painter().layout_no_wrap(title, font.clone(), color);
        let lead = if dirty || pinned { 16.0 } else { 0.0 };
        let trail = if pinned { 0.0 } else { 22.0 };
        let width = if renaming { 160.0 } else { 18.0 + lead + galley.size().x + trail };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click_and_drag());
        let p = ui.painter().clone();
        if active {
            p.rect_filled(rect, theme::radius(8), acc.muted);
        } else if resp.hovered() {
            p.rect_filled(rect, theme::radius(8), theme::RAISED);
        }
        let dragging = self.ed.drag == Some(i);
        if dragging {
            p.rect_filled(rect, 8.0, acc.alpha(30));
        }
        let mut x = rect.left() + 10.0;
        if pinned {
            icons::paint(&p, egui::Rect::from_center_size(egui::pos2(x + 6.0, rect.center().y), egui::vec2(12.0, 12.0)), Icon::Pin, acc.base);
            x += 16.0;
        } else if dirty {
            p.circle_filled(egui::pos2(x + 4.0, rect.center().y), 3.0, acc.base);
            x += 16.0;
        }
        if renaming {
            let edit_rect = egui::Rect::from_min_max(egui::pos2(x - 2.0, rect.top() + 3.0), egui::pos2(rect.right() - 4.0, rect.bottom() - 3.0));
            let mut buf = self.ed.rename.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
            let eid = egui::Id::new(("tab_rename", id));
            let r = ui.put(edit_rect, egui::TextEdit::singleline(&mut buf).id(eid).margin(egui::Margin::symmetric(4, 2)));
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            if esc {
                self.ed.rename = None;
            } else if enter || r.lost_focus() {
                self.ed.rename = None;
                self.commit_rename(id, buf);
            } else {
                self.ed.rename = Some((id, buf));
            }
            return rect;
        }
        p.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
        let mut close_hit = false;
        if !pinned {
            let cr = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), egui::vec2(16.0, 16.0));
            let close = ui.interact(cr, egui::Id::new(("tab_x", id)), egui::Sense::click());
            let show = active || resp.hovered() || close.hovered();
            if show {
                if close.hovered() {
                    ui.painter().rect_filled(cr, theme::radius(3), theme::RAISED);
                }
                icons::paint(ui.painter(), cr.shrink(3.0), Icon::Close, if close.hovered() { TEXT } else { DIM });
            }
            if close.clicked() {
                *act = Some(TabAct::Close(i));
                close_hit = true;
            }
            close.on_hover_text("Close tab");
        }
        if !close_hit {
            if resp.clicked() {
                *act = Some(TabAct::Activate(i));
            }
            if resp.clicked_by(egui::PointerButton::Middle) && !pinned {
                *act = Some(TabAct::Close(i));
            }
            if resp.double_clicked() {
                *act = Some(TabAct::Rename(i));
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.ed.drag = Some(i);
        }
        resp.context_menu(|ui| {
            if ui.button(if pinned { "Unpin" } else { "Pin" }).clicked() {
                *act = Some(TabAct::Pin(i));
                ui.close();
            }
            if ui.button("Rename").clicked() {
                *act = Some(TabAct::Rename(i));
                ui.close();
            }
            if ui.add_enabled(!pinned, egui::Button::new("Close")).clicked() {
                *act = Some(TabAct::Close(i));
                ui.close();
            }
            if ui.button("Close others").clicked() {
                *act = Some(TabAct::CloseOthers(i));
                ui.close();
            }
        });
        rect
    }
}
