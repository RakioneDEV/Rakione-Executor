// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::functions::drawing::drawing::{Kind, Object, Value};

pub const FLOATS_PER_VERTEX: usize = 6;

type P = (f32, f32);
type Rgba = [f32; 4];

#[derive(Default)]
pub struct Batch {
    pub verts: Vec<f32>,
    pub skipped_images: usize,
}

impl Batch {
    fn push(&mut self, p: P, c: Rgba) {
        self.verts.extend_from_slice(&[p.0, p.1, c[0], c[1], c[2], c[3]]);
    }
    fn tri(&mut self, a: P, b: P, c: P, col: Rgba) {
        self.push(a, col);
        self.push(b, col);
        self.push(c, col);
    }
    fn quad(&mut self, a: P, b: P, c: P, d: P, col: Rgba) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: Rgba) {
        self.quad((x, y), (x + w, y), (x + w, y + h), (x, y + h), col);
    }
    fn line(&mut self, a: P, b: P, thick: f32, col: Rgba) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            return;
        }
        let h = thick.max(1.0) / 2.0;
        let (nx, ny) = (-dy / len * h, dx / len * h);
        self.quad(
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
            col,
        );
    }
    fn polygon_outline(&mut self, pts: &[P], thick: f32, col: Rgba) {
        for i in 0..pts.len() {
            let next = pts.get((i + 1) % pts.len()).copied();
            if let (Some(&a), Some(b)) = (pts.get(i), next) {
                self.line(a, b, thick, col);
            }
        }
    }
    fn polygon_fill(&mut self, pts: &[P], col: Rgba) {
        if let Some(&first) = pts.first() {
            for w in pts.windows(2).skip(1) {
                if let [b, c] = *w {
                    self.tri(first, b, c, col);
                }
            }
        }
    }
}

fn num(o: &Object, k: &str, default: f64) -> f64 {
    match o.get(k) {
        Some(Value::Num(n)) => *n,
        _ => default,
    }
}
fn flag(o: &Object, k: &str) -> bool {
    matches!(o.get(k), Some(Value::Bool(true)))
}
fn vec2(o: &Object, k: &str) -> P {
    match o.get(k) {
        Some(Value::Vec2(x, y)) => (*x as f32, *y as f32),
        _ => (0.0, 0.0),
    }
}
fn color(o: &Object, k: &str, alpha: f32) -> Rgba {
    match o.get(k) {
        Some(Value::Color(r, g, b)) => [*r, *g, *b, alpha],
        _ => [0.0, 0.0, 0.0, alpha],
    }
}

pub fn build(snapshot: &[(u64, Object)]) -> Batch {
    let mut b = Batch::default();
    for (_, o) in snapshot {
        let alpha = num(o, "Transparency", 1.0).clamp(0.0, 1.0) as f32;
        let col = color(o, "Color", alpha);
        let thick = num(o, "Thickness", 1.0) as f32;
        let filled = flag(o, "Filled");
        match o.kind {
            Kind::Line => b.line(vec2(o, "From"), vec2(o, "To"), thick, col),
            Kind::Square => {
                let (x, y) = vec2(o, "Position");
                let (w, h) = vec2(o, "Size");
                if filled {
                    b.rect(x, y, w, h, col);
                } else {
                    let t = thick.max(1.0);
                    let e = t / 2.0;
                    b.rect(x - e, y - e, w + t, t, col);
                    b.rect(x - e, y + h - e, w + t, t, col);
                    if h > t {
                        b.rect(x - e, y + e, t, h - t, col);
                        b.rect(x + w - e, y + e, t, h - t, col);
                    }
                }
            }
            Kind::Circle => {
                let (cx, cy) = vec2(o, "Position");
                let r = num(o, "Radius", 0.0) as f32;
                let n = (num(o, "NumSides", 32.0) as i64).clamp(3, 128) as usize;
                let pts: Vec<P> = (0..n)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / n as f32;
                        (cx + r * a.cos(), cy + r * a.sin())
                    })
                    .collect();
                if filled {
                    b.polygon_fill(&pts, col);
                } else {
                    b.polygon_outline(&pts, thick, col);
                }
            }
            Kind::Triangle | Kind::Quad => {
                let mut pts = vec![vec2(o, "PointA"), vec2(o, "PointB"), vec2(o, "PointC")];
                if o.kind == Kind::Quad {
                    pts.push(vec2(o, "PointD"));
                }
                if filled {
                    b.polygon_fill(&pts, col);
                } else {
                    b.polygon_outline(&pts, thick, col);
                }
            }
            Kind::Text => {
                let text = match o.get("Text") {
                    Some(Value::Str(s)) => s.as_str(),
                    _ => "",
                };
                let size = (num(o, "Size", 16.0) as f32).max(1.0);
                let pos = vec2(o, "Position");
                let center = flag(o, "Center");
                if flag(o, "Outline") {
                    let oc = color(o, "OutlineColor", alpha);
                    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                        draw_text(&mut b, text, (pos.0 + dx, pos.1 + dy), size, center, oc);
                    }
                }
                draw_text(&mut b, text, pos, size, center, col);
            }
            Kind::Image => b.skipped_images += 1,
        }
    }
    b
}

