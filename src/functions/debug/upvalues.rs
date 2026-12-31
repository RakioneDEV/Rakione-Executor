// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, UPVAL_VALUE};
use crate::core::luau::addrs::{LUAC_BARRIERF_ADDR, LUA_CREATETABLE_ADDR};
use crate::core::luau::offsets::{CL_NUPS, TT_UPVAL};
use crate::core::luau::stack::{
    arg_closure_ptr, lua_arg_u32, lua_index2addr, lua_push_nil, lua_rawseti,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{gc_barrier, lua_push_raw, read_value, upvalue_value, write_value};

pub(super) unsafe fn debug_lclosure(l: usize, what: &str) -> Result<usize, i32> {
    let c = match arg_closure_ptr(l, 1) {
        0 => crate::functions::debug::protos::proxy_function(l, 1).unwrap_or(0),
        c => c,
    };
    if c == 0 {
        return Err(lua_raise(l, &format!("{what}: expected a function (stack levels are not supported)")));
    }
    if *((c + CL_IS_C) as *const u8) != 0 {
        return Err(lua_raise(l, &format!("{what}: C closures are not supported")));
    }
    Ok(c)
}

unsafe fn debug_upvalue_index(l: usize, c: usize, what: &str) -> Result<usize, i32> {
    let idx = lua_arg_u32(l, 2).unwrap_or(0) as usize;
    if idx == 0 || idx > *((c + CL_NUPS) as *const u8) as usize {
        return Err(lua_raise(l, &format!("{what}: invalid upvalue index")));
    }
    Ok(idx - 1)
}

pub(crate) extern "C" fn rk_debug_getupvalue(l: usize) -> i32 {
    unsafe {
        let c = match debug_lclosure(l, "getupvalue") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let i = match debug_upvalue_index(l, c, "getupvalue") {
            Ok(v) => v,
            Err(r) => return r,
        };
        lua_push_raw(l, upvalue_value(c, i));
    }
    1
}

pub(crate) extern "C" fn rk_debug_getupvalues(l: usize) -> i32 {
    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ct == 0 {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    unsafe {
        let c = match debug_lclosure(l, "getupvalues") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let nup = *((c + CL_NUPS) as *const u8) as usize;
        let create: CreateTableFn = std::mem::transmute(ct);
        create(l, nup as u32, 0);
        for i in 0..nup {
            lua_push_raw(l, upvalue_value(c, i));
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}

pub(crate) extern "C" fn rk_debug_setupvalue(l: usize) -> i32 {
    unsafe {
        let c = match debug_lclosure(l, "setupvalue") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let i = match debug_upvalue_index(l, c, "setupvalue") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let src = lua_index2addr(l, 3);
        if src == 0 {
            return lua_raise(l, "setupvalue: missing value");
        }
        if LUAC_BARRIERF_ADDR.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            return lua_raise(l, "setupvalue: GC barrier unresolved");
        }
        let v = read_value(src);
        let slot = c + size_of::<crate::core::roblox::state::LClosure>() + 16 * i;
        let current = read_value(slot);
        let (dst, owner) = if current.tt == TT_UPVAL {
            (*((current.value + UPVAL_VALUE) as *const usize), current.value)
        } else {
            (slot, c)
        };
        write_value(dst, v);
        gc_barrier(l, owner, v);
    }
    0
}
