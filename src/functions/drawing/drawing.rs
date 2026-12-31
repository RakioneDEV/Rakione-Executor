// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashMap;
use std::sync::Mutex;

use crate::functions::drawing::overlay_geom::text_bounds;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Text,
    Square,
    Circle,
    Triangle,
    Quad,
    Image,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Kind> {
        Some(match name {
            "Line" => Kind::Line,
            "Text" => Kind::Text,
            "Square" => Kind::Square,
            "Circle" => Kind::Circle,
            "Triangle" => Kind::Triangle,
            "Quad" => Kind::Quad,
            "Image" => Kind::Image,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Num(f64),
    Str(String),
    Vec2(f64, f64),
    Color(f32, f32, f32),
}

#[derive(Debug, PartialEq, Eq)]
pub enum DrawError {
    NoSuchObject,
    NoSuchProperty,
    TypeMismatch,
}

fn defaults(kind: Kind) -> Vec<(&'static str, Value)> {
    use Value::*;
    let v0 = || Vec2(0.0, 0.0);
    let mut p = vec![
        ("Visible", Bool(false)),
        ("ZIndex", Num(0.0)),
        ("Transparency", Num(1.0)),
        ("Color", Color(0.0, 0.0, 0.0)),
    ];
    match kind {
        Kind::Line => p.extend([("From", v0()), ("To", v0()), ("Thickness", Num(1.0))]),
        Kind::Text => p.extend([
            ("Text", Str(String::new())),
            ("Size", Num(16.0)),
            ("Font", Num(0.0)),
            ("Center", Bool(false)),
            ("Outline", Bool(false)),
            ("OutlineColor", Color(0.0, 0.0, 0.0)),
            ("Position", v0()),
        ]),
        Kind::Square => p.extend([
            ("Size", v0()),
            ("Position", v0()),
            ("Thickness", Num(1.0)),
            ("Filled", Bool(false)),
        ]),
        Kind::Circle => p.extend([
            ("Position", v0()),
            ("Radius", Num(0.0)),
            ("NumSides", Num(32.0)),
            ("Thickness", Num(1.0)),
            ("Filled", Bool(false)),
        ]),
        Kind::Triangle => p.extend([
            ("PointA", v0()),
            ("PointB", v0()),
            ("PointC", v0()),
            ("Thickness", Num(1.0)),
            ("Filled", Bool(false)),
        ]),
        Kind::Quad => p.extend([
            ("PointA", v0()),
            ("PointB", v0()),
            ("PointC", v0()),
            ("PointD", v0()),
            ("Thickness", Num(1.0)),
            ("Filled", Bool(false)),
        ]),
        Kind::Image => p.extend([
            ("Data", Str(String::new())),
            ("Size", v0()),
            ("Position", v0()),
            ("Rounding", Num(0.0)),
        ]),
    }
    p
}

#[derive(Clone, Debug)]
pub struct Object {
    pub kind: Kind,
    props: HashMap<&'static str, Value>,
}

impl Object {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.props.get(name)
    }

    fn z_index(&self) -> f64 {
        match self.props.get("ZIndex") {
            Some(Value::Num(z)) => *z,
            _ => 0.0,
        }
    }
}

#[derive(Default)]
pub struct Store {
    objects: HashMap<u64, Object>,
    next: u64,
}

impl Store {
    pub fn create(&mut self, kind: Kind) -> u64 {
        self.next += 1;
        let props = defaults(kind).into_iter().collect();
        self.objects.insert(self.next, Object { kind, props });
        self.next
    }

    pub fn get(&self, id: u64, name: &str) -> Result<Value, DrawError> {
        let o = self.objects.get(&id).ok_or(DrawError::NoSuchObject)?;
        if name == "TextBounds" && o.kind == Kind::Text {
            if let (Some(Value::Str(text)), Some(&Value::Num(size))) = (o.get("Text"), o.get("Size")) {
                let (w, h) = text_bounds(text, (size as f32).max(1.0));
                return Ok(Value::Vec2(f64::from(w), f64::from(h)));
            }
        }
        o.props.get(name).cloned().ok_or(DrawError::NoSuchProperty)
    }

    pub fn set(&mut self, id: u64, name: &str, value: Value) -> Result<(), DrawError> {
        let o = self.objects.get_mut(&id).ok_or(DrawError::NoSuchObject)?;
        let slot = o.props.get_mut(name).ok_or(DrawError::NoSuchProperty)?;
        if std::mem::discriminant(slot) != std::mem::discriminant(&value) {
            return Err(DrawError::TypeMismatch);
        }
        *slot = match (name, value) {
            ("Transparency", Value::Num(t)) => Value::Num(t.clamp(0.0, 1.0)),
            (_, v) => v,
        };
        Ok(())
    }

    pub fn destroy(&mut self, id: u64) -> bool {
        self.objects.remove(&id).is_some()
    }

    pub fn clear(&mut self) {
        self.objects.clear();
    }

    pub fn snapshot(&self) -> Vec<(u64, Object)> {
        let mut v: Vec<_> = self
            .objects
            .iter()
            .filter(|(_, o)| matches!(o.get("Visible"), Some(Value::Bool(true))))
            .map(|(&id, o)| (id, o.clone()))
            .collect();
        v.sort_by(|a, b| a.1.z_index().total_cmp(&b.1.z_index()).then(a.0.cmp(&b.0)));
        v
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

pub fn with<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Store::default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_and_validation() {
        let mut s = Store::default();
        let id = s.create(Kind::parse("Square").unwrap());
        assert!(Kind::parse("Blob").is_none());

        assert_eq!(s.get(id, "Filled"), Ok(Value::Bool(false)));
        s.set(id, "Filled", Value::Bool(true)).unwrap();
        assert_eq!(s.get(id, "Filled"), Ok(Value::Bool(true)));

        assert_eq!(s.set(id, "Filled", Value::Num(1.0)), Err(DrawError::TypeMismatch));
        assert_eq!(s.set(id, "Radius", Value::Num(1.0)), Err(DrawError::NoSuchProperty));
        s.set(id, "Transparency", Value::Num(7.0)).unwrap();
        assert_eq!(s.get(id, "Transparency"), Ok(Value::Num(1.0)));
        assert_eq!(s.get(99, "Visible"), Err(DrawError::NoSuchObject));

        assert!(s.destroy(id));
        assert!(!s.destroy(id));
    }

    #[test]
    fn text_bounds_follow_text_and_size() {
        let mut s = Store::default();
        let id = s.create(Kind::Text);
        s.set(id, "Size", Value::Num(14.0)).unwrap();
        assert_eq!(s.get(id, "TextBounds"), Ok(Value::Vec2(0.0, 14.0)));
        s.set(id, "Text", Value::Str("ab\nabcd".into())).unwrap();
        assert_eq!(s.get(id, "TextBounds"), Ok(Value::Vec2(48.0, 31.5)));
        assert_eq!(s.set(id, "TextBounds", Value::Vec2(1.0, 1.0)), Err(DrawError::NoSuchProperty));
    }

    #[test]
    fn snapshot_orders_by_zindex_and_skips_hidden() {
        let mut s = Store::default();
        let a = s.create(Kind::Line);
        let b = s.create(Kind::Circle);
        let c = s.create(Kind::Text);
        assert!(s.snapshot().is_empty(), "new objects start hidden");
        for id in [a, b] {
            s.set(id, "Visible", Value::Bool(true)).unwrap();
        }
        s.set(a, "ZIndex", Value::Num(5.0)).unwrap();
        let ids: Vec<u64> = s.snapshot().into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec![b, a]);

        s.clear();
        assert!(s.snapshot().is_empty());
    }
}
