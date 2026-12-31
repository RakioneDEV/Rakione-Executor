// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, TT_FUNCTION, TT_STRING, TT_TABLE};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::roblox::state::LuaState;
use crate::core::luau::addrs::{INDEX2ADDR_ADDR, LUA_PUSHLSTRING_ADDR, LUA_RAWSETI_ADDR};
use crate::core::luau::types::{Index2AddrFn, PushLStringFn};
use crate::core::luau::values::{lua_push_raw, read_value};

pub(crate) unsafe fn top_slot(l: usize) -> *mut usize {
    (l + core::mem::offset_of!(LuaState, top)) as *mut usize
}

pub(crate) unsafe fn base_slot(l: usize) -> *mut usize {
    (l + core::mem::offset_of!(LuaState, base)) as *mut usize
}

pub(crate) unsafe fn read_error_string(l: usize) -> Option<String> {
    let top = *top_slot(l);
    let tv = top.wrapping_sub(16);
    let tag = *(tv as *const u32).add(3);
    if tag != 5 {
        return None;
    }
    let tstring = *(tv as *const usize);
    let len = (*(tstring as *const u32).add(5)) as usize;
    let len = len.min(2000);
    let chars = std::slice::from_raw_parts((tstring + TSTRING_DATA) as *const u8, len);
    Some(String::from_utf8_lossy(chars).into_owned())
}

pub(crate) unsafe fn lua_arg_string(l: usize, i: usize) -> Option<String> {
    let base = *base_slot(l);
    let top = *top_slot(l);
    let slot = base + i * 16;
    if slot + 16 > top {
        return None;
    }
    if *((slot + 12) as *const u32) != TT_STRING {
        return None;
    }
    let ts = *(slot as *const usize);
    if ts == 0 {
        return None;
    }
    let len = (*((ts + TSTRING_LEN) as *const u32)) as usize;
    let bytes = std::slice::from_raw_parts((ts + TSTRING_DATA) as *const u8, len);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

pub(crate) unsafe fn lua_push_string(l: usize, s: &[u8]) {
    let f = LUA_PUSHLSTRING_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        lua_push_nil(l);
        return;
    }
    let g: PushLStringFn = std::mem::transmute(f);
    g(l, s.as_ptr(), s.len());
}

pub(crate) unsafe fn lua_push_nil(l: usize) {
    let top = *top_slot(l);
    *(top as *mut usize) = 0;
    *((top + 12) as *mut u32) = 0;
    *top_slot(l) = top + 16;
}

pub(crate) unsafe fn lua_push_bool(l: usize, v: bool) {
    let top = *top_slot(l);
    *(top as *mut usize) = v as usize;
    *((top + 12) as *mut u32) = 1;
    *top_slot(l) = top + 16;
}

pub(crate) unsafe fn lua_arg_bool(l: usize, i: usize) -> bool {
    let base = *base_slot(l);
    let top = *top_slot(l);
    let slot = base + i * 16;
    if slot + 16 > top {
        return false;
    }
    *((slot + 12) as *const u32) == 1 && *(slot as *const u32) != 0
}

pub(crate) unsafe fn lua_arg_bytes(l: usize, i: usize) -> Option<Vec<u8>> {
    let base = *base_slot(l);
    let top = *top_slot(l);
    let slot = base + i * 16;
    if slot + 16 > top || *((slot + 12) as *const u32) != TT_STRING {
        return None;
    }
    let ts = *(slot as *const usize);
    if ts == 0 {
        return None;
    }
    let len = (*((ts + TSTRING_LEN) as *const u32)) as usize;
    Some(std::slice::from_raw_parts((ts + TSTRING_DATA) as *const u8, len).to_vec())
}

pub(crate) unsafe fn lua_index2addr(l: usize, idx: i32) -> usize {
    let top = *top_slot(l);
    if idx > 0 {
        let base = *base_slot(l);
        let slot = base + (idx as usize) * 16 - 16;
        if slot < top { slot } else { 0 }
    } else if idx > -9999 {
        (top as isize + (idx as isize) * 16) as usize
    } else {
        let f = INDEX2ADDR_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if f == 0 {
            return 0;
        }
        let g: Index2AddrFn = std::mem::transmute(f);
        g(l, idx)
    }
}

pub(crate) unsafe fn lua_pushvalue(l: usize, idx: i32) {
    let src = lua_index2addr(l, idx);
    if src == 0 {
        lua_push_nil(l);
        return;
    }
    lua_push_raw(l, read_value(src));
}

pub(crate) unsafe fn lua_rawseti(l: usize, idx: i32, n: i32) {
    let f = LUA_RAWSETI_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        *top_slot(l) -= 16;
        return;
    }
    let g: unsafe extern "C" fn(usize, i32, i32) = std::mem::transmute(f);
    g(l, idx, n);
}

pub(crate) unsafe fn lua_push_number(l: usize, n: f64) {
    let top = *top_slot(l);
    *(top as *mut f64) = n;
    *((top + 12) as *mut u32) = 3;
    *top_slot(l) = top + 16;
}

pub(crate) unsafe fn lua_truthy(l: usize, idx: i32) -> bool {
    let tv = lua_index2addr(l, idx);
    if tv == 0 {
        return false;
    }
    match *((tv + 12) as *const u32) {
        0 => false,
        1 => *(tv as *const u32) != 0,
        _ => true,
    }
}

pub(crate) unsafe fn lua_arg_u32(l: usize, idx: i32) -> Option<u32> {
    let tv = lua_index2addr(l, idx);
    if tv == 0 {
        return None;
    }
    match *((tv + 12) as *const u32) {
        3 => Some(*(tv as *const f64) as u32),
        4 => Some(*(tv as *const i32) as u32),
        _ => None,
    }
}

pub(crate) unsafe fn table_ptr(l: usize, idx: i32) -> usize {
    let tv = lua_index2addr(l, idx);
    if tv != 0 && *((tv + 12) as *const u32) == TT_TABLE {
        *(tv as *const usize)
    } else {
        0
    }
}

pub(crate) unsafe fn arg_closure_ptr(l: usize, n1: i32) -> usize {
    let tv = lua_index2addr(l, n1);
    if tv != 0 && *((tv + 12) as *const u32) == TT_FUNCTION {
        *(tv as *const usize)
    } else {
        0
    }
}

pub(crate) unsafe fn arg_lclosure_ptr(l: usize, n1: i32) -> usize {
    let c = arg_closure_ptr(l, n1);
    if c != 0 && *((c + CL_IS_C) as *const u8) == 0 {
        c
    } else {
        0
    }
}
