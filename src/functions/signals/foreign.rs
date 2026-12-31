// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{USERDATA_OBJECT};
use std::sync::atomic::Ordering::Relaxed;

use crate::core::logging::log;
use crate::core::roblox::state::{CallInfo, LuaState};
use crate::core::luau::addrs::{LUA_NEWTHREAD_ADDR, LUA_RESUME_REAL_ADDR};
use crate::core::luau::heap::gc_global;
use crate::core::luau::offsets::{TT_STRING, TT_USERDATA};
use crate::core::luau::stack::{base_slot, lua_push_string, top_slot};
use crate::core::luau::sec_ctx::current_sec_ctx;
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::values::{GcPause, RawValue, lua_push_raw, read_value, thread_barrier, tstring_bytes};
use crate::functions::instances::cache::{InstCache, inst_cache};
use crate::functions::signals::slots::{
    Handler, SLOT_FIRED, SLOT_ONCE, disconnect_node, foreign_waiting_thread, signal_slots,
};

const MAX_ARGS: usize = 8;

enum Arg {
    Plain(RawValue),
    Text(Vec<u8>),
    Instance(usize),
}

unsafe fn arguments(l: usize, cache: &InstCache) -> Option<Vec<Arg>> {
    let (base, top) = (*base_slot(l), *top_slot(l));
    let count = (top - base) / 16 - 1;
    if count > MAX_ARGS {
        return None;
    }
    (0..count)
        .map(|i| {
            let value = read_value(base + (i + 1) * 16);
            match value.tt {
                TT_STRING => Some(Arg::Text(tstring_bytes(value.value).to_vec())),
                TT_USERDATA => cache.arg(l, i as i32 + 2).map(|(u, _)| Arg::Instance(u + USERDATA_OBJECT)),
                tt if tt < TT_STRING => Some(Arg::Plain(value)),
                _ => None,
            }
        })
        .collect()
}

unsafe fn push(l: usize, cache: &InstCache, args: &[Arg]) {
    for arg in args {
        thread_barrier(l);
        match arg {
            Arg::Plain(value) => lua_push_raw(l, *value),
            Arg::Text(text) => lua_push_string(l, text),
            Arg::Instance(shared) => (cache.push)(l, *shared),
        }
    }
}

unsafe fn resume(thread: usize, nargs: usize) {
    let resume = LUA_RESUME_REAL_ADDR.load(Relaxed);
    let resume: unsafe extern "C" fn(usize, usize, i32) -> i32 = std::mem::transmute(resume);
    let ctx = current_sec_ctx() as *mut usize;
    let saved = (!ctx.is_null()).then(|| [0, 1, 2, 3, 5, 6].map(|i| (i, *ctx.add(i))));
    let status = resume(thread, 0, nargs as i32);
    for (i, word) in saved.into_iter().flatten() {
        *ctx.add(i) = word;
    }
    if status > 1 {
        log!(&format!("firesignal: handler in another VM ended with status {status}"));
    }
}

pub(crate) extern "C" fn rk_fire_foreign(l: usize) -> i32 {
    unsafe {
        let newthread = LUA_NEWTHREAD_ADDR.load(Relaxed);
        let (Some(slots), Some(global), Some(cache)) = (signal_slots(l), gc_global(l), inst_cache()) else {
            return lua_raise(l, "firesignal: unexpected connection layout");
        };
        if newthread == 0 || LUA_RESUME_REAL_ADDR.load(Relaxed) == 0 {
            return 0;
        }
        let Some(args) = arguments(l, &cache) else { return 0 };
        let newthread: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(newthread);
        let _pause = GcPause::new(global);
        for s in slots {
            match s.handler {
                Handler::Foreign(Some((function, connector))) if s.enabled() => {
                    let top = *top_slot(connector);
                    let ci = (*(connector as *const LuaState)).ci as *const CallInfo;
                    let room = top + 16 <= (*ci).top as usize;
                    if !room {
                        log!("firesignal: no room to start a handler in another VM");
                        continue;
                    }
                    thread_barrier(connector);
                    let new = newthread(connector);
                    lua_push_raw(new, function);
                    if s.flag(SLOT_ONCE) == 1 {
                        *((s.slot + SLOT_FIRED) as *mut u8) = 1;
                        disconnect_node(s.node);
                    }
                    push(new, &cache, &args);
                    resume(new, args.len());
                    *top_slot(connector) -= 16;
                }
                Handler::Wait(None) if s.enabled() => {
                    let Some(thread) = foreign_waiting_thread(s.slot, global as usize) else { continue };
                    push(thread, &cache, &args);
                    resume(thread, args.len());
                    disconnect_node(s.node);
                }
                _ => {}
            }
        }
    }
    0
}
