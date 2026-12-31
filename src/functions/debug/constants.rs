// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_P};
use crate::core::luau::addrs::{LUAC_BARRIERF_ADDR, LUA_CREATETABLE_ADDR};
use crate::core::luau::heap::{is_preload_closure, proto_templates};
use crate::core::luau::offsets::{P_K, P_SIZEK, TT_CLASS, TT_FUNCTION, TT_LAST_VALUE, TT_TABLE};
use crate::core::luau::stack::{lua_arg_u32, lua_index2addr, lua_push_nil, lua_rawseti};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{
    RAW_NIL, RawValue, gc_barrier, lua_push_raw, read_value, write_value,
};
use crate::functions::debug::upvalues::debug_lclosure;

unsafe fn closure_constants(c: usize) -> (usize, usize, usize) {
    let proto = *((c + CL_P) as *const usize);
    if proto == 0 {
        return (0, 0, 0);
    }
    let k = *((proto + P_K) as *const usize);
    let sizek = if k != 0 { (*((proto + P_SIZEK) as *const i32)).max(0) as usize } else { 0 };
    (proto, k, sizek)
}

unsafe fn constant_value(addr: usize, templates: &std::collections::HashSet<usize>) -> RawValue {
    let v = read_value(addr);
    let internal = v.tt > TT_LAST_VALUE
        || v.tt == TT_CLASS
        || (v.tt == TT_TABLE && templates.contains(&v.value))
        || (v.tt == TT_FUNCTION && is_preload_closure(v.value));
    if internal {
        RAW_NIL
    } else {
        v
    }
}

pub(crate) extern "C" fn rk_debug_getconstants(l: usize) -> i32 {
    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ct == 0 {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    unsafe {
        let c = match debug_lclosure(l, "getconstants") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let (proto, k, sizek) = closure_constants(c);
        let n = sizek.min(10000);
        let create: CreateTableFn = std::mem::transmute(ct);
        create(l, n as u32, 0);
        let mut templates = std::collections::HashSet::new();
        if proto != 0 {
            proto_templates(proto, &mut templates);
        }
        for i in 0..n {
            lua_push_raw(l, constant_value(k + 16 * i, &templates));
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}

pub(crate) extern "C" fn rk_debug_getconstant(l: usize) -> i32 {
    unsafe {
        let c = match debug_lclosure(l, "getconstant") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let (proto, k, sizek) = closure_constants(c);
        let idx = lua_arg_u32(l, 2).unwrap_or(0) as usize;
        if idx < 1 || idx > sizek || k == 0 {
            return lua_raise(l, "getconstant: constant index out of range");
        }
        let mut templates = std::collections::HashSet::new();
        proto_templates(proto, &mut templates);
        lua_push_raw(l, constant_value(k + 16 * (idx - 1), &templates));
    }
    1
}

pub(crate) extern "C" fn rk_debug_setconstant(l: usize) -> i32 {
    unsafe {
        let c = match debug_lclosure(l, "setconstant") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let (proto, k, sizek) = closure_constants(c);
        let idx = lua_arg_u32(l, 2).unwrap_or(0) as usize;
        let src = lua_index2addr(l, 3);
        if idx == 0 || idx > sizek || src == 0 {
            return lua_raise(l, "setconstant: invalid constant index or missing value");
        }
        if LUAC_BARRIERF_ADDR.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return lua_raise(l, "setconstant: GC barrier unresolved");
        }
        let dst = k + 16 * (idx - 1);
        let v = read_value(src);
        if !matches!(v.tt, 1 | 3 | 4 | 5) || read_value(dst).tt != v.tt {
            return lua_raise(l, "setconstant: value must be a boolean, number, vector or string matching the constant's type");
        }
        write_value(dst, v);
        gc_barrier(l, proto, v);
    }
    0
}
