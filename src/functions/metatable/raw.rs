// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{TT_STRING};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::roblox::state::LuaState;
use crate::core::logging::log;
use crate::core::luau::addrs::{LUA_GETMETATABLE_ADDR, LUA_SETMETATABLE_ADDR, LUA_SETREADONLY_ADDR};
use crate::core::luau::offsets::T_FLAGS;
use crate::core::luau::stack::{
    base_slot, lua_push_bool, lua_push_nil, lua_push_string, lua_pushvalue, lua_truthy, table_ptr,
    top_slot};
use crate::core::luau::types::GetMetatableFn;
use crate::core::luau::vm;

use crate::functions::metatable::direct::track_metamethod_assign;

pub(crate) extern "C" fn rk_getrawmetatable(l: usize) -> i32 {
    let f = LUA_GETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    let gm: GetMetatableFn = unsafe { std::mem::transmute(f) };
    if !unsafe { gm(l, 1) } {
        unsafe { lua_push_nil(l) };
    }
    1
}

pub(crate) extern "C" fn rk_setreadonly(l: usize) -> i32 {
    unsafe { apply_readonly(l, lua_truthy(l, 2)) };
    0
}

pub(crate) extern "C" fn rk_makereadonly(l: usize) -> i32 {
    unsafe {
        let readonly = vm::type_tag(l, 2).is_none_or(|tag| tag == 0) || lua_truthy(l, 2);
        apply_readonly(l, readonly);
    }
    0
}

unsafe fn apply_readonly(l: usize, readonly: bool) {
    unsafe {
        let tbl = table_ptr(l, 1);
        if tbl == 0 {
            return;
        }
        let f = LUA_SETREADONLY_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if f == 0 {
            log!("setreadonly: engine function unresolved, ignored");
            return;
        }
        let engine_setreadonly: unsafe extern "C" fn(usize, usize, bool) = std::mem::transmute(f);
        engine_setreadonly(l, tbl, readonly);
        track_metamethod_assign(l, tbl, readonly);
    }
}

pub(crate) extern "C" fn rk_isreadonly(l: usize) -> i32 {
    let ro = unsafe {
        let tbl = table_ptr(l, 1);
        tbl != 0 && *((tbl + T_FLAGS) as *const u8) != 0
    };
    unsafe { lua_push_bool(l, ro) };
    1
}

pub(crate) extern "C" fn rk_getnamecallmethod(l: usize) -> i32 {
    unsafe {
        let nc = *((l + core::mem::offset_of!(LuaState, namecall)) as *const usize);
        if nc == 0 {
            lua_push_nil(l);
        } else {
            let len = (*((nc + TSTRING_LEN) as *const u32)) as usize;
            lua_push_string(l, std::slice::from_raw_parts((nc + TSTRING_DATA) as *const u8, len));
        }
    }
    1
}

pub(crate) extern "C" fn rk_setnamecallmethod(l: usize) -> i32 {
    unsafe {
        let base = *base_slot(l);
        let top = *top_slot(l);
        if base + 16 <= top && *((base + 12) as *const u32) == TT_STRING {
            let ts = *(base as *const usize);
            if ts != 0 {
                *((l + core::mem::offset_of!(LuaState, namecall)) as *mut usize) = ts;
            }
        }
    }
    0
}

pub(crate) extern "C" fn rk_setrawmetatable(l: usize) -> i32 {
    let f = LUA_SETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f != 0 {
        unsafe {
            lua_pushvalue(l, 2);
            let sm: unsafe extern "C" fn(usize, i32) -> i32 = std::mem::transmute(f);
            sm(l, 1);
        }
    }
    unsafe { lua_pushvalue(l, 1) };
    1
}
