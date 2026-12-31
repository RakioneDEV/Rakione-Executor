// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(super) fn nav(&mut self, ui: &mut egui::Ui) {
        const ITEM: f32 = 52.0;
        let rail = ui.max_rect();
        let x = rail.center().x;
        let logo = egui::Rect::from_center_size(egui::pos2(x, rail.top() + 36.0), egui::Vec2::splat(44.0));
        crate::logo::image(ui.ctx(), 44.0).paint_at(ui, logo);

        let settings = egui::Rect::from_min_size(egui::pos2(x - ITEM / 2.0, rail.bottom() - 10.0 - ITEM), egui::Vec2::splat(ITEM));
        let dot = egui::Rect::from_min_size(egui::pos2(x - ITEM / 2.0, settings.top() - 34.0), egui::vec2(ITEM, 28.0));
        let (top, bottom) = (logo.bottom() + 6.0, dot.top() - 6.0);
        let count = Page::MAIN.len() as f32;
        let gap = ((bottom - top - count * ITEM) / (count - 1.0)).clamp(4.0, 28.0);
        let height = count * ITEM + (count - 1.0) * gap;
        let mut y = ((top + bottom - height) / 2.0).max(top);
        for page in Page::MAIN {
            self.nav_item(ui, page, egui::Rect::from_min_size(egui::pos2(x - ITEM / 2.0, y), egui::Vec2::splat(ITEM)));
            y += ITEM + gap;
        }

        let resp = ui.interact(dot, ui.id().with("rail_conn"), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 5.0, conn_color(self.conn.state));
        rail_tip(&resp, &format!("{}  {}", self.conn.state.label(), self.settings.sock()));
        self.nav_item(ui, Page::Settings, settings);
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, rect: egui::Rect) {
        let acc = theme::accent(ui);
        let active = self.page == page;
        let resp = ui.interact(rect, ui.id().with(("rail", page.key())), egui::Sense::click());
        let p = ui.painter();
        if active {
            p.rect_filled(rect, theme::radius(12), acc.muted);
            let bar = egui::Rect::from_min_size(egui::pos2(rect.left() - 10.0, rect.top() + 14.0), egui::vec2(3.0, 24.0));
            p.rect_filled(bar, theme::radius(2), acc.base);
        } else if resp.hovered() {
            p.rect_filled(rect, theme::radius(12), theme::RAISED);
        }
        let color = if active { acc.hover } else if resp.hovered() { TEXT } else { DIM };
        icons::paint(p, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(28.0)), page.icon(), color);
        let mark = match page {
            Page::Console if self.model.errors > 0 => Some(ERR),
            Page::Editor if self.tabs.iter().any(|t| t.dirty()) => Some(acc.base),
            _ => None,
        };
        if let Some(c) = mark {
            p.circle_filled(egui::pos2(rect.right() - 13.0, rect.top() + 13.0), 4.0, c);
        }
        rail_tip(&resp, page.label());
        if resp.clicked() {
            self.page = page;
        }
    }

    fn page_subtitle(&self) -> String {
        match self.page {
            Page::Home => String::new(),
            Page::Editor => {
                let t = &self.tabs[self.active];
                if t.dirty() { format!("{}, unsaved changes", t.title) } else { t.title.clone() }
            }
            Page::Library => {
                let n = self.lib.script_count();
                format!("{n} script{} in {}", if n == 1 { "" } else { "s" }, self.lib.root().display())
            }
            Page::Console => self.console_summary(),
            Page::Settings => "Saved automatically".into(),
        }
    }

    pub(super) fn header_bar(&mut self, ui: &mut egui::Ui) {
        let sub = self.page_subtitle();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.palette_field(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(self.page.label()).font(theme::head(20.0)).color(TEXT));
                    if self.page == Page::Home {
                        self.connection_pill(ui);
                    } else {
                        ui.add(egui::Label::new(egui::RichText::new(sub).small().color(DIM)).truncate());
                    }
                });
            });
        });
    }

    fn palette_field(&mut self, ui: &mut egui::Ui) {
        let width = (ui.available_width() * 0.4).min(260.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, theme::radius(8), if resp.hovered() { theme::RAISED } else { theme::SURFACE });
        let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 15.0, rect.center().y), egui::Vec2::splat(13.0));
        icons::paint(&p, icon, Icon::Search, DIM);
        let key = p.text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "Ctrl+P",
            egui::FontId::monospace(11.0),
            DIM,
        );
        p.with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(key.left() - 6.0, rect.bottom()))).text(
            egui::pos2(rect.left() + 27.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Search commands and scripts",
            egui::FontId::proportional(12.0),
            DIM,
        );
        if resp.clicked() {
            self.palette.toggle(String::new());
        }
    }

    pub(super) fn nightcap_bar(&mut self, ui: &mut egui::Ui) {
        use crate::launch::Nightcap;
        use conn::ConnState::{Missing, Refused};
        if !matches!(self.conn.state, Missing | Refused) {
            return;
        }
        let nightcap = crate::launch::state();
        egui::Panel::top("nightcap")
            .resizable(false)
            .exact_size(44.0)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(18, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    match nightcap {
                        Nightcap::Stopped => {
                            ui.label(egui::RichText::new("Nightcap is not running").color(TEXT));
                            if widgets::button(ui, Some(Icon::Play), nightcap.label(), widgets::Style::Primary).clicked() {
                                let ctx = ui.ctx().clone();
                                self.run_action(&ctx, actions::Action::LaunchNightcap);
                            }
                        }
                        Nightcap::Running => {
                            ui.add(egui::Spinner::new().size(16.0));
                            ui.label(egui::RichText::new("Waiting for socket...").color(TEXT));
                        }
                        Nightcap::Vanilla => {
                            ui.label(egui::RichText::new(nightcap.refusal().unwrap_or_default()).color(WARN));
                        }
                    }
                });
            });
    }

    fn connection_pill(&mut self, ui: &mut egui::Ui) {
        let state = self.conn.state;
        let galley = ui.painter().layout_no_wrap(state.label().to_string(), egui::FontId::proportional(13.0), TEXT);
        let size = egui::vec2(11.0 + 7.0 + 7.0 + galley.size().x + 7.0 + 20.0 + 6.0, 26.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
        let re = egui::Rect::from_center_size(egui::pos2(rect.right() - 16.0, rect.center().y), egui::Vec2::splat(20.0));
        let check = ui.interact(re, ui.id().with("pill_recheck"), egui::Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, theme::radius(13), PANEL);
        p.circle_filled(egui::pos2(rect.left() + 14.5, rect.center().y), 3.5, conn_color(state));
        p.galley(egui::pos2(rect.left() + 25.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
        icons::paint(p, re.shrink(4.0), Icon::Refresh, if check.hovered() { TEXT } else { DIM });
        let tip = match state {
            conn::ConnState::Ready => self.settings.sock(),
            _ => format!("{}\n{}", state.detail(), self.settings.sock()),
        };
        resp.on_hover_text(tip);
        if check.on_hover_text("Check now").clicked() {
            let ctx = ui.ctx().clone();
            self.run_action(&ctx, actions::Action::Recheck);
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(&self.status).small().color(theme::kind_color(self.status_kind))).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (e, w) = (self.model.errors, self.model.warnings);
                if ui.add(egui::Label::new(egui::RichText::new(format!("{w} warnings")).small().color(if w > 0 { WARN } else { DIM })).sense(egui::Sense::click())).clicked() {
                    self.page = Page::Console;
                }
                if ui.add(egui::Label::new(egui::RichText::new(format!("{e} errors")).small().color(if e > 0 { ERR } else { DIM })).sense(egui::Sense::click())).clicked() {
                    self.page = Page::Console;
                }
                if self.page == Page::Editor {
                    ui.separator();
                    ui.label(egui::RichText::new(self.editor_position_text()).small().color(DIM));
                }
            });
        });
    }
}

fn conn_color(state: conn::ConnState) -> egui::Color32 {
    match state {
        conn::ConnState::Ready => theme::OK,
        conn::ConnState::Unknown => DIM,
        conn::ConnState::Refused => WARN,
        conn::ConnState::Missing | conn::ConnState::Unsupported => ERR,
    }
}

fn rail_tip(resp: &egui::Response, text: &str) {
    let mut tip = egui::Tooltip::for_enabled(resp);
    tip.popup = tip.popup.open(resp.hovered()).align(egui::RectAlign::RIGHT).gap(14.0);
    tip.show(|ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).color(TEXT)).wrap_mode(egui::TextWrapMode::Extend));
    });
}
