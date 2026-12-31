// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV};
use crate::core::roblox::state::LuaState;
use crate::core::luau::addrs::{LUA_PCALL_ADDR, LUA_PUSHCCLOSURE_ADDR};
use crate::core::luau::stack::{arg_closure_ptr, base_slot, lua_arg_string, lua_pushvalue, top_slot};
use crate::core::luau::offsets::TT_STRING;
use crate::core::luau::thunk::{lua_raise, lua_raise_top, rakione_thunk_for};
use crate::core::luau::types::PushCClosureFn;
use crate::core::luau::values::{
    RAW_NIL, RawValue, raw_field, read_value, thread_barrier, tstring_bytes, write_value};
use crate::functions::closures::hook::{CCLOSURE_UPVALUES, GUARD_FIELD, HOOK_FIELD, ORIGINAL_FIELD};
use crate::functions::instances::lookup::instance_of;

use crate::functions::debug::info::closure_debugname;
use crate::functions::environment::name_closure;

const TT_NUMBER: u32 = 3;

extern "C" fn rk_forward_cont(l: usize, status: i32) -> i32 {
    unsafe {
        if status != 0 {
            return lua_raise_top();
        }
        let nres = (*top_slot(l)).wrapping_sub(*base_slot(l)) / 16;
        if nres <= 250 { nres as i32 } else { 0 }
    }
}

unsafe fn insert_callee(l: usize, f: RawValue) -> i32 {
    thread_barrier(l);
    let base = *base_slot(l);
    let top = *top_slot(l);
    std::ptr::copy(base as *const u8, (base + 16) as *mut u8, top - base);
    write_value(base, f);
    *top_slot(l) = top + 16;
    ((top - base) / 16) as i32
}

unsafe fn reaches_hook(l: usize, event: &[u8]) -> bool {
    let base = *base_slot(l);
    let args = (*top_slot(l) - base) / 16;
    let needed = match event {
        b"__index" => 2,
        b"__newindex" => 3,
        _ => 1,
    };
    args >= needed
        && instance_of(read_value(base)).is_some()
        && (needed == 1 || matches!(read_value(base + 16).tt, TT_STRING | TT_NUMBER))
}

unsafe fn running_closure(l: usize) -> usize {
    let ci = (*(l as *const LuaState)).ci as *const crate::core::roblox::state::CallInfo;
    *((*ci).func as *const usize)
}

extern "C" fn rk_prepare_wrapped(l: usize) -> i32 {
    unsafe { insert_callee(l, read_value(running_closure(l) + CCLOSURE_UPVALUES)) }
}

extern "C" fn rk_prepare_hooked(l: usize) -> i32 {
    unsafe {
        let env = *((running_closure(l) + CL_ENV) as *const usize);
        let field = match raw_field(env, GUARD_FIELD) {
            Some(g) if g.tt == TT_STRING && !reaches_hook(l, tstring_bytes(g.value)) => ORIGINAL_FIELD,
            _ => HOOK_FIELD,
        };
        insert_callee(l, raw_field(env, field).unwrap_or(RAW_NIL))
    }
}

unsafe extern "C" {
    fn rakione_fwd_entry(pcallk: usize, prepare: usize, hooked: i32) -> usize;
}

pub(crate) fn forward_entry(hooked: bool) -> Option<(usize, usize)> {
    let pcallk = LUA_PCALL_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let prepare = if hooked { rk_prepare_hooked as usize } else { rk_prepare_wrapped as usize };
    let (f, cont) = unsafe {
        (rakione_fwd_entry(pcallk, prepare, i32::from(hooked)), rakione_thunk_for(rk_forward_cont as usize))
    };
    (pcallk != 0 && cont != 0).then_some((f, cont))
}

pub(crate) extern "C" fn rk_newcclosure(l: usize) -> i32 {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let source = arg_closure_ptr(l, 1);
        if source == 0 {
            return lua_raise(l, "invalid argument #1 to 'newcclosure' (function expected)");
        }
        let (true, Some((f, cont))) = (pcc != 0, forward_entry(false)) else {
            return lua_raise(l, "newcclosure: engine functions unresolved");
        };
        lua_pushvalue(l, 1);
        let push: PushCClosureFn = std::mem::transmute(pcc);
        push(l, f, std::ptr::null(), 1, cont);
        let name = lua_arg_string(l, 1).or_else(|| {
            closure_debugname(source).map(|n| String::from_utf8_lossy(&n).into_owned())
        });
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            name_closure(l, *((*top_slot(l) - 16) as *const usize), &name);
        }
    }
    1
}
