// SPDX-License-Identifier: AGPL-3.0-or-later
use std::ffi::CStr;

use crate::functions::drawing::drawing::{self, DrawError, Kind, Value};
use crate::core::luau::vm::{self, CFunction};

const USERDATA_TAG: u32 = 8;

fn fail(l: usize, msg: &'static str) -> i32 {
    unsafe { vm::raise(l, msg) }
}

unsafe fn obj_id(l: usize, idx: i32) -> Option<u64> {
    if vm::type_tag(l, idx)? != USERDATA_TAG || !vm::get_metatable(l, idx) {
        return None;
    }
    let id = match vm::get_field(l, -1, c"__drawid") {
        Some(_) => {
            let id = vm::arg_f64(l, -1);
            vm::pop(l, 1);
            id
        }
        None => None,
    };
    vm::pop(l, 1);
    id.map(|n| n as u64)
}

unsafe fn field_f64(l: usize, idx: i32, name: &CStr) -> Option<f64> {
    vm::get_field(l, idx, name)?;
    let v = vm::arg_f64(l, -1);
    vm::pop(l, 1);
    v
}

unsafe fn read_value(l: usize, idx: i32, template: &Value) -> Option<Value> {
    match template {
        Value::Bool(_) => Some(Value::Bool(vm::truthy(l, idx))),
        Value::Num(_) => vm::arg_f64(l, idx).map(Value::Num),
        Value::Str(_) => vm::arg_string(l, (idx - 1) as usize).map(Value::Str),
        Value::Vec2(..) => {
            if !matches!(vm::type_tag(l, idx)?, 6 | 8) {
                return None;
            }
            Some(Value::Vec2(field_f64(l, idx, c"X")?, field_f64(l, idx, c"Y")?))
        }
        Value::Color(..) => {
            if !matches!(vm::type_tag(l, idx)?, 6 | 8) {
                return None;
            }
            Some(Value::Color(
                field_f64(l, idx, c"R")? as f32,
                field_f64(l, idx, c"G")? as f32,
                field_f64(l, idx, c"B")? as f32,
            ))
        }
    }
}

unsafe fn push_ctor(l: usize, lib: &CStr, nums: &[f64]) {
    let ok = vm::get_field(l, vm::GLOBALS, lib).is_some()
        && vm::get_field(l, -1, c"new").is_some()
        && {
            for n in nums {
                vm::push_number(l, *n);
            }
            vm::pcall(l, nums.len() as i32, 1) == Some(0)
        };
    if !ok {
        vm::push_nil(l);
    }
}

unsafe fn push_value(l: usize, v: &Value) {
    match v {
        Value::Bool(b) => vm::push_bool(l, *b),
        Value::Num(n) => vm::push_number(l, *n),
        Value::Str(s) => vm::push_string(l, s.as_bytes()),
        Value::Vec2(x, y) => push_ctor(l, c"Vector2", &[*x, *y]),
        Value::Color(r, g, b) => push_ctor(l, c"Color3", &[*r as f64, *g as f64, *b as f64]),
    }
}

unsafe fn get_prop(l: usize, id: u64, key: &str) {
    match drawing::with(|s| s.get(id, key)) {
        Ok(v) => push_value(l, &v),
        Err(_) => vm::push_nil(l),
    }
}

unsafe fn set_prop(l: usize, id: u64, key: &str) -> Result<(), &'static str> {
    let template = match drawing::with(|s| s.get(id, key)) {
        Ok(t) => t,
        Err(DrawError::NoSuchObject) => return Ok(()),
        Err(_) => return Err("Drawing: invalid property"),
    };
    let v = read_value(l, 3, &template).ok_or("Drawing: wrong value type for property")?;
    match drawing::with(|s| s.set(id, key, v)) {
        Ok(()) | Err(DrawError::NoSuchObject) => Ok(()),
        Err(_) => Err("Drawing: invalid property value"),
    }
}

unsafe fn assign(l: usize) -> Result<(), &'static str> {
    let id = obj_id(l, 1).ok_or("Drawing: invalid object")?;
    let key = vm::arg_string(l, 1).ok_or("Drawing: property name expected")?;
    set_prop(l, id, &key)
}

extern "C" fn draw_newindex(l: usize) -> i32 {
    match unsafe { assign(l) } {
        Ok(()) => 0,
        Err(m) => fail(l, m),
    }
}

extern "C" fn rk_setrenderproperty(l: usize) -> i32 {
    draw_newindex(l)
}

