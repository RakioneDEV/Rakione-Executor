// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::state::LuaState;
use crate::core::exec::owned::{TT_THREAD, own_thread};
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_NEWTHREAD_ADDR};
use crate::core::luau::heap::gc_global;
use crate::core::luau::stack::{
    lua_arg_string, lua_push_bool, lua_push_string, lua_rawseti, top_slot,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{GcPause, RawValue, lua_push_raw, read_value, thread_barrier};
use crate::functions::identity::caps::is_exec_thread;
use crate::functions::signals::slots::{
    ONCE_DISABLED, SLOT_FIRED, SLOT_ONCE, Handler, disconnect_node, enable_wait, signal_slots,
};

pub(crate) extern "C" fn rk_signal_handlers(l: usize) -> i32 {
    unsafe {
        let only = lua_arg_string(l, 1);
        let newthread = LUA_NEWTHREAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let (Some(slots), Some(global), true) = (signal_slots(l), gc_global(l), newthread != 0) else {
            return lua_raise(l, "unexpected connection layout");
        };
        let newthread: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(newthread);

        let _pause = GcPause::new(global);
        let mut handlers = Vec::new();
        let mut waiting = Vec::new();
        for s in slots {
            if let Handler::Wait(Some(thread)) = s.handler {
                if only.as_ref().is_none_or(|id| *id == s.id()) && s.enabled() && disconnect_node(s.node) {
                    waiting.push(thread);
                }
                continue;
            }
            let Handler::Luau(function, thread) = s.handler else { continue };
            match &only {
                Some(id) if *id != s.id() => continue,
                None if s.flag(SLOT_FIRED) != 0 => continue,
                _ => {}
            }
            if s.flag(SLOT_ONCE) == 1 {
                *((s.slot + SLOT_FIRED) as *mut u8) = 1;
                disconnect_node(s.node);
            }
            handlers.push((function, thread));
        }

        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, (handlers.len() + waiting.len()) as u32, 0);
        let count = handlers.len();
        for (i, (function, connector)) in handlers.into_iter().enumerate() {
            let ci = (*(connector as *const LuaState)).ci as *const crate::core::roblox::state::CallInfo;
            let room = *top_slot(connector) + 16 <= (*ci).top as usize;
            let parent = if room { connector } else { l };
            thread_barrier(parent);
            let new = newthread(parent);
            let value = read_value(*top_slot(parent) - 16);
            *top_slot(parent) -= 16;
            if is_exec_thread(connector) {
                own_thread(new);
            }
            lua_push_raw(new, function);
            lua_push_raw(l, value);
            lua_rawseti(l, -2, i as i32 + 1);
        }
        for (i, thread) in waiting.into_iter().enumerate() {
            lua_push_raw(l, RawValue { value: thread, extra: 0, tt: u32::from(TT_THREAD) });
            lua_rawseti(l, -2, (count + i) as i32 + 1);
        }
    }
    1
}

pub(crate) extern "C" fn rk_connections(l: usize) -> i32 {
    unsafe {
        let (Some(slots), Some(global)) = (signal_slots(l), gc_global(l)) else {
            return lua_raise(l, "unexpected connection layout");
        };
        let _pause = GcPause::new(global);
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, slots.len() as u32, 0);
        for (i, s) in slots.iter().enumerate() {
            create(l, 6, 0);
            lua_push_string(l, s.id().as_bytes());
            lua_rawseti(l, -2, 1);
            lua_push_bool(l, s.enabled());
            lua_rawseti(l, -2, 2);
            lua_push_bool(l, !matches!(s.handler, Handler::Engine));
            lua_rawseti(l, -2, 3);
            lua_push_bool(l, matches!(s.handler, Handler::Foreign(_) | Handler::Engine | Handler::Wait(None)));
            lua_rawseti(l, -2, 4);
            if let Handler::Luau(function, thread) = s.handler {
                lua_push_raw(l, function);
                lua_rawseti(l, -2, 5);
                lua_push_raw(l, RawValue { value: thread, extra: 0, tt: u32::from(TT_THREAD) });
                lua_rawseti(l, -2, 6);
            }
            if let Handler::Wait(Some(thread)) = s.handler {
                lua_push_raw(l, RawValue { value: thread, extra: 0, tt: u32::from(TT_THREAD) });
                lua_rawseti(l, -2, 6);
            }
            lua_rawseti(l, -2, i as i32 + 1);
        }
    }
    1
}

pub(crate) extern "C" fn rk_connection_op(l: usize) -> i32 {
    unsafe {
        let (id, op) = (lua_arg_string(l, 1), lua_arg_string(l, 2));
        let (Some(slots), Some(id), Some(op)) = (signal_slots(l), id, op) else {
            return lua_raise(l, "unexpected connection layout");
        };
        let mut done = false;
        if let Some(s) = slots.iter().find(|s| s.id() == id) {
            let (once, fired) = ((s.slot + SLOT_ONCE) as *mut u8, (s.slot + SLOT_FIRED) as *mut u8);
            let luau = matches!(s.handler, Handler::Luau(..) | Handler::Foreign(_));
            match op.as_str() {
                "disconnect" => {
                    done = disconnect_node(s.node);
                }
                "disable" if luau => {
                    if *fired == 0 {
                        *once |= ONCE_DISABLED;
                        *fired = 1;
                    }
                    done = true;
                }
                "enable" if luau => {
                    if *once & ONCE_DISABLED != 0 {
                        *once &= !ONCE_DISABLED;
                        *fired = 0;
                    }
                    done = true;
                }
                "disable" | "enable" if matches!(s.handler, Handler::Wait(_)) => {
                    done = enable_wait(s.slot, op == "enable");
                }
                _ => {}
            }
        }
        lua_push_bool(l, done);
    }
    1
}
