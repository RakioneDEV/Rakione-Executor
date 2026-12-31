// SPDX-License-Identifier: AGPL-3.0-or-later
use super::modern::theme::{self, TEXT};
use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self, Align2, Color32, FontId, LayerId, Mesh, Order, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2, lerp, pos2, vec2,
};
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

const SHOWN: Duration = Duration::from_millis(600);
const FLOOD: f32 = 0.4;
const BURN: f32 = 0.65;

const LOGO: &[u8] = include_bytes!("../../../assets/logo.png");
const LEATHER: &[u8] = include_bytes!("../../../assets/leather.png");
const LOGO_WIDTH: f32 = 300.0;
const LEATHER_TILE: f32 = 128.0;
const EMBER: Color32 = Color32::from_rgb(245, 124, 42);

pub struct Loading {
    started: Instant,
    leaving: Option<Instant>,
    logo: TextureHandle,
    leather: TextureHandle,
}

impl Loading {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            started: Instant::now(),
            leaving: None,
            logo: ctx.load_texture("rakione-logo", decode(LOGO), TextureOptions::LINEAR),
            leather: ctx.load_texture("rakione-leather", decode(LEATHER), TextureOptions::LINEAR_REPEAT),
        }
    }

    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    pub fn wait(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.scene(ui.painter(), ui.max_rect()));
        if self.started.elapsed() >= SHOWN {
            self.leaving = Some(Instant::now());
        }
        ui.ctx().request_repaint();
    }

    pub fn reveal(&self, ctx: &egui::Context, area: Rect) -> bool {
        let Some(leaving) = self.leaving else { return false };
        if leaving.elapsed().as_secs_f32() >= FLOOD + BURN {
            return true;
        }
        self.scene(&ctx.layer_painter(LayerId::new(Order::Debug, egui::Id::new("rakione-loading"))), area);
        ctx.request_repaint();
        false
    }

    fn scene(&self, p: &Painter, area: Rect) {
        let (at, k) = layout(area);
        let size = self.logo.size_vec2();
        let logo = Rect::from_center_size(at(100.0), size * (LOGO_WIDTH * k / size.x));
        let light = Light::new(area, logo, self.leaving);
        light.leather(p, area, &self.leather);
        light.logo(p, logo, &self.logo);

        let words = self.leaving.map_or(1.0, |l| 1.0 - smoothstep(0.0, 0.2, l.elapsed().as_secs_f32()));
        if words > 0.0 {
            let line = |y: f32, text: &str, font: FontId, color: Color32| {
                p.text(at(y), Align2::CENTER_CENTER, text, font, color.gamma_multiply(words));
            };
            line(256.0, "Waiting for UI...", theme::head(15.0), TEXT);
            spinner(p, at(314.0), 10.0 * k, self.started.elapsed().as_secs_f32(), words);
        }
    }
}

pub fn backdrop(p: &Painter, area: Rect) {
    let id = egui::Id::new("rakione-backdrop");
    let ctx = p.ctx();
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let texture = ctx.load_texture("rakione-leather", decode(LEATHER), TextureOptions::LINEAR_REPEAT);
        ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    });
    let light = Light { center: pos2(area.center().x - 110.0, area.top() + 90.0), unit: 420.0, edge: 0.3, burnt: None };
    let mut faded = p.clone();
    faded.multiply_opacity(0.6);
    light.leather(&faded, area, &texture);
}

fn layout(area: Rect) -> (impl Fn(f32) -> Pos2, f32) {
    let k = (area.height() / 400.0).min(1.0);
    let center = area.center();
    (move |y: f32| pos2(center.x, center.y + (y - 180.0) * k), k)
}

