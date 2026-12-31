// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::shared::Kind;
use super::theme::{self, BORDER, DIM, RAISED, TEXT};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_millis(4500);
const MAX_VISIBLE: usize = 5;
const BAR_HEIGHT: f32 = 4.0;
const RADIUS: u8 = 11;

struct Toast {
    text: String,
    kind: Kind,
    born: Instant,
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
}

impl Toasts {
    pub fn push(&mut self, kind: Kind, text: impl Into<String>) {
        let text = text.into();
        self.items.retain(|t| t.text != text);
        self.items.push(Toast { text, kind, born: Instant::now() });
        if self.items.len() > MAX_VISIBLE {
            self.items.remove(0);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        self.items.retain(|t| t.born.elapsed() < LIFETIME);
        if self.items.is_empty() {
            return;
        }
        let mut dismiss: Option<usize> = None;
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -40.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                for (i, t) in self.items.iter().enumerate().rev() {
                    let frac = (1.0 - t.born.elapsed().as_secs_f32() / LIFETIME.as_secs_f32()).clamp(0.0, 1.0);
                    let color = theme::kind_color(t.kind);
                    let (title, glyph) = match t.kind {
                        Kind::Ok => ("Success", "\u{2713}"),
                        Kind::Warn => ("Warning", "!"),
                        Kind::Err => ("Error", "\u{00d7}"),
                        Kind::Info => ("Info", "i"),
                    };

                    let card_fill = Color32::from_rgba_unmultiplied(22, 22, 26, 245);
                    let inner = egui::Frame::new()
                        .fill(card_fill)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(theme::radius(RADIUS))
                        .inner_margin(Margin { left: 12, right: 12, top: 16, bottom: 12 })
                        .show(ui, |ui| {
                            ui.set_width(316.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let (pill, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                let p = ui.painter();
                                let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 38);
                                p.rect_filled(pill, theme::radius(7), tint);
                                p.text(
                                    pill.center(),
                                    Align2::CENTER_CENTER,
                                    glyph,
                                    egui::FontId::proportional(13.0),
                                    color,
                                );

                                ui.vertical(|ui| {
                                    ui.set_max_width(246.0);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(RichText::new(title).size(12.5).strong().color(TEXT));
                                    ui.add(
                                        egui::Label::new(RichText::new(&t.text).size(12.0).color(DIM))
                                            .wrap(),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    let (btn, btn_resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                    if btn_resp.hovered() {
                                        ui.painter().rect_filled(btn, theme::radius(6), RAISED);
                                    }
                                    ui.painter().text(
                                        btn.center(),
                                        Align2::CENTER_CENTER,
                                        "\u{00d7}",
                                        egui::FontId::proportional(14.0),
                                        if btn_resp.hovered() { TEXT } else { DIM },
                                    );
                                    if btn_resp.clicked() {
                                        dismiss = Some(i);
                                    }
                                });
                            });
                        });

                    let rect = inner.response.rect;
                    let top_radius = CornerRadius { nw: RADIUS, ne: RADIUS, sw: 0, se: 0 };
                    let track = Rect::from_min_max(
                        pos2(rect.left() + 1.0, rect.top() + 1.0),
                        pos2(rect.right() - 1.0, rect.top() + 1.0 + BAR_HEIGHT),
                    );
                    let fill_rect = Rect::from_min_max(
                        track.min,
                        pos2(track.left() + track.width() * frac, track.bottom()),
                    );
                    let bar_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 190);
                    let p = ui.painter();
                    p.rect_filled(track, top_radius, Color32::from_white_alpha(12));
                    if fill_rect.width() > 0.5 {
                        p.rect_filled(fill_rect, top_radius, bar_color);
                    }
                }
            });
        if let Some(i) = dismiss {
            self.items.remove(i);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
