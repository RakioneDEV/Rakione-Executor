// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

pub(super) const SAMPLE: &[&str] = &[
    "local function mark(character)",
    "    local h = Instance.new(\"Highlight\")",
    "    h.FillColor = Color3.fromRGB(255, 122, 26)",
    "    h.FillTransparency = 0.6",
    "    h.Parent = character",
    "end",
    "",
    "for _, p in ipairs(Players:GetPlayers()) do",
    "    if p ~= me and p.Character then",
    "        mark(p.Character)",
    "    end",
    "end",
    "print(\"marked\", #Players:GetPlayers() - 1)",
];

#[derive(Clone, Copy)]
pub(super) enum SampleKind {
    Output,
    Internal,
    Warning,
    Error,
}

pub(super) const SAMPLE_LOG: &[(SampleKind, &str, &str)] = &[
    (SampleKind::Internal, "12:04:01", "[rakione] library loaded, socket ready"),
    (SampleKind::Internal, "12:04:02", "[rakione] exec: 1 script received"),
    (SampleKind::Output, "12:04:02", "[roblox] marked 7"),
    (SampleKind::Warning, "12:04:09", "[roblox] Warning: Infinite yield possible on 'Workspace:WaitForChild(\"Map\")'"),
    (SampleKind::Output, "12:04:11", "[roblox] teleport ready"),
    (SampleKind::Error, "12:04:15", "[roblox] Error: attempt to index nil with 'Character'"),
    (SampleKind::Output, "12:04:20", "[roblox] auto farm started"),
    (SampleKind::Internal, "12:04:21", "[rakione] HttpGet: reply served from cache"),
    (SampleKind::Output, "12:04:31", "[roblox] collected 24 coins"),
];

pub(super) fn small(text: &str) -> RichText {
    RichText::new(text).small().color(DIM)
}

pub(super) fn opt(ui: &mut egui::Ui, value: &mut bool, title: &str, desc: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 48.0).max(60.0));
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).color(TEXT));
            if !desc.is_empty() {
                ui.label(small(desc));
            }
        });
        widgets::toggle(ui, value, "");
    });
}

pub(super) fn stepper(ui: &mut egui::Ui, value: &mut usize, step: usize, range: RangeInclusive<usize>) {
    ui.spacing_mut().item_spacing.x = 2.0;
    if widgets::normal(ui, "+").clicked() {
        *value = value.saturating_add(step).min(*range.end());
    }
    ui.add(egui::DragValue::new(value).range(range.clone()).speed(step as f64 / 10.0));
    if widgets::normal(ui, "-").clicked() {
        *value = value.saturating_sub(step).max(*range.start());
    }
}

pub(super) fn slider(ui: &mut egui::Ui, title: &str, hint: &str, value: &mut f32, range: RangeInclusive<f32>, step: f64, decimals: usize) {
    let acc = theme::accent(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{:.*}", decimals, *value)).monospace().color(acc.base));
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width() - 4.0;
        let v = ui.visuals_mut();
        v.selection.bg_fill = acc.base;
        v.widgets.inactive.bg_fill = RAISED;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.fg_stroke = Stroke::new(2.0, acc.base);
        }
        ui.add(egui::Slider::new(value, range).step_by(step).show_value(false));
    });
    if !hint.is_empty() {
        ui.label(small(hint));
    }
}

pub(super) fn code_preview(ui: &mut egui::Ui, s: &Settings, height: f32) {
    let acc = theme::accent(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, theme::radius(10), EDITOR_BG);
    p.rect_stroke(rect, theme::radius(10), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(10.0, 8.0));
    let p = p.with_clip_rect(inner.intersect(p.clip_rect()));
    let font = FontId::monospace(s.editor_font_size);
    let gutter = if s.line_numbers { 28.0 } else { 0.0 };
    let mut y = inner.top();
    for (i, line) in SAMPLE.iter().enumerate() {
        if y >= inner.bottom() {
            break;
        }
        let text: &str = if line.is_empty() { " " } else { line };
        let mut job = syntax::highlight(text, &font, acc.base);
        job.wrap.max_width = if s.word_wrap { inner.width() - gutter } else { f32::INFINITY };
        let galley = p.layout_job(job);
        let h = galley.size().y;
        if s.highlight_line && i == 2 {
            p.rect_filled(Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), h)), 0.0, Color32::from_white_alpha(8));
        }
        if s.line_numbers {
            p.text(pos2(inner.left(), y), egui::Align2::LEFT_TOP, i + 1, font.clone(), DIM.gamma_multiply(0.6));
        }
        p.galley(pos2(inner.left() + gutter, y), galley, TEXT);
        y += h + 2.0;
    }
}

pub(super) fn log_preview(ui: &mut egui::Ui, height: f32, timestamps: bool, lines: &[(SampleKind, &str, &str)]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, theme::radius(10), EDITOR_BG);
    p.rect_stroke(rect, theme::radius(10), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let font = FontId::monospace(12.0);
    let mut y = rect.top() + 6.0;
    for (kind, time, text) in lines {
        let color = match kind {
            SampleKind::Output => TEXT,
            SampleKind::Internal => DIM,
            SampleKind::Warning => WARN,
            SampleKind::Error => ERR,
        };
        if matches!(kind, SampleKind::Error) {
            p.rect_filled(Rect::from_min_size(pos2(rect.left(), y), vec2(2.0, 18.0)), 0.0, ERR);
        }
        let mut x = rect.left() + 10.0;
        if timestamps {
            x = p.text(pos2(x, y + 9.0), egui::Align2::LEFT_CENTER, time, font.clone(), DIM).right() + 14.0;
        }
        p.text(pos2(x, y + 9.0), egui::Align2::LEFT_CENTER, text, font.clone(), color);
        y += 18.0;
    }
}

