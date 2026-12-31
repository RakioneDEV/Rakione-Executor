// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{USERDATA_HEAD};
use std::ffi::CStr;
use std::sync::atomic::Ordering::Relaxed;
use crate::core::luau::addrs::{
    LUA_CREATETABLE_ADDR, LUA_GETFIELD_ADDR, LUA_GETMETATABLE_ADDR, LUA_PCALL_ADDR,
    LUA_PUSHCCLOSURE_ADDR, LUA_RAWSETFIELD_ADDR, LUA_SETMETATABLE_ADDR, LUA_SETTOP_ADDR,
};
use crate::core::luau::offsets::{LUA_GLOBALSINDEX, TT_FUNCTION, TT_TABLE, TT_USERDATA, T_METATABLE};
use crate::core::luau::stack::{
    lua_arg_bytes, lua_arg_string, lua_arg_u32, lua_index2addr, lua_push_bool, lua_push_nil,
    lua_push_number, lua_push_string, lua_truthy, top_slot,
};
use crate::core::luau::thunk::{lua_raise, thunk};
use crate::core::luau::types::{
    CreateTableFn, GetFieldFn, GetMetatableFn, PushCClosureFn, SetFieldFn,
};
use crate::core::luau::values::{lua_push_raw, raw_field, read_value};
#[cfg(test)]
use crate::core::luau::addrs::{LUA_ERROR_ADDR, LUA_PUSHLSTRING_ADDR};

pub(crate) type CFunction = extern "C" fn(usize) -> i32;

pub(crate) const GLOBALS: i32 = LUA_GLOBALSINDEX;

pub(crate) unsafe fn arg_string(l: usize, i: usize) -> Option<String> {
    lua_arg_string(l, i)
}
pub(crate) unsafe fn arg_bytes(l: usize, i: usize) -> Option<Vec<u8>> {
    lua_arg_bytes(l, i)
}
pub(crate) unsafe fn arg_u32(l: usize, idx: i32) -> Option<u32> {
    lua_arg_u32(l, idx)
}
pub(crate) unsafe fn truthy(l: usize, idx: i32) -> bool {
    lua_truthy(l, idx)
}
pub(crate) unsafe fn push_string(l: usize, s: &[u8]) {
    lua_push_string(l, s)
}
pub(crate) unsafe fn push_bool(l: usize, v: bool) {
    lua_push_bool(l, v)
}
pub(crate) unsafe fn push_number(l: usize, n: f64) {
    lua_push_number(l, n)
}
pub(crate) unsafe fn push_nil(l: usize) {
    lua_push_nil(l)
}
#[must_use]
pub(crate) unsafe fn raise(l: usize, msg: &str) -> i32 {
    lua_raise(l, msg)
}

pub(crate) unsafe fn type_tag(l: usize, idx: i32) -> Option<u32> {
    let tv = lua_index2addr(l, idx);
    (tv != 0).then(|| *((tv + 12) as *const u32))
}

pub(crate) unsafe fn arg_f64(l: usize, idx: i32) -> Option<f64> {
    let tv = lua_index2addr(l, idx);
    if tv == 0 {
        return None;
    }
    match *((tv + 12) as *const u32) {
        3 => Some(*(tv as *const f64)),
        4 => Some(*(tv as *const i32) as f64),
        _ => None,
    }
}

pub(crate) unsafe fn set_metatable(l: usize, idx: i32) -> bool {
    let f = LUA_SETMETATABLE_ADDR.load(Relaxed);
    if f == 0 {
        return false;
    }
    let g: unsafe extern "C" fn(usize, i32) -> i32 = std::mem::transmute(f);
    g(l, idx);
    true
}

pub(crate) unsafe fn get_metatable(l: usize, idx: i32) -> bool {
    let f = LUA_GETMETATABLE_ADDR.load(Relaxed);
    if f == 0 {
        return false;
    }
    let g: GetMetatableFn = std::mem::transmute(f);
    g(l, idx)
}

#[allow(dead_code)]
pub(crate) unsafe fn index2addr(l: usize, idx: i32) -> usize {
    lua_index2addr(l, idx)
}

extern "C" fn status_cont(_l: usize, status: i32) -> i32 {
    status
}

