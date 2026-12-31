// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::shared::{Kind, Level};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(11, 11, 12);
pub const PANEL: Color32 = Color32::from_rgb(18, 18, 21);
pub const EDITOR_BG: Color32 = Color32::from_rgb(13, 13, 15);
pub const SURFACE: Color32 = Color32::from_rgb(27, 27, 31);
pub const RAISED: Color32 = Color32::from_rgb(36, 36, 41);
pub const BORDER: Color32 = Color32::from_rgb(35, 35, 40);
pub const TEXT: Color32 = Color32::from_rgb(230, 230, 232);
pub const DIM: Color32 = Color32::from_rgb(138, 138, 147);
pub const ERR: Color32 = Color32::from_rgb(255, 77, 79);
pub const WARN: Color32 = Color32::from_rgb(245, 197, 66);
pub const OK: Color32 = Color32::from_rgb(76, 195, 138);

pub const SYN_STRING: Color32 = Color32::from_rgb(142, 201, 128);
pub const SYN_NUMBER: Color32 = Color32::from_rgb(240, 182, 74);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(98, 98, 108);
pub const SYN_BUILTIN: Color32 = Color32::from_rgb(104, 184, 208);

const HEAD: &str = "rk-head";

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let data = egui::FontData::from_static(include_bytes!("../../../../assets/Inter-SemiBold.ttf"));
    fonts.font_data.insert(HEAD.to_owned(), Arc::new(data));
    let mut family = vec![HEAD.to_owned()];
    family.extend(fonts.families.get(&FontFamily::Proportional).into_iter().flatten().cloned());
    fonts.families.insert(FontFamily::Name(HEAD.into()), family);
    ctx.set_fonts(fonts);
}

pub fn head(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(HEAD.into()))
}

pub fn radius(n: u8) -> CornerRadius {
    CornerRadius::same(n)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

#[derive(Clone, Copy)]
pub struct Accent {
    pub base: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub muted: Color32,
}

impl Accent {
    pub fn from(base: Color32) -> Self {
        Self {
            base,
            hover: mix(base, Color32::WHITE, 0.2),
            pressed: mix(base, Color32::BLACK, 0.1),
            muted: mix(PANEL, base, 0.18),
        }
    }

    pub fn on_accent(&self) -> Color32 {
        Color32::from_rgb(14, 10, 6)
    }

    pub fn alpha(&self, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(self.base.r(), self.base.g(), self.base.b(), a)
    }
}

pub fn accent(ui: &egui::Ui) -> Accent {
    Accent::from(ui.visuals().selection.stroke.color)
}

pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Info => DIM,
        Kind::Ok => OK,
        Kind::Warn => WARN,
        Kind::Err => ERR,
    }
}

pub fn level_color(l: Level) -> Color32 {
    match l {
        Level::Error => ERR,
        Level::Warn => WARN,
        Level::Info => TEXT,
        Level::Internal => DIM,
    }
}

pub fn apply(ctx: &egui::Context, base: Color32, ui_font: f32, compact: bool, scale: f32) {
    let acc = Accent::from(base);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_zoom_factor(scale);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.window_corner_radius = radius(10);
        v.menu_corner_radius = radius(8);
        v.extreme_bg_color = SURFACE;
        v.faint_bg_color = SURFACE;
        v.code_bg_color = SURFACE;
        v.hyperlink_color = acc.base;
        v.warn_fg_color = WARN;
        v.error_fg_color = ERR;
        v.selection.bg_fill = acc.alpha(80);
        v.selection.stroke = Stroke::new(1.0, acc.base);
        v.striped = false;
        v.slider_trailing_fill = true;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = SURFACE;
        w.inactive.weak_bg_fill = SURFACE;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = RAISED;
        w.hovered.weak_bg_fill = RAISED;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.bg_fill = acc.muted;
        w.active.weak_bg_fill = acc.muted;
        w.active.bg_stroke = Stroke::new(1.0, acc.base);
        w.active.fg_stroke = Stroke::new(1.0, acc.hover);
        w.open.bg_fill = acc.muted;
        w.open.weak_bg_fill = acc.muted;
        w.open.bg_stroke = Stroke::NONE;
        for ws in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            ws.corner_radius = radius(8);
            ws.expansion = 0.0;
        }

        let sp = &mut style.spacing;
        sp.item_spacing = if compact { egui::vec2(6.0, 3.0) } else { egui::vec2(8.0, 6.0) };
        sp.button_padding = if compact { egui::vec2(8.0, 2.0) } else { egui::vec2(12.0, 4.0) };
        sp.interact_size.y = if compact { 24.0 } else { 30.0 };
        sp.window_margin = egui::Margin::same(12);
        sp.menu_margin = egui::Margin::same(6);
        sp.indent = 14.0;

        use egui::TextStyle;
        style.text_styles.insert(TextStyle::Body, FontId::proportional(ui_font));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(ui_font));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(ui_font + 5.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional((ui_font - 2.0).max(9.0)));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(ui_font));
    });
}