pub fn text_bounds(text: &str, size: f32) -> (f32, f32) {
    let widest = text.split('\n').map(|l| l.chars().count()).max().unwrap_or(0);
    let extra_lines = text.matches('\n').count();
    (widest as f32 * 6.0 * size / 7.0, size + size * 1.25 * extra_lines as f32)
}

fn draw_text(b: &mut Batch, text: &str, pos: P, size: f32, center: bool, col: Rgba) {
    let s = size / 7.0;
    let line_h = size * 1.25;
    let total_h = text_bounds(text, size).1;
    for (li, line) in text.split('\n').enumerate() {
        let w = line.chars().count() as f32 * 6.0 * s;
        let mut x = if center { pos.0 - w / 2.0 } else { pos.0 };
        let y = pos.1 + li as f32 * line_h - if center { total_h / 2.0 } else { 0.0 };
        for ch in line.chars() {
            for (cx, bits) in glyph(ch).iter().enumerate() {
                for row in 0..7 {
                    if bits >> row & 1 == 1 {
                        b.rect(x + cx as f32 * s, y + row as f32 * s, s, s, col);
                    }
                }
            }
            x += 6.0 * s;
        }
    }
}

fn glyph(c: char) -> [u8; 5] {
    let i = match c as u32 {
        32..=126 => c as usize - 32,
        _ => '?' as usize - 32,
    };
    FONT.get(i).copied().unwrap_or([0; 5])
}

