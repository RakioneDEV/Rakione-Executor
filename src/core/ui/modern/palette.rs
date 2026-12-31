// SPDX-License-Identifier: AGPL-3.0-or-later
use super::actions::Action;
use super::fuzzy;
use super::theme::{self, BORDER, DIM, PANEL, TEXT};
use super::{ModernApp, Page};
use eframe::egui::{self, Key, Modifiers};
use std::path::PathBuf;

const MAX_RESULTS: usize = 60;

#[derive(Clone)]
enum Item {
    Act(Action),
    Tab(usize),
    Run(PathBuf),
    Open(PathBuf),
}

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    query: String,
    sel: usize,
    focus: bool,
    items: Vec<(Item, String, String)>,
    results: Vec<usize>,
    last_query: Option<String>,
}

impl Palette {
    pub fn toggle(&mut self, initial: String) {
        if self.open && self.query == initial {
            self.open = false;
            return;
        }
        self.open = true;
        self.query = initial;
        self.sel = 0;
        self.focus = true;
        self.items.clear();
        self.last_query = None;
    }

    fn refresh(&mut self) {
        if self.last_query.as_deref() == Some(self.query.as_str()) {
            return;
        }
        self.last_query = Some(self.query.clone());
        let actions_only = self.query.starts_with('>');
        let q = self.query.trim_start_matches('>').trim().to_string();
        let eligible: Vec<usize> =
            (0..self.items.len()).filter(|&i| !actions_only || matches!(self.items[i].0, Item::Act(_))).collect();
        self.results = if q.is_empty() {
            eligible.into_iter().take(MAX_RESULTS).collect()
        } else {
            let labels: Vec<&str> = eligible.iter().map(|&i| self.items[i].1.as_str()).collect();
            fuzzy::rank(&q, &labels, |s| s.to_string()).into_iter().map(|k| eligible[k]).take(MAX_RESULTS).collect()
        };
        self.sel = self.sel.min(self.results.len().saturating_sub(1));
    }
}

impl ModernApp {
    fn build_palette_items(&mut self) {
        let mut items: Vec<(Item, String, String)> = Action::ALL
            .iter()
            .map(|a| (Item::Act(*a), a.label().to_string(), a.shortcut().to_string()))
            .collect();
        for (i, t) in self.tabs.iter().enumerate() {
            items.push((Item::Tab(i), format!("Tab: {}", t.title), "switch".into()));
        }
        let mut files: Vec<&super::scripts::ScriptEntry> = self.lib.files().iter().collect();
        let recent = &self.lib.recent;
        files.sort_by_key(|e| recent.iter().position(|r| *r == e.path.to_string_lossy()).unwrap_or(usize::MAX));
        for e in files {
            items.push((Item::Run(e.path.clone()), format!("Run: {}", e.rel), "script".into()));
            items.push((Item::Open(e.path.clone()), format!("Open: {}", e.rel), "script".into()));
        }
        self.palette.items = items;
        self.palette.last_query = None;
    }

    pub(super) fn palette_ui(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        if self.palette.items.is_empty() {
            self.build_palette_items();
        }
        self.palette.refresh();
        let n = self.palette.results.len();
        let (down, up, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if n > 0 {
            if down {
                self.palette.sel = (self.palette.sel + 1) % n;
            }
            if up {
                self.palette.sel = (self.palette.sel + n - 1) % n;
            }
        }
        let acc = theme::Accent::from(self.settings.accent_color());
        let mut chosen: Option<usize> = enter.then_some(self.palette.sel).filter(|_| n > 0);
        let focus = std::mem::take(&mut self.palette.focus);
        let resp = egui::Window::new("command_palette")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .default_width(560.0)
            .frame(egui::Frame::new().fill(PANEL).stroke(egui::Stroke::new(1.0, BORDER)).corner_radius(theme::radius(8)).inner_margin(egui::Margin::same(8)))
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.palette.query)
                        .hint_text("Type a command or script name. Start with > for commands only.")
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 8)),
                );
                if focus {
                    r.request_focus();
                }
                ui.add_space(4.0);
                if self.palette.results.is_empty() {
                    ui.label(egui::RichText::new("No matches").color(DIM));
                }
                egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (k, &i) in self.palette.results.iter().enumerate() {
                        let (_, label, hint) = &self.palette.items[i];
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
                        let on = k == self.palette.sel;
                        if on {
                            ui.painter().rect_filled(rect, theme::radius(4), acc.muted);
                            ui.scroll_to_rect(rect, None);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, theme::radius(4), theme::RAISED);
                        }
                        ui.painter().text(
                            rect.left_center() + egui::vec2(8.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body)),
                            if on { acc.hover } else { TEXT },
                        );
                        ui.painter().text(
                            rect.right_center() - egui::vec2(8.0, 0.0),
                            egui::Align2::RIGHT_CENTER,
                            hint,
                            egui::FontId::monospace(11.0),
                            DIM,
                        );
                        if resp.clicked() {
                            chosen = Some(k);
                        }
                    }
                });
            });
        if let Some(r) = resp {
            let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_interact_pos().is_some_and(|p| !r.response.rect.contains(p));
            if outside {
                self.palette.open = false;
            }
        }
        if let Some(k) = chosen {
            let Some(&i) = self.palette.results.get(k) else { return };
            let item = self.palette.items[i].0.clone();
            self.palette.open = false;
            match item {
                Item::Act(a) => self.run_action(ctx, a),
                Item::Tab(t) => {
                    if t < self.tabs.len() {
                        self.active = t;
                        self.page = Page::Editor;
                        self.ed.focus_editor = true;
                    }
                }
                Item::Run(p) => self.run_path(&p),
                Item::Open(p) => self.open_path(p),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        let mut p = Palette::default();
        p.toggle(String::new());
        p.items = vec![
            (Item::Act(Action::Execute), "Execute script".into(), String::new()),
            (Item::Act(Action::NewTab), "New tab".into(), String::new()),
            (Item::Run(PathBuf::from("/s/new thing.luau")), "Run: new thing.luau".into(), String::new()),
        ];
        p
    }

    #[test]
    fn empty_query_lists_everything() {
        let mut p = palette();
        p.refresh();
        assert_eq!(p.results, vec![0, 1, 2]);
    }

    #[test]
    fn fuzzy_query_ranks_matches() {
        let mut p = palette();
        p.query = "nt".into();
        p.refresh();
        assert_eq!(p.results.first(), Some(&1));
        assert!(!p.results.contains(&0));
    }

    #[test]
    fn angle_prefix_means_actions_only() {
        let mut p = palette();
        p.query = ">new".into();
        p.refresh();
        assert_eq!(p.results, vec![1]);
    }

    #[test]
    fn toggle_closes_when_same_mode() {
        let mut p = Palette::default();
        p.toggle(String::new());
        assert!(p.open);
        p.toggle(String::new());
        assert!(!p.open);
        p.toggle(">".into());
        p.toggle(String::new());
        assert!(p.open);
    }
}