extern "C" fn draw_remove(l: usize) -> i32 {
    match unsafe { obj_id(l, 1) } {
        Some(id) => {
            drawing::with(|s| s.destroy(id));
            0
        }
        None => fail(l, "Drawing: invalid object"),
    }
}

fn exists(id: u64) -> bool {
    drawing::with(|s| s.get(id, "Visible")).is_ok()
}

extern "C" fn draw_index(l: usize) -> i32 {
    let Some(id) = (unsafe { obj_id(l, 1) }) else {
        unsafe { vm::push_nil(l) };
        return 1;
    };
    let key = unsafe { vm::arg_string(l, 1) };
    match key.as_deref() {
        Some("Remove" | "Destroy") => {
            unsafe {
                if !vm::push_cclosure(l, draw_remove, c"Remove") {
                    vm::push_nil(l);
                }
            }
        }
        Some("__OBJECT_EXISTS") => unsafe { vm::push_bool(l, exists(id)) },
        Some(k) => unsafe { get_prop(l, id, k) },
        None => unsafe { vm::push_nil(l) },
    }
    1
}

extern "C" fn rk_getrenderproperty(l: usize) -> i32 {
    let id = unsafe { obj_id(l, 1) };
    let key = unsafe { vm::arg_string(l, 1) };
    match (id, key) {
        (Some(id), Some(k)) => unsafe { get_prop(l, id, &k) },
        _ => unsafe { vm::push_nil(l) },
    }
    1
}

extern "C" fn rk_isrenderobj(l: usize) -> i32 {
    let live = unsafe { obj_id(l, 1) }.is_some_and(exists);
    unsafe { vm::push_bool(l, live) };
    1
}

extern "C" fn rk_cleardrawcache(_l: usize) -> i32 {
    drawing::with(|s| s.clear());
    0
}

extern "C" fn drawing_new(l: usize) -> i32 {
    let kind = unsafe { vm::arg_string(l, 0) }.and_then(|n| Kind::parse(&n));
    let Some(kind) = kind else {
        return fail(l, "Drawing.new: unknown type");
    };
    let id = drawing::with(|s| s.create(kind));
    let built = unsafe {
        vm::get_field(l, vm::GLOBALS, c"newproxy").is_some()
            && {
                vm::push_bool(l, false);
                vm::pcall(l, 1, 1) == Some(0)
            }
            && vm::type_tag(l, -1) == Some(USERDATA_TAG)
            && vm::create_table(l, 0, 3)
            && {
                vm::push_number(l, id as f64);
                vm::set_field(l, -2, c"__drawid")
            }
            && vm::push_cclosure(l, draw_index, c"__index")
            && vm::set_field(l, -2, c"__index")
            && vm::push_cclosure(l, draw_newindex, c"__newindex")
            && vm::set_field(l, -2, c"__newindex")
            && vm::set_metatable(l, -2)
    };
    if !built {
        drawing::with(|s| s.destroy(id));
        return fail(l, "Drawing.new: VM primitives unavailable");
    }
    1
}

pub(crate) unsafe fn install(l: usize) {
    const GLOBAL_FNS: &[(&'static CStr, CFunction)] = &[
        (c"cleardrawcache", rk_cleardrawcache as CFunction),
        (c"isrenderobj", rk_isrenderobj as CFunction),
        (c"getrenderproperty", rk_getrenderproperty as CFunction),
        (c"setrenderproperty", rk_setrenderproperty as CFunction),
    ];
    let mut ok = vm::create_table(l, 0, 2)
        && vm::push_cclosure(l, drawing_new, c"new")
        && vm::set_field(l, -2, c"new")
        && vm::create_table(l, 0, 4)
        && [("UI", 0.0), ("System", 1.0), ("Plex", 2.0), ("Monospace", 3.0)]
            .iter()
            .all(|(n, v)| {
                vm::push_number(l, *v);
                std::ffi::CString::new(*n).is_ok_and(|c| vm::set_field(l, -2, &c))
            })
        && vm::set_field(l, -2, c"Fonts")
        && vm::set_field(l, vm::GLOBALS, c"Drawing");
    for (name, f) in GLOBAL_FNS {
        ok &= vm::push_cclosure(l, *f, name) && vm::set_field(l, vm::GLOBALS, name);
    }
    if ok {
        static RL: crate::core::logging::RateLimit = crate::core::logging::RateLimit::new();
        RL.log(|| "exec: injected Drawing library".to_string());
    } else {
        crate::core::logging::log!("exec: Drawing library skipped (VM primitives unresolved)");
    }
}