#[rustfmt::skip]
const FONT: [[u8; 5]; 95] = [
    [0x00,0x00,0x00,0x00,0x00],[0x00,0x00,0x5F,0x00,0x00],[0x00,0x07,0x00,0x07,0x00],[0x14,0x7F,0x14,0x7F,0x14],
    [0x24,0x2A,0x7F,0x2A,0x12],[0x23,0x13,0x08,0x64,0x62],[0x36,0x49,0x55,0x22,0x50],[0x00,0x05,0x03,0x00,0x00],
    [0x00,0x1C,0x22,0x41,0x00],[0x00,0x41,0x22,0x1C,0x00],[0x14,0x08,0x3E,0x08,0x14],[0x08,0x08,0x3E,0x08,0x08],
    [0x00,0x50,0x30,0x00,0x00],[0x08,0x08,0x08,0x08,0x08],[0x00,0x60,0x60,0x00,0x00],[0x20,0x10,0x08,0x04,0x02],
    [0x3E,0x51,0x49,0x45,0x3E],[0x00,0x42,0x7F,0x40,0x00],[0x42,0x61,0x51,0x49,0x46],[0x21,0x41,0x45,0x4B,0x31],
    [0x18,0x14,0x12,0x7F,0x10],[0x27,0x45,0x45,0x45,0x39],[0x3C,0x4A,0x49,0x49,0x30],[0x01,0x71,0x09,0x05,0x03],
    [0x36,0x49,0x49,0x49,0x36],[0x06,0x49,0x49,0x29,0x1E],[0x00,0x36,0x36,0x00,0x00],[0x00,0x56,0x36,0x00,0x00],
    [0x08,0x14,0x22,0x41,0x00],[0x14,0x14,0x14,0x14,0x14],[0x00,0x41,0x22,0x14,0x08],[0x02,0x01,0x51,0x09,0x06],
    [0x32,0x49,0x79,0x41,0x3E],[0x7E,0x11,0x11,0x11,0x7E],[0x7F,0x49,0x49,0x49,0x36],[0x3E,0x41,0x41,0x41,0x22],
    [0x7F,0x41,0x41,0x22,0x1C],[0x7F,0x49,0x49,0x49,0x41],[0x7F,0x09,0x09,0x09,0x01],[0x3E,0x41,0x49,0x49,0x7A],
    [0x7F,0x08,0x08,0x08,0x7F],[0x00,0x41,0x7F,0x41,0x00],[0x20,0x40,0x41,0x3F,0x01],[0x7F,0x08,0x14,0x22,0x41],
    [0x7F,0x40,0x40,0x40,0x40],[0x7F,0x02,0x0C,0x02,0x7F],[0x7F,0x04,0x08,0x10,0x7F],[0x3E,0x41,0x41,0x41,0x3E],
    [0x7F,0x09,0x09,0x09,0x06],[0x3E,0x41,0x51,0x21,0x5E],[0x7F,0x09,0x19,0x29,0x46],[0x46,0x49,0x49,0x49,0x31],
    [0x01,0x01,0x7F,0x01,0x01],[0x3F,0x40,0x40,0x40,0x3F],[0x1F,0x20,0x40,0x20,0x1F],[0x3F,0x40,0x38,0x40,0x3F],
    [0x63,0x14,0x08,0x14,0x63],[0x07,0x08,0x70,0x08,0x07],[0x61,0x51,0x49,0x45,0x43],[0x00,0x7F,0x41,0x41,0x00],
    [0x02,0x04,0x08,0x10,0x20],[0x00,0x41,0x41,0x7F,0x00],[0x04,0x02,0x01,0x02,0x04],[0x40,0x40,0x40,0x40,0x40],
    [0x00,0x01,0x02,0x04,0x00],[0x20,0x54,0x54,0x54,0x78],[0x7F,0x48,0x44,0x44,0x38],[0x38,0x44,0x44,0x44,0x20],
    [0x38,0x44,0x44,0x48,0x7F],[0x38,0x54,0x54,0x54,0x18],[0x08,0x7E,0x09,0x01,0x02],[0x0C,0x52,0x52,0x52,0x3E],
    [0x7F,0x08,0x04,0x04,0x78],[0x00,0x44,0x7D,0x40,0x00],[0x20,0x40,0x44,0x3D,0x00],[0x7F,0x10,0x28,0x44,0x00],
    [0x00,0x41,0x7F,0x40,0x00],[0x7C,0x04,0x18,0x04,0x78],[0x7C,0x08,0x04,0x04,0x78],[0x38,0x44,0x44,0x44,0x38],
    [0x7C,0x14,0x14,0x14,0x08],[0x08,0x14,0x14,0x18,0x7C],[0x7C,0x08,0x04,0x04,0x08],[0x48,0x54,0x54,0x54,0x20],
    [0x04,0x3F,0x44,0x40,0x20],[0x3C,0x40,0x40,0x20,0x7C],[0x1C,0x20,0x40,0x20,0x1C],[0x3C,0x40,0x30,0x40,0x3C],
    [0x44,0x28,0x10,0x28,0x44],[0x0C,0x50,0x50,0x50,0x3C],[0x44,0x64,0x54,0x4C,0x44],[0x00,0x08,0x36,0x41,0x00],
    [0x00,0x00,0x7F,0x00,0x00],[0x00,0x41,0x36,0x08,0x00],[0x10,0x08,0x08,0x10,0x08],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::functions::drawing::drawing::Store;

    fn snap(s: &Store) -> Vec<(u64, Object)> {
        s.snapshot()
    }
    fn nverts(b: &Batch) -> usize {
        b.verts.len() / FLOATS_PER_VERTEX
    }

    #[test]
    fn font_table_is_complete_and_sane() {
        assert_eq!(FONT.len(), 95);
        assert_eq!(glyph(' '), [0; 5]);
        assert_ne!(glyph('A'), [0; 5]);
        assert_eq!(glyph('\u{1F600}'), glyph('?'), "non-ASCII falls back to ?");
    }

    #[test]
    fn primitives_tessellate() {
        let mut s = Store::default();
        let line = s.create(Kind::Line);
        s.set(line, "Visible", Value::Bool(true)).unwrap();
        s.set(line, "To", Value::Vec2(10.0, 0.0)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 6, "line = one quad");
        s.destroy(line);

        let sq = s.create(Kind::Square);
        s.set(sq, "Visible", Value::Bool(true)).unwrap();
        s.set(sq, "Size", Value::Vec2(10.0, 10.0)).unwrap();
        s.set(sq, "Filled", Value::Bool(true)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 6, "filled square = two triangles");
        s.set(sq, "Filled", Value::Bool(false)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 24, "outline = four rects");
        s.destroy(sq);

        let c = s.create(Kind::Circle);
        s.set(c, "Visible", Value::Bool(true)).unwrap();
        s.set(c, "Radius", Value::Num(5.0)).unwrap();
        s.set(c, "NumSides", Value::Num(8.0)).unwrap();
        s.set(c, "Filled", Value::Bool(true)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 6 * 3, "fan of n-2 triangles");
        s.destroy(c);

        let t = s.create(Kind::Triangle);
        s.set(t, "Visible", Value::Bool(true)).unwrap();
        s.set(t, "PointB", Value::Vec2(4.0, 0.0)).unwrap();
        s.set(t, "PointC", Value::Vec2(0.0, 4.0)).unwrap();
        s.set(t, "Filled", Value::Bool(true)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 3);
    }

    #[test]
    fn text_alpha_outline_and_images() {
        let mut s = Store::default();
        let t = s.create(Kind::Text);
        s.set(t, "Visible", Value::Bool(true)).unwrap();
        s.set(t, "Text", Value::Str("A".into())).unwrap();
        s.set(t, "Transparency", Value::Num(0.5)).unwrap();
        let plain = build(&snap(&s));
        assert!(nverts(&plain) > 0 && nverts(&plain) % 6 == 0);
        assert_eq!(plain.verts[5], 0.5, "alpha comes from Transparency");
        s.set(t, "Outline", Value::Bool(true)).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), nverts(&plain) * 5, "4 outline copies + text");
        s.set(t, "Text", Value::Str(" ".into())).unwrap();
        assert_eq!(nverts(&build(&snap(&s))), 0, "blank glyph draws nothing");

        let i = s.create(Kind::Image);
        s.set(i, "Visible", Value::Bool(true)).unwrap();
        let b = build(&snap(&s));
        assert_eq!(b.skipped_images, 1);
    }
}
