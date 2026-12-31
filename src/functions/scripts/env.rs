// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C};
use crate::core::roblox::state::LuaState;
use crate::core::exec::owned::TT_THREAD;
use crate::core::luau::heap::{is_preload_closure, walk_gc_heap};
use crate::core::luau::offsets::{TT_FUNCTION, TT_TABLE};
use crate::core::luau::stack::lua_push_nil;
use crate::core::luau::values::{RawValue, is_dead, lua_push_raw, raw_field};
use crate::functions::instances::lookup::{arg_instance, instance_of};
use crate::functions::scripts::running::thread_script;

unsafe fn find_script_env(l: usize, ctrl: usize) -> Option<usize> {
    let global = (*(l as *const LuaState)).global;
    if global.is_null() {
        return None;
    }
    let main_gt = (*((global as usize - 0x90) as *const LuaState)).gt as usize;
    let is_script = |env: usize| {
        raw_field(env, b"script").and_then(|v| instance_of(v)).is_some_and(|(_, c)| c == ctrl)
    };
    let (mut exact, mut by_thread, mut by_function) = (None, None, None);
    let mut seen = std::collections::HashSet::new();
    walk_gc_heap(global, |addr, tt| {
        if exact.is_some() || is_dead(global, addr) {
            return;
        }
        let tt = u32::from(tt);
        let from_thread = tt == u32::from(TT_THREAD);
        let env = if from_thread {
            if thread_script(addr).is_none_or(|(_, c)| c != ctrl) {
                return;
            }
            (*(addr as *const LuaState)).gt as usize
        } else if tt == TT_FUNCTION && *((addr + CL_IS_C) as *const u8) == 0 && !is_preload_closure(addr) {
            *((addr + CL_ENV) as *const usize)
        } else {
            return;
        };
        if env < 0x10000 || env == main_gt || !seen.insert((env, from_thread)) {
            return;
        }
        if u32::from(*((env + 1) as *const u8)) != TT_TABLE || is_dead(global, env) {
            return;
        }
        match (from_thread, is_script(env)) {
            (true, true) => exact = Some(env),
            (true, false) => by_thread = Some(env),
            (false, true) => by_function = Some(env),
            (false, false) => {}
        }
    });
    exact.or(by_function).or(by_thread)
}

pub(crate) extern "C" fn rk_scriptenv(l: usize) -> i32 {
    unsafe {
        match arg_instance(l, 1).and_then(|(_, ctrl)| find_script_env(l, ctrl)) {
            Some(env) => lua_push_raw(l, RawValue { value: env, extra: 0, tt: TT_TABLE }),
            None => lua_push_nil(l),
        }
    }
    1
}
