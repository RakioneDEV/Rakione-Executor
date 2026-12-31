// SPDX-License-Identifier: AGPL-3.0-or-later
use super::icons::{self, Icon};
use super::theme::{self, BORDER, DIM, PANEL, RAISED, SURFACE, TEXT};
use eframe::egui::{self, vec2, Color32, FontId, Response, RichText, Sense};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Primary,
    Normal,
    Ghost,
    Danger,
}

pub fn button(ui: &mut egui::Ui, icon: Option<Icon>, text: &str, style: Style) -> Response {
    let font = ui.text_style_height(&egui::TextStyle::Body) * 0.92;
    let (height, pad) = (ui.spacing().interact_size.y, ui.spacing().button_padding.x);
    button_sized(ui, icon, text, style, height, pad, font)
}

pub fn big_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> Response {
    button_sized(ui, Some(icon), text, Style::Primary, 36.0, 26.0, 15.0)
}

fn button_sized(ui: &mut egui::Ui, icon: Option<Icon>, text: &str, style: Style, h: f32, pad: f32, size: f32) -> Response {
    let acc = theme::accent(ui);
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::PLACEHOLDER);
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let gap = if icon.is_some() && !text.is_empty() { 4.0 } else { 0.0 };
    let w = pad * 2.0 + icon_w + gap + galley.size().x;
    let (rect, resp) = ui.allocate_exact_size(vec2(w.max(h), h), Sense::click());
    if ui.is_rect_visible(rect) {
        let down = resp.is_pointer_button_down_on();
        let (bg, stroke, fg) = match style {
            Style::Primary => {
                let bg = if down { acc.pressed } else if resp.hovered() { acc.hover } else { acc.base };
                (bg, Color32::TRANSPARENT, acc.on_accent())
            }
            Style::Normal => {
                let bg = if down { acc.muted } else if resp.hovered() { RAISED } else { SURFACE };
                (bg, Color32::TRANSPARENT, TEXT)
            }
            Style::Ghost => {
                let bg = if down { acc.muted } else if resp.hovered() { RAISED } else { Color32::TRANSPARENT };
                (bg, Color32::TRANSPARENT, if resp.hovered() { TEXT } else { DIM })
            }
            Style::Danger => {
                let bg = if resp.hovered() { theme::ERR.gamma_multiply(0.25) } else { SURFACE };
                (bg, theme::ERR.gamma_multiply(0.33), theme::ERR)
            }
        };
        let fade = if enabled { 1.0 } else { 0.4 };
        let p = ui.painter();
        p.rect_filled(rect, theme::radius(8), bg.gamma_multiply(fade));
        p.rect_stroke(rect, theme::radius(8), egui::Stroke::new(1.0, stroke.gamma_multiply(fade)), egui::StrokeKind::Inside);
        let mut x = rect.left() + pad;
        if let Some(i) = icon {
            let ir = egui::Rect::from_min_size(egui::pos2(x - 1.0, rect.center().y - 8.0), vec2(16.0, 16.0));
            icons::paint(p, ir, i, fg.gamma_multiply(fade));
            x += icon_w + gap;
        }
        if !text.is_empty() {
            let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
            p.galley(pos, galley, fg.gamma_multiply(fade));
        }
    }
    resp
}

pub fn primary(ui: &mut egui::Ui, text: &str) -> Response {
    button(ui, None, text, Style::Primary)
}

pub fn normal(ui: &mut egui::Ui, text: &str) -> Response {
    button(ui, None, text, Style::Normal)
}