pub(crate) unsafe fn push_cclosure(l: usize, f: CFunction, name: &'static CStr) -> bool {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(Relaxed);
    if pcc == 0 {
        return false;
    }
    let push: PushCClosureFn = std::mem::transmute(pcc);
    push(l, thunk(f), name.as_ptr(), 0, status_cont as usize);
    true
}

pub(crate) unsafe fn set_field(l: usize, idx: i32, name: &CStr) -> bool {
    let f = LUA_RAWSETFIELD_ADDR.load(Relaxed);
    if f == 0 {
        return false;
    }
    let g: SetFieldFn = std::mem::transmute(f);
    g(l, idx, name.as_ptr());
    true
}

pub(crate) unsafe fn get_field(l: usize, idx: i32, name: &CStr) -> Option<i32> {
    let f = LUA_GETFIELD_ADDR.load(Relaxed);
    if f == 0 {
        return None;
    }
    let getfield: GetFieldFn = std::mem::transmute(f);
    if cfg!(test) {
        return Some(getfield(l, idx, name.as_ptr()));
    }
    let src = lua_index2addr(l, idx);
    if src == 0 {
        return None;
    }
    let mut obj = read_value(src);
    if obj.tt == TT_TABLE && *((obj.value + T_METATABLE) as *const usize) == 0 {
        return Some(getfield(l, idx, name.as_ptr()));
    }
    for _ in 0..8 {
        let mt = match obj.tt {
            TT_TABLE => {
                if let Some(v) = raw_field(obj.value, name.to_bytes()) {
                    lua_push_raw(l, v);
                    return Some(v.tt as i32);
                }
                *((obj.value + T_METATABLE) as *const usize)
            }
            TT_USERDATA => *((obj.value + USERDATA_HEAD) as *const usize),
            _ => return None,
        };
        let Some(index) = (mt != 0).then(|| raw_field(mt, b"__index")).flatten() else {
            lua_push_nil(l);
            return Some(0);
        };
        if index.tt != TT_FUNCTION {
            obj = index;
            continue;
        }
        lua_push_raw(l, index);
        lua_push_raw(l, obj);
        lua_push_string(l, name.to_bytes());
        return match pcall(l, 2, 1) {
            Some(0) => type_tag(l, -1).map(|t| t as i32),
            Some(_) => {
                *top_slot(l) -= 16;
                None
            }
            None => {
                *top_slot(l) -= 48;
                None
            }
        };
    }
    None
}

pub(crate) unsafe fn create_table(l: usize, narr: u32, nrec: u32) -> bool {
    let f = LUA_CREATETABLE_ADDR.load(Relaxed);
    if f == 0 {
        return false;
    }
    let g: CreateTableFn = std::mem::transmute(f);
    g(l, narr, nrec);
    true
}

pub(crate) unsafe fn pop(l: usize, n: i32) -> bool {
    let f = LUA_SETTOP_ADDR.load(Relaxed);
    if f == 0 {
        return false;
    }
    let g: unsafe extern "C" fn(usize, i32) = std::mem::transmute(f);
    g(l, -n - 1);
    true
}

pub(crate) unsafe fn pcall(l: usize, nargs: i32, nresults: i32) -> Option<i32> {
    let f = LUA_PCALL_ADDR.load(Relaxed);
    if f == 0 {
        return None;
    }
    let g: unsafe extern "C" fn(usize, i32, i32, i32) -> i32 = std::mem::transmute(f);
    Some(g(l, nargs, nresults, 0))
}

#[cfg(test)]
pub(crate) fn set_test_primitives(
    pushlstring: usize,
    createtable: usize,
    setfield: usize,
    getfield: usize,
    pushcclosure: usize,
    settop: usize,
    error: usize,
) {
    LUA_PUSHLSTRING_ADDR.store(pushlstring, Relaxed);
    LUA_CREATETABLE_ADDR.store(createtable, Relaxed);
    LUA_RAWSETFIELD_ADDR.store(setfield, Relaxed);
    LUA_GETFIELD_ADDR.store(getfield, Relaxed);
    LUA_PUSHCCLOSURE_ADDR.store(pushcclosure, Relaxed);
    LUA_SETTOP_ADDR.store(settop, Relaxed);
    LUA_ERROR_ADDR.store(error, Relaxed);
}
