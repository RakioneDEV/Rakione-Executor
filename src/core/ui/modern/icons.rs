// SPDX-License-Identifier: AGPL-3.0-or-later
use super::theme::{self, DIM, RAISED, TEXT};
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Editor,
    Library,
    Console,
    History,
    Settings,
    Plus,
    Close,
    Play,
    Save,
    Search,
    Folder,
    File,
    Star,
    Pin,
    ChevronRight,
    ChevronDown,
    Trash,
    Copy,
    Refresh,
    Wrap,
    Pause,
    Clear,
    Import,
    Info,
    Wrench,
    Keyboard,
    Mcp,
}

fn p(c: Pos2, u: f32, x: f32, y: f32) -> Pos2 {
    pos2(c.x + x * u, c.y + y * u)
}

fn poly(painter: &Painter, pts: Vec<Pos2>, s: Stroke) {
    painter.add(Shape::line(pts, s));
}

fn closed(painter: &Painter, pts: Vec<Pos2>, s: Stroke) {
    painter.add(Shape::closed_line(pts, s));
}

fn outline(painter: &Painter, rect: Rect, r: u8, s: Stroke) {
    painter.rect_stroke(rect, theme::radius(r), s, egui::StrokeKind::Inside);
}

fn path(painter: &Painter, c: Pos2, u: f32, s: Stroke, pts: &[(f32, f32)]) {
    poly(painter, pts.iter().map(|&(x, y)| p(c, u, x - 8.0, y - 8.0)).collect(), s);
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let u = rect.width().min(rect.height()) / 16.0;
    let s = Stroke::new((1.3 * u).max(1.0), color);
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], s);
    };
    match icon {
        Icon::Home => {
            path(painter, c, u, s, &[(3.0, 7.5), (8.0, 3.0), (13.0, 7.5), (13.0, 13.0), (3.0, 13.0), (3.0, 7.5)]);
        }
        Icon::Editor => {
            path(painter, c, u, s, &[(5.0, 5.0), (2.0, 8.0), (5.0, 11.0)]);
            path(painter, c, u, s, &[(11.0, 5.0), (14.0, 8.0), (11.0, 11.0)]);
            path(painter, c, u, s, &[(9.0, 3.5), (7.0, 12.5)]);
        }
        Icon::Library => {
            path(painter, c, u, s, &[(3.0, 3.0), (3.0, 13.0)]);
            path(painter, c, u, s, &[(6.0, 3.0), (6.0, 13.0)]);
            path(painter, c, u, s, &[(9.0, 3.5), (13.0, 12.5)]);
        }
        Icon::Console => {
            path(painter, c, u, s, &[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0), (2.0, 3.0)]);
            path(painter, c, u, s, &[(4.5, 6.0), (6.5, 8.0), (4.5, 10.0)]);
            path(painter, c, u, s, &[(8.5, 10.0), (11.5, 10.0)]);
        }
        Icon::History => {
            painter.circle_stroke(c, 6.5 * u, s);
            poly(painter, vec![p(c, u, 0.0, -3.5), p(c, u, 0.0, 0.0), p(c, u, 3.0, 1.5)], s);
        }
        Icon::Settings => {
            path(painter, c, u, s, &[(2.0, 5.0), (14.0, 5.0)]);
            path(painter, c, u, s, &[(2.0, 11.0), (14.0, 11.0)]);
            path(painter, c, u, s, &[(6.0, 3.0), (6.0, 7.0)]);
            path(painter, c, u, s, &[(10.0, 9.0), (10.0, 13.0)]);
        }
        Icon::Plus => {
            line(p(c, u, -5.5, 0.0), p(c, u, 5.5, 0.0));
            line(p(c, u, 0.0, -5.5), p(c, u, 0.0, 5.5));
        }
        Icon::Close => {
            line(p(c, u, -4.0, -4.0), p(c, u, 4.0, 4.0));
            line(p(c, u, -4.0, 4.0), p(c, u, 4.0, -4.0));
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![p(c, u, -3.5, -5.5), p(c, u, 5.5, 0.0), p(c, u, -3.5, 5.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Save => {
            outline(painter, Rect::from_center_size(c, vec2(12.0 * u, 12.0 * u)), 2, s);
            outline(painter, Rect::from_min_size(p(c, u, -3.5, -6.0), vec2(7.0 * u, 4.0 * u)), 0, s);
            line(p(c, u, -3.0, 2.0), p(c, u, 3.0, 2.0));
        }
        Icon::Search => {
            painter.circle_stroke(p(c, u, -1.5, -1.5), 4.5 * u, s);
            line(p(c, u, 1.8, 1.8), p(c, u, 6.0, 6.0));
        }
        Icon::Folder => {
            closed(
                painter,
                vec![
                    p(c, u, -7.0, -4.5),
                    p(c, u, -2.5, -4.5),
                    p(c, u, -1.0, -2.5),
                    p(c, u, 7.0, -2.5),
                    p(c, u, 7.0, 5.0),
                    p(c, u, -7.0, 5.0),
                ],
                s,
            );
        }
        Icon::File => {
            poly(
                painter,
                vec![
                    p(c, u, 1.5, -7.0),
                    p(c, u, -5.0, -7.0),
                    p(c, u, -5.0, 7.0),
                    p(c, u, 5.0, 7.0),
                    p(c, u, 5.0, -3.5),
                    p(c, u, 1.5, -7.0),
                    p(c, u, 1.5, -3.5),
                    p(c, u, 5.0, -3.5),
                ],
                s,
            );
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 7.0 } else { 3.0 };
                pts.push(p(c, u, a.cos() * r, a.sin() * r));
            }
            closed(painter, pts, s);
        }
        Icon::Pin => {
            painter.circle_stroke(p(c, u, 0.0, -2.5), 3.5 * u, s);
            line(p(c, u, 0.0, 1.0), p(c, u, 0.0, 7.0));
        }
        Icon::ChevronRight => {
            poly(painter, vec![p(c, u, -2.0, -4.0), p(c, u, 2.5, 0.0), p(c, u, -2.0, 4.0)], s);
        }
        Icon::ChevronDown => {
            poly(painter, vec![p(c, u, -4.0, -2.0), p(c, u, 0.0, 2.5), p(c, u, 4.0, -2.0)], s);
        }
        Icon::Trash => {
            line(p(c, u, -6.0, -4.0), p(c, u, 6.0, -4.0));
            poly(
                painter,
                vec![p(c, u, -2.0, -4.0), p(c, u, -2.0, -6.0), p(c, u, 2.0, -6.0), p(c, u, 2.0, -4.0)],
                s,
            );
            poly(
                painter,
                vec![p(c, u, -4.5, -4.0), p(c, u, -4.0, 6.5), p(c, u, 4.0, 6.5), p(c, u, 4.5, -4.0)],
                s,
            );
        }
        Icon::Copy => {
            outline(painter, Rect::from_min_size(p(c, u, -2.0, -2.0), vec2(8.0 * u, 8.0 * u)), 1, s);
            poly(
                painter,
                vec![p(c, u, -4.0, 3.0), p(c, u, -6.0, 3.0), p(c, u, -6.0, -6.0), p(c, u, 3.0, -6.0), p(c, u, 3.0, -4.0)],
                s,
            );
        }
        Icon::Refresh => {
            let mut pts = Vec::new();
            for i in 0..=14 {
                let a = 0.6 + i as f32 * 0.38;
                pts.push(p(c, u, a.cos() * 5.5, a.sin() * 5.5));
            }
            poly(painter, pts, s);
            poly(painter, vec![p(c, u, 5.0, -6.0), p(c, u, 4.8, -2.2), p(c, u, 1.2, -2.8)], s);
        }
        Icon::Wrap => {
            line(p(c, u, -6.0, -4.0), p(c, u, 6.0, -4.0));
            poly(
                painter,
                vec![p(c, u, -6.0, 0.0), p(c, u, 4.0, 0.0), p(c, u, 6.0, 2.0), p(c, u, 4.0, 4.0), p(c, u, 0.0, 4.0)],
                s,
            );
            line(p(c, u, 1.5, 2.5), p(c, u, 0.0, 4.0));
            line(p(c, u, 1.5, 5.5), p(c, u, 0.0, 4.0));
        }
        Icon::Pause => {
            for x in [-4.0, 1.0] {
                painter.rect_filled(
                    Rect::from_min_size(p(c, u, x, -5.0), vec2(3.0 * u, 10.0 * u)),
                    theme::radius(1),
                    color,
                );
            }
        }
        Icon::Clear => {
            painter.circle_stroke(c, 6.0 * u, s);
            line(p(c, u, -3.0, -3.0), p(c, u, 3.0, 3.0));
            line(p(c, u, -3.0, 3.0), p(c, u, 3.0, -3.0));
        }
        Icon::Info => {
            painter.circle_stroke(c, 6.5 * u, s);
            path(painter, c, u, s, &[(8.0, 7.0), (8.0, 11.0)]);
            path(painter, c, u, s, &[(8.0, 4.6), (8.0, 5.4)]);
        }
        Icon::Wrench => {
            path(painter, c, u, s, &[(10.0, 2.0), (8.0, 3.0), (7.0, 5.0), (7.0, 7.0), (2.5, 11.5), (4.5, 13.5), (9.0, 9.0), (11.0, 9.0), (13.0, 8.0), (14.0, 6.0), (14.0, 4.5), (11.5, 6.5), (9.5, 4.5), (12.0, 2.0), (10.0, 2.0)]);
        }
        Icon::Keyboard => {
            path(painter, c, u, s, &[(1.5, 4.0), (14.5, 4.0), (14.5, 12.0), (1.5, 12.0), (1.5, 4.0)]);
            for x in [4.0, 7.0, 10.0] {
                path(painter, c, u, s, &[(x, 6.5), (x + 1.0, 6.5)]);
            }
            path(painter, c, u, s, &[(5.0, 9.5), (11.0, 9.5)]);
        }
        Icon::Import => {
            line(p(c, u, 0.0, -6.0), p(c, u, 0.0, 3.0));
            poly(painter, vec![p(c, u, -3.5, 0.0), p(c, u, 0.0, 3.5), p(c, u, 3.5, 0.0)], s);
            poly(painter, vec![p(c, u, -6.0, 3.0), p(c, u, -6.0, 6.5), p(c, u, 6.0, 6.5), p(c, u, 6.0, 3.0)], s);
        }
        Icon::Mcp => {
            painter.circle_stroke(p(c, u, 0.0, 0.0), 2.4 * u, s);
            for (x, y) in [(-5.5, -4.0), (5.5, -4.0), (-5.5, 4.0), (5.5, 4.0)] {
                painter.circle_stroke(p(c, u, x, y), 1.8 * u, s);
                line(p(c, u, x * 0.68, y * 0.68), p(c, u, x * 0.32, y * 0.32));
            }
        }
    }
}

pub fn button(ui: &mut egui::Ui, icon: Icon, tip: &str) -> Response {
    toggle(ui, icon, false, tip)
}

pub fn toggle(ui: &mut egui::Ui, icon: Icon, on: bool, tip: &str) -> Response {
    let side = ui.spacing().interact_size.y.max(22.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    if ui.is_rect_visible(rect) {
        let acc = theme::accent(ui);
        let enabled = ui.is_enabled();
        if on {
            ui.painter().rect_filled(rect, theme::radius(4), acc.muted);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, theme::radius(4), RAISED);
        }
        let color = if !enabled {
            DIM.gamma_multiply(0.5)
        } else if on {
            acc.base
        } else if resp.hovered() {
            TEXT
        } else {
            DIM
        };
        paint(ui.painter(), rect.shrink(side * 0.2), icon, color);
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}