pub fn chip(ui: &mut egui::Ui, text: &str, on: bool) -> Response {
    let acc = theme::accent(ui);
    let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Small) + 1.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let size = vec2(galley.size().x + 20.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (bg, stroke, fg) = if on {
        (acc.muted, acc.base, acc.hover)
    } else if resp.hovered() {
        (RAISED, BORDER, TEXT)
    } else {
        (Color32::TRANSPARENT, BORDER, DIM)
    };
    let p = ui.painter();
    p.rect_filled(rect, theme::radius(12), bg);
    p.rect_stroke(rect, theme::radius(12), egui::Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    p.galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    resp
}

pub fn segmented<T: Copy + PartialEq>(ui: &mut egui::Ui, value: &mut T, items: &[(T, &str)]) {
    let acc = theme::accent(ui);
    let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Small) + 1.0);
    let galleys: Vec<_> =
        items.iter().map(|(_, t)| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::PLACEHOLDER)).collect();
    let width: f32 = galleys.iter().map(|g| g.size().x + 20.0).sum::<f32>() + 2.0 * items.len() as f32 + 2.0;
    let (rect, base) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, theme::radius(8), SURFACE);
    let mut x = rect.left() + 2.0;
    for (i, ((item, _), galley)) in items.iter().zip(galleys).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 2.0), vec2(galley.size().x + 20.0, 24.0));
        let resp = ui.interact(r, base.id.with(i), Sense::click());
        let on = *value == *item;
        if on {
            ui.painter().rect_filled(r, theme::radius(6), acc.muted);
        }
        let fg = if on { acc.hover } else if resp.hovered() { TEXT } else { DIM };
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, fg);
        if resp.clicked() {
            *value = *item;
        }
        x = r.right() + 2.0;
    }
}

pub fn paint_switch(p: &egui::Painter, rect: egui::Rect, on: bool, acc: theme::Accent) {
    let (bg, knob) = if on { (acc.base, acc.on_accent()) } else { (RAISED, DIM) };
    p.rect_filled(rect, theme::radius(9), bg);
    let h = rect.height();
    let kx = if on { rect.right() - h / 2.0 } else { rect.left() + h / 2.0 };
    p.circle_filled(egui::pos2(kx, rect.center().y), h / 2.0 - 3.0, knob);
}

pub fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> Response {
    let acc = theme::accent(ui);
    let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Body));
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
    let h = 18.0;
    let w = 32.0;
    let gap = if label.is_empty() { 0.0 } else { 8.0 };
    let total = vec2(w + gap + galley.size().x, ui.spacing().interact_size.y.max(h));
    let (rect, mut resp) = ui.allocate_exact_size(total, Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let track = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - h / 2.0), vec2(w, h));
    let p = ui.painter();
    paint_switch(p, track, *value, acc);
    p.galley(egui::pos2(track.right() + 8.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    resp
}

pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::head(16.0)).color(TEXT));
}

pub fn panel(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(PANEL).corner_radius(theme::radius(12)).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).font(theme::head(13.0)).color(TEXT));
            ui.add_space(2.0);
        }
        body(ui);
    });
}

pub fn kv(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).color(DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).color(TEXT));
        });
    });
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Small));
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(10.0, 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, theme::radius(8), color.gamma_multiply(0.18));
    p.galley(rect.min + vec2(5.0, 2.0), galley, color);
}

pub fn page_frame() -> egui::Frame {
    egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(18, 14))
}

pub fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let h = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    ui.painter().rect_filled(rect, theme::radius(8), SURFACE);
    let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 15.0, rect.center().y), vec2(13.0, 13.0));
    icons::paint(ui.painter(), icon, Icon::Search, DIM);
    let inner = egui::Rect::from_min_max(egui::pos2(rect.left() + 28.0, rect.top()), egui::pos2(rect.right() - 6.0, rect.bottom()));
    ui.put(
        inner,
        egui::TextEdit::singleline(text)
            .hint_text(hint.to_owned())
            .desired_width(inner.width())
            .frame(egui::Frame::new())
            .margin(egui::Margin::ZERO)
            .vertical_align(egui::Align::Center),
    )
}

pub fn empty_state(ui: &mut egui::Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.3).clamp(12.0, 120.0));
        ui.label(RichText::new(title).color(TEXT));
        ui.label(RichText::new(hint).small().color(DIM));
    });
}