pub(super) fn editor_preview(ui: &mut egui::Ui, s: &Settings, height: f32) {
    let strip = if s.editor_console { 48.0 } else { 0.0 };
    let gap = ui.spacing().item_spacing.y;
    code_preview(ui, s, (height - strip - if s.editor_console { gap } else { 0.0 }).max(100.0));
    if s.editor_console {
        log_preview(ui, strip, false, &[SAMPLE_LOG[2], SAMPLE_LOG[4]]);
    }
}

pub(super) fn split<T>(ui: &mut egui::Ui, state: &mut T, left: impl FnOnce(&mut T, &mut egui::Ui), right: impl FnOnce(&mut T, &mut egui::Ui)) {
    let full = ui.available_width();
    let height = ui.available_height();
    let left_w = (full * 0.55).min(430.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let right_w = full - left_w - 10.0;
        ui.allocate_ui_with_layout(vec2(left_w, height), Layout::top_down(Align::Min), |ui| {
            ui.set_width(left_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            left(&mut *state, ui);
        });
        ui.allocate_ui_with_layout(vec2(right_w, height), Layout::top_down(Align::Min), |ui| {
            ui.set_width(right_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            right(&mut *state, ui);
        });
    });
}

pub(super) fn tile(ui: &mut egui::Ui, value: &mut bool, icon: Icon, title: &str, desc: &str) {
    let acc = theme::accent(ui);
    let on = *value;
    let border = if on { acc.alpha(115) } else { Color32::TRANSPARENT };
    let frame = egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(theme::radius(12))
        .inner_margin(egui::Margin::same(15))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(106.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let glyph = Rect::from_min_size(row.min, vec2(26.0, 26.0));
            icons::paint(ui.painter(), glyph, icon, if on { acc.base } else { DIM });
            let switch = Rect::from_min_size(pos2(row.right() - 32.0, row.center().y - 9.0), vec2(32.0, 18.0));
            widgets::paint_switch(ui.painter(), switch, on, acc);
            ui.add_space(6.0);
            ui.label(RichText::new(title).font(theme::head(14.0)).color(TEXT));
            ui.label(small(desc));
        });
    if ui.interact(frame.response.rect, ui.id().with(("tile", title)), Sense::click()).clicked() {
        *value = !on;
    }
}

pub(super) fn action_row(ui: &mut egui::Ui, icon: Icon, title: &str, desc: &str, danger: bool, buttons: impl FnOnce(&mut egui::Ui)) {
    let acc = theme::accent(ui);
    let (stroke, tint) = if danger { (ERR.gamma_multiply(0.35), ERR) } else { (Color32::TRANSPARENT, acc.base) };
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(theme::radius(12))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(36.0);
                let (glyph, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                icons::paint(ui.painter(), glyph, icon, tint);
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    buttons(ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(title).color(TEXT));
                            ui.add(egui::Label::new(small(desc)).truncate());
                        });
                    });
                });
            });
        });
}

pub(super) fn key_row(ui: &mut egui::Ui, keys: &str, what: &str) {
    let acc = theme::accent(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let galley = ui.painter().layout_no_wrap(keys.to_string(), FontId::monospace(11.0), acc.hover);
            let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 6.0), Sense::hover());
            ui.painter().rect_filled(rect, theme::radius(5), RAISED);
            ui.painter().galley(rect.min + vec2(6.0, 3.0), galley, acc.hover);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(what).size(12.0).color(TEXT)).truncate());
            });
        });
    });
}

pub(super) fn path_panel(ui: &mut egui::Ui, title: &str, desc: &str, value: &mut String, in_use: &str, buttons: impl FnOnce(&mut egui::Ui), warning: &str) {
    path_panel_hint(ui, title, desc, value, in_use, "default", buttons, warning);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn path_panel_hint(ui: &mut egui::Ui, title: &str, desc: &str, value: &mut String, in_use: &str, hint: &str, buttons: impl FnOnce(&mut egui::Ui), warning: &str) {
    widgets::panel(ui, "", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(theme::head(13.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(small(desc)));
        });
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
            buttons(ui);
            ui.visuals_mut().extreme_bg_color = RAISED;
            ui.add(
                egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(ui.available_width() - 20.0)
                    .margin(egui::Margin::symmetric(10, 6)),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(small("In use:"));
            ui.label(RichText::new(in_use).monospace().size(11.0).color(DIM));
        });
        if !warning.is_empty() {
            ui.label(RichText::new(warning).small().color(WARN));
        }
    });
}

pub(super) fn swatch(ui: &mut egui::Ui, name: &str, color: Color32, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(rect, theme::radius(9), RAISED);
    }
    let dot = pos2(rect.center().x, rect.top() + 20.0);
    p.circle_filled(dot, 12.0, color);
    if on {
        p.circle_stroke(dot, 15.0, Stroke::new(2.0, TEXT));
    }
    p.text(pos2(rect.center().x, rect.bottom() - 8.0), egui::Align2::CENTER_CENTER, name, FontId::proportional(11.0), if on { TEXT } else { DIM });
    resp.clicked()
}
