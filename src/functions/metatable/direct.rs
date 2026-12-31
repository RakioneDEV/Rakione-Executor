// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::state::{GlobalState, LuaState};
use std::mem::offset_of;
use crate::core::logging::log;
use crate::core::luau::addrs::{LUAU_LOAD_ADDR, LUA_GETMETATABLE_ADDR};
use crate::core::luau::offsets::{L_GLOBAL, TT_STRING, TT_USERDATA};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::stack::{table_ptr, top_slot};
use crate::core::luau::types::GetMetatableFn;
use crate::core::luau::values::{lua_push_raw, raw_field, tstring_bytes};

pub(super) const TM_COUNT: usize = 21;

pub(super) const G_TMNAME: usize = offset_of!(GlobalState, tmname);

const DIRECT_EVENTS: [(&[u8], usize); 3] = [(b"__index", 0x960), (b"__newindex", 0x968), (b"__namecall", 0x970)];

struct Unfrozen {
    closures: [usize; 3],
    handlers: [usize; 3],
}

static UNFROZEN_MT: std::sync::Mutex<std::collections::BTreeMap<usize, Unfrozen>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

unsafe fn direct_event_closures(mt: usize) -> [usize; 3] {
    DIRECT_EVENTS.map(|(event, _)| raw_field(mt, event).map_or(0, |v| v.value))
}

unsafe fn direct_handler_slot(l: usize, i: usize) -> usize {
    const INSTANCE_UD_TAG: usize = 0x3b;
    *((l + L_GLOBAL) as *const usize) + INSTANCE_UD_TAG * 72 + DIRECT_EVENTS[i].1
}

pub(super) unsafe fn track_metamethod_assign(l: usize, mt: usize, readonly: bool) {
    if !is_instance_mt(mt) {
        return;
    }
    let mut unfrozen = UNFROZEN_MT.lock().unwrap_or_else(|e| e.into_inner());
    if !readonly {
        unfrozen.entry(mt).or_insert_with(|| Unfrozen {
            closures: direct_event_closures(mt),
            handlers: std::array::from_fn(|i| take_direct_handler(l, i)),
        });
    } else if let Some(old) = unfrozen.remove(&mt) {
        let now = direct_event_closures(mt);
        for i in 0..DIRECT_EVENTS.len() {
            if old.handlers[i] != 0 && old.closures[i] == now[i] {
                *(direct_handler_slot(l, i) as *mut usize) = old.handlers[i];
            }
        }
    }
}

unsafe fn is_instance_mt(mt: usize) -> bool {
    raw_field(mt, b"__type")
        .is_some_and(|v| v.tt == TT_STRING && tstring_bytes(v.value) == b"Instance")
}

unsafe fn instance_mt(l: usize) -> Option<usize> {
    let getmetatable = LUA_GETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if getmetatable == 0 {
        return None;
    }
    let global = (*(l as *const LuaState)).global as usize;
    let game = raw_field((*((global - 0x90) as *const LuaState)).gt as usize, b"game")?;
    if game.tt != TT_USERDATA {
        return None;
    }
    let getmetatable: GetMetatableFn = std::mem::transmute(getmetatable);
    let top = *top_slot(l);
    lua_push_raw(l, game);
    let mt = if getmetatable(l, -1) { table_ptr(l, -1) } else { 0 };
    *top_slot(l) = top;
    (mt != 0 && is_instance_mt(mt)).then_some(mt)
}

pub(crate) unsafe fn instance_mt_using(l: usize, c: usize) -> Option<(usize, &'static [u8])> {
    let mt = instance_mt(l)?;
    let i = direct_event_closures(mt).iter().position(|&f| f == c)?;
    Some((mt, DIRECT_EVENTS[i].0))
}

pub(crate) unsafe fn disable_direct_access(l: usize, mt: usize, event: &[u8]) {
    let Some(i) = DIRECT_EVENTS.iter().position(|(e, _)| *e == event) else {
        return;
    };
    if !is_instance_mt(mt) {
        return;
    }
    let handler = take_direct_handler(l, i);
    if handler != 0 {
        log!(&format!("{}: disabled direct Instance handler {handler:#x}", String::from_utf8_lossy(event)));
    }
    let mut unfrozen = UNFROZEN_MT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(u) = unfrozen.get_mut(&mt) {
        u.handlers[i] = 0;
    }
}

pub(crate) unsafe fn disable_index_direct(l: usize) {
    if let Some(mt) = instance_mt(l) {
        disable_direct_access(l, mt, b"__index");
    } else {
        log!("spoof: could not find the Instance metatable to disable the direct __index handler");
    }
}

unsafe fn take_direct_handler(l: usize, i: usize) -> usize {
    let slot = direct_handler_slot(l, i);
    let engine = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    match sig_rd(slot) {
        Some(0) => 0,
        Some(f) if engine != 0 && f.abs_diff(engine) < 0x1000_0000 => {
            *(slot as *mut usize) = 0;
            f
        }
        other => {
            log!(&format!("direct handler slot unexpected ({other:x?}), left alone"));
            0
        }
    }
}