fn decode(png: &[u8]) -> egui::ColorImage {
    let image = eframe::icon_data::from_png_bytes(png).expect("embedded PNG is valid");
    egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba)
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let u = ((x - from) / (to - from)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

struct Light {
    center: Pos2,
    unit: f32,
    edge: f32,
    burnt: Option<f32>,
}

impl Light {
    const SOFT: f32 = 0.16;
    const WAITING: f32 = 0.08;

    fn new(area: Rect, logo: Rect, leaving: Option<Instant>) -> Self {
        let mut light = Self { center: logo.center(), unit: logo.width(), edge: Self::WAITING, burnt: None };
        if let Some(leaving) = leaving {
            let since = leaving.elapsed().as_secs_f32();
            let first = light.across(area.left_bottom()) - Self::SOFT;
            let last = light.across(area.right_top()) + Self::SOFT;
            light.edge = lerp(light.edge..=last, smoothstep(0.0, FLOOD, since));
            let burning = since - FLOOD;
            light.burnt = (burning > 0.0).then(|| lerp(first..=last, smoothstep(0.0, BURN, burning)));
        }
        light
    }

    fn across(&self, pos: Pos2) -> f32 {
        let d = (pos - self.center) / self.unit;
        d.x - d.y * 0.8
    }

    fn at(&self, pos: Pos2) -> f32 {
        1.0 - smoothstep(self.edge - Self::SOFT, self.edge + Self::SOFT, self.across(pos))
    }

    fn burn(&self, pos: Pos2, rgb: [f32; 3]) -> Color32 {
        let (mut left, mut glow) = (1.0, 0.0);
        if let Some(burnt) = self.burnt {
            let d = self.across(pos) - burnt;
            left = smoothstep(-Self::SOFT, Self::SOFT, d);
            glow = (-(d / 0.14) * (d / 0.14)).exp();
        }
        let ember = [EMBER.r(), EMBER.g(), EMBER.b()];
        let [r, g, b] = std::array::from_fn(|i| (rgb[i] * left + f32::from(ember[i]) * glow) as u8);
        Color32::from_rgba_premultiplied(r, g, b, (255.0 * left) as u8)
    }

    fn leather(&self, p: &Painter, area: Rect, texture: &TextureHandle) {
        let uv = Rect::from_min_size(Pos2::ZERO, area.size() / LEATHER_TILE);
        shaded(p, area, texture, uv, |pos| {
            let far = (pos - area.min).length() / area.size().length();
            let near = (1.0 - far / 0.6).max(0.0);
            let level = 14.0 + self.at(pos) * (34.0 + 110.0 * near * near);
            self.burn(pos, [level, level * 0.97, level * 0.95])
        });
    }

    fn logo(&self, p: &Painter, rect: Rect, texture: &TextureHandle) {
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        shaded(p, rect, texture, uv, |pos| self.burn(pos, [51.0 + 204.0 * self.at(pos); 3]));
    }
}

fn shaded(p: &Painter, rect: Rect, texture: &TextureHandle, uv: Rect, tint: impl Fn(Pos2) -> Color32) {
    const CELL: f32 = 12.0;
    let cols = (rect.width() / CELL).ceil().max(1.0) as u32;
    let rows = (rect.height() / CELL).ceil().max(1.0) as u32;
    let mut mesh = Mesh::with_texture(texture.id());
    for row in 0..=rows {
        for col in 0..=cols {
            let f = vec2(col as f32 / cols as f32, row as f32 / rows as f32);
            let pos = rect.lerp_inside(f);
            mesh.vertices.push(Vertex { pos, uv: uv.lerp_inside(f), color: tint(pos) });
            if row < rows && col < cols {
                let i = row * (cols + 1) + col;
                let below = i + cols + 1;
                mesh.add_triangle(i, i + 1, below);
                mesh.add_triangle(i + 1, below, below + 1);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

fn spinner(p: &Painter, center: Pos2, radius: f32, t: f32, opacity: f32) {
    const SEGMENTS: usize = 32;
    const ARC: f32 = 0.75 * TAU;
    let head = (t * 1.1).fract() * TAU;
    let point = |i: usize| center + radius * Vec2::angled(head - ARC + ARC * i as f32 / SEGMENTS as f32);
    for i in 0..SEGMENTS {
        let color = EMBER.gamma_multiply(opacity * (i + 1) as f32 / SEGMENTS as f32);
        p.line_segment([point(i), point(i + 1)], Stroke::new(2.0, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_images_decode() {
        assert_eq!(decode(LOGO).size[0], 600);
        assert_eq!(decode(LEATHER).size, [256, 256]);
    }
}
