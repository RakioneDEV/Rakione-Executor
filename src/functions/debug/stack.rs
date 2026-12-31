// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C};
use crate::core::luau::offsets::{OP_RETURN};
use crate::core::roblox::state::LuaState;
use crate::core::exec::owned::TT_THREAD;
use crate::core::luau::addrs::LUA_CREATETABLE_ADDR;
use crate::core::luau::heap::{gc_global, is_preload_closure};
use crate::core::luau::offsets::{TT_FUNCTION, TT_LAST_VALUE};
use crate::core::luau::stack::{lua_arg_u32, lua_index2addr, lua_rawseti, top_slot};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{
    RAW_NIL, GcPause, RawValue, lua_push_raw, read_value, thread_barrier, write_value,
};
use crate::functions::closures::hook::hooked_original;


pub(super) const INSN_RETURN_NONE: u32 = OP_RETURN | 1 << 16;

pub(crate) struct Frame {
    pub(crate) closure: usize,
    pub(crate) base: usize,
    pub(crate) read_end: usize,
    pub(crate) callee: usize,
}

pub(crate) unsafe fn lua_frame(l: usize, thread: usize, level: usize, what: &str) -> Result<Frame, i32> {
    use crate::core::roblox::state::CallInfo;
    let st = thread as *const LuaState;
    let (ci, base_ci) = ((*st).ci as usize, (*st).base_ci as usize);
    let size = std::mem::size_of::<CallInfo>();
    if ci == 0 || base_ci == 0 || ci < base_ci || level >= (ci - base_ci) / size {
        return Err(lua_raise(l, &format!("{what}: level out of range")));
    }
    let frame = (ci - level * size) as *const CallInfo;
    let func = (*frame).func as usize;
    let closure = if func != 0 && *((func + 12) as *const u32) == TT_FUNCTION { *(func as *const usize) } else { 0 };
    if closure == 0 {
        return Err(lua_raise(l, &format!("{what}: level out of range")));
    }
    if (level == 0 && thread == l) || *((closure + CL_IS_C) as *const u8) != 0 {
        return Err(lua_raise(l, &format!("{what}: C closures are not supported")));
    }
    let base = (*frame).base as usize;
    let top = *top_slot(thread);
    let callee = if level == 0 { top } else { (*frame.add(1)).func as usize };
    let used = if level <= 1 { top } else { callee + 16 };
    let read_end = used.min((*frame).top as usize);
    if base <= func || callee < base || read_end < base {
        return Err(lua_raise(l, &format!("{what}: unexpected stack frame")));
    }
    Ok(Frame { closure, base, read_end, callee })
}

pub(crate) unsafe fn stack_closure_at(thread: usize, level: usize) -> Option<usize> {
    use crate::core::roblox::state::CallInfo;
    let st = thread as *const LuaState;
    let (ci, base_ci) = ((*st).ci as usize, (*st).base_ci as usize);
    let size = std::mem::size_of::<CallInfo>();
    if ci == 0 || base_ci == 0 || ci < base_ci || level >= (ci - base_ci) / size {
        return None;
    }
    let frame = (ci - level * size) as *const CallInfo;
    let func = (*frame).func as usize;
    if func == 0 || *((func + 12) as *const u32) != TT_FUNCTION {
        return None;
    }
    let closure = *(func as *const usize);
    (closure != 0).then_some(closure)
}

pub(crate) unsafe fn skip_forwarders(thread: usize, level: usize) -> usize {
    use crate::core::roblox::state::CallInfo;
    let (mut ci, base_ci) = ((*(thread as *const LuaState)).ci as *const CallInfo, (*(thread as *const LuaState)).base_ci as *const CallInfo);
    let (mut real, mut left) = (0, level);
    while !base_ci.is_null() && ci > base_ci {
        let func = (*ci).func as usize;
        let forwarder = func != 0
            && *((func + 12) as *const u32) == TT_FUNCTION
            && hooked_original(*(func as *const usize)).is_some();
        if !forwarder {
            if left == 0 {
                return real;
            }
            left -= 1;
        }
        real += 1;
        ci = ci.sub(1);
    }
    real.saturating_add(left)
}

pub(crate) unsafe fn arg_thread(l: usize) -> (usize, i32) {
    let tv = lua_index2addr(l, 1);
    if tv != 0 && *((tv + 12) as *const u32) == u32::from(TT_THREAD) {
        (*(tv as *const usize), 1)
    } else {
        (l, 0)
    }
}

unsafe fn stack_value(addr: usize) -> RawValue {
    let v = read_value(addr);
    if v.tt > TT_LAST_VALUE || (v.tt == TT_FUNCTION && is_preload_closure(v.value)) {
        return RAW_NIL;
    }
    v
}

pub(crate) extern "C" fn rk_debug_getstack(l: usize) -> i32 {
    unsafe {
        let (thread, shift) = arg_thread(l);
        let Some(level) = lua_arg_u32(l, shift + 1) else {
            return lua_raise(l, "getstack: expected a stack level");
        };
        let frame = match lua_frame(l, thread, skip_forwarders(thread, level as usize), "getstack") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let count = (frame.read_end - frame.base) / 16;
        let index = lua_index2addr(l, shift + 2);
        if index != 0 && *((index + 12) as *const u32) != 0 {
            let idx = lua_arg_u32(l, shift + 2).unwrap_or(0) as usize;
            if idx == 0 || idx > count {
                return lua_raise(l, "getstack: index out of range");
            }
            lua_push_raw(l, stack_value(frame.base + 16 * (idx - 1)));
            return 1;
        }
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getstack: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, count as u32, 0);
        for i in 0..count {
            lua_push_raw(l, stack_value(frame.base + 16 * i));
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}

pub(crate) extern "C" fn rk_debug_setstack(l: usize) -> i32 {
    unsafe {
        let (thread, shift) = arg_thread(l);
        let Some(level) = lua_arg_u32(l, shift + 1) else {
            return lua_raise(l, "setstack: expected a stack level");
        };
        let frame = match lua_frame(l, thread, skip_forwarders(thread, level as usize), "setstack") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let idx = lua_arg_u32(l, shift + 2).unwrap_or(0) as usize;
        if idx == 0 || idx > (frame.callee.min(frame.read_end) - frame.base) / 16 {
            return lua_raise(l, "setstack: index out of range");
        }
        let src = lua_index2addr(l, shift + 3);
        if src == 0 {
            return lua_raise(l, "setstack: missing value");
        }
        let dst = frame.base + 16 * (idx - 1);
        let v = read_value(src);
        if v.tt != read_value(dst).tt {
            return lua_raise(l, "setstack: type mismatch");
        }
        thread_barrier(thread);
        write_value(dst, v);
    }
    0
}
