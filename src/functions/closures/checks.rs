// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P, P_SOURCE};
use crate::core::exec::stop::is_loadstring;
use crate::core::luau::addrs::{LIB_END, LIB_START};
use crate::core::luau::offsets::C_FUNCTION;
use crate::core::luau::stack::{arg_closure_ptr, lua_push_bool};
use crate::core::luau::values::tstring_bytes;
use crate::functions::closures::forward::forward_entry;
use crate::functions::closures::hook::hooked_original;
use crate::functions::compat::exec_chunk;

pub(crate) unsafe fn is_executor_closure(c: usize) -> bool {
    if let Some(original) = hooked_original(c) {
        return is_executor_closure(original);
    }
    if *((c + CL_IS_C) as *const u8) != 0 {
        let function = *((c + C_FUNCTION) as *const usize);
        let start = LIB_START.load(std::sync::atomic::Ordering::Relaxed);
        let end = LIB_END.load(std::sync::atomic::Ordering::Relaxed);
        return start != 0 && function >= start && function < end;
    }
    let proto = *((c + CL_P) as *const usize);
    if proto == 0 {
        return false;
    }
    if is_loadstring((*(proto as *const crate::core::roblox::state::Proto)).userdata as usize) {
        return true;
    }
    let source = *((proto + P_SOURCE) as *const usize);
    source != 0 && {
        let source = tstring_bytes(source);
        source == exec_chunk().to_bytes() || source == b"=loadfile"
    }
}

pub(crate) extern "C" fn rk_isexecutorclosure(l: usize) -> i32 {
    let is_exec = unsafe {
        let c = arg_closure_ptr(l, 1);
        c != 0 && is_executor_closure(c)
    };
    unsafe { lua_push_bool(l, is_exec) };
    1
}

pub(crate) extern "C" fn rk_iscclosure(l: usize) -> i32 {
    let v = unsafe {
        let c = arg_closure_ptr(l, 1);
        c != 0 && *((c + CL_IS_C) as *const u8) != 0
    };
    unsafe { lua_push_bool(l, v) };
    1
}

pub(crate) extern "C" fn rk_islclosure(l: usize) -> i32 {
    let v = unsafe {
        let c = arg_closure_ptr(l, 1);
        c != 0 && *((c + CL_IS_C) as *const u8) == 0
    };
    unsafe { lua_push_bool(l, v) };
    1
}

unsafe fn is_newcclosure(c: usize) -> bool {
    if let Some(original) = hooked_original(c) {
        return is_newcclosure(original);
    }
    *((c + CL_IS_C) as *const u8) != 0
        && forward_entry(false).is_some_and(|(f, _)| *((c + C_FUNCTION) as *const usize) == f)
}

pub(crate) extern "C" fn rk_isnewcclosure(l: usize) -> i32 {
    unsafe {
        let c = arg_closure_ptr(l, 1);
        lua_push_bool(l, c != 0 && is_newcclosure(c));
    }
    1
}
