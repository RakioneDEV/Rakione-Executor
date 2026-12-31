// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{LIVE_REF_REFS, LIVE_REF_THREAD, SIGNAL_CONNECTION_CONTROL, SIGNAL_CONNECTION_HEADER, SIGNAL_HEADER_FIRST, SIGNAL_HEADER_MAGIC, SIGNAL_MAGIC, SIGNAL_NODE_NEXT, SIGNAL_NODE_SLOT, SIGNAL_SLOT_LIVE_REF, SIGNAL_USERDATA_CONTROL, USERDATA_OBJECT, WAIT_SLOT_LIVE_REF, WAIT_SLOT_VTABLE_EXECUTE};
use crate::core::luau::offsets::{SIGNAL_SLOT_FIRED, SIGNAL_SLOT_ONCE};
use crate::core::exec::owned::TT_THREAD;
use crate::core::luau::addrs::{SIGNAL_DISCONNECT_ADDR, WAIT_SLOT_EXECUTE_ADDR};
use crate::core::luau::heap::gc_global;
use crate::core::luau::offsets::{LUA_REGISTRYINDEX, L_GLOBAL, TT_FUNCTION, TT_USERDATA};
use crate::core::luau::peek::{read_bytes, sig_rd};
use crate::core::luau::stack::{lua_index2addr, table_ptr};
use crate::core::luau::values::{RAW_NIL, RawValue, raw_index, read_value};

pub(crate) enum Handler {
    Luau(RawValue, usize),
    Foreign(Option<(RawValue, usize)>),
    Wait(Option<usize>),
    Engine,
}

pub(super) struct SignalSlot {
    pub(super) node: usize,
    pub(super) slot: usize,
    pub(super) handler: Handler,
}

pub(super) const SLOT_ONCE: usize = SIGNAL_SLOT_ONCE;

pub(super) const SLOT_FIRED: usize = SIGNAL_SLOT_FIRED;

pub(super) const ONCE_DISABLED: u8 = 2;

impl SignalSlot {
    pub(super) fn id(&self) -> String {
        let live = match self.handler {
            Handler::Engine => None,
            Handler::Wait(_) => sig_rd(self.slot + WAIT_SLOT_LIVE_REF),
            _ => sig_rd(self.slot + SIGNAL_SLOT_LIVE_REF),
        };
        let refs = live.filter(|live| *live >= 0x10000).and_then(|live| sig_rd(live + LIVE_REF_REFS)).unwrap_or(0);
        format!("{:x}:{:x}:{refs:x}", self.node, self.slot)
    }

    pub(super) fn enabled(&self) -> bool {
        match self.handler {
            Handler::Wait(_) => !is_wait_disabled(self.slot),
            _ => self.flag(SLOT_FIRED) == 0,
        }
    }

    pub(super) fn flag(&self, offset: usize) -> u8 {
        match self.handler {
            Handler::Engine | Handler::Wait(_) => 0,
            _ => sig_rd(self.slot + offset).unwrap_or(0) as u8,
        }
    }
}

unsafe fn waiting_thread(slot: usize, global: usize, registry: usize) -> Option<usize> {
    let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
    let live = rd(slot + WAIT_SLOT_LIVE_REF)?;
    if rd(live)? != live || rd(rd(live + LIVE_REF_THREAD)? + L_GLOBAL)? != global {
        return None;
    }
    let refs = rd(live + LIVE_REF_REFS)?;
    let thread = |r: usize| raw_index(registry, r).filter(|v| v.tt == u32::from(TT_THREAD)).map(|v| v.value);
    thread(refs & 0xffff_ffff).or_else(|| thread(refs >> 32))
}

const SLOT_EXECUTE: usize = WAIT_SLOT_VTABLE_EXECUTE;

extern "C" fn ignore_event() {}

fn disabled_wait_vtable() -> Option<(usize, usize)> {
    use std::sync::atomic::Ordering::Relaxed;
    static VTABLE: std::sync::OnceLock<Option<(usize, [usize; 8])>> = std::sync::OnceLock::new();
    let vtable = VTABLE.get_or_init(|| {
        let original = WAIT_SLOT_VTABLE.load(Relaxed);
        let execute = WAIT_SLOT_EXECUTE_ADDR.load(Relaxed);
        if original == 0 || execute == 0 || sig_rd(original + SLOT_EXECUTE * 8)? != execute {
            return None;
        }
        let mut copy = [0usize; 8];
        for (i, word) in copy.iter_mut().enumerate() {
            *word = sig_rd(original - 16 + i * 8)?;
        }
        copy[2 + SLOT_EXECUTE] = ignore_event as *const () as usize;
        Some((original, copy))
    });
    vtable.as_ref().map(|(original, copy)| (*original, copy.as_ptr() as usize + 16))
}

static WAIT_SLOT_VTABLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) unsafe fn enable_wait(slot: usize, on: bool) -> bool {
    let Some(current) = sig_rd(slot) else { return false };
    let _ = WAIT_SLOT_VTABLE.compare_exchange(0, current, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
    let Some((original, disabled)) = disabled_wait_vtable() else { return false };
    if current != original && current != disabled {
        return false;
    }
    *(slot as *mut usize) = if on { original } else { disabled };
    true
}

fn is_wait_disabled(slot: usize) -> bool {
    WAIT_SLOT_VTABLE.load(std::sync::atomic::Ordering::Relaxed) != 0
        && disabled_wait_vtable().is_some_and(|(_, disabled)| sig_rd(slot) == Some(disabled))
}

fn is_wait_slot(slot: usize) -> bool {
    const NAME: &[u8] = b"N3RBX3Lua14WaitScriptSlotE\0";
    let name = || sig_rd(sig_rd(sig_rd(slot)?.checked_sub(8)?)?.checked_add(8)?);
    name().and_then(|n| read_bytes(n, NAME.len())).is_some_and(|n| n == NAME)
}

pub(crate) unsafe fn live_lua_ref(live: usize, global: usize, registry: usize) -> Option<Handler> {
    let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
    if rd(live)? != live {
        return None;
    }
    let thread = rd(live + LIVE_REF_THREAD)?;
    if u32::from((rd(thread)? >> 8) as u8) != u32::from(TT_THREAD) {
        return None;
    }
    let own = rd(thread + L_GLOBAL)? == global;
    let registry = if own { registry } else { table_ptr(thread, LUA_REGISTRYINDEX) };
    if registry == 0 {
        return Some(Handler::Foreign(None));
    }
    let refs = rd(live + LIVE_REF_REFS)?;
    let get = |r: usize| raw_index(registry, r).unwrap_or(RAW_NIL);
    let (a, b) = (get(refs & 0xffff_ffff), get(refs >> 32));
    let (function, thread) = if a.tt == TT_FUNCTION { (a, b) } else { (b, a) };
    let found = (function.tt == TT_FUNCTION && thread.tt == u32::from(TT_THREAD)).then_some((function, thread.value));
    if own {
        found.map(|(function, thread)| Handler::Luau(function, thread))
    } else {
        Some(Handler::Foreign(found))
    }
}

pub(super) unsafe fn foreign_waiting_thread(slot: usize, global: usize) -> Option<usize> {
    let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
    let owner = rd(rd(rd(slot + WAIT_SLOT_LIVE_REF)? + LIVE_REF_THREAD)? + L_GLOBAL)?;
    if owner == global {
        return None;
    }
    let registry = table_ptr(rd(rd(slot + WAIT_SLOT_LIVE_REF)? + LIVE_REF_THREAD)?, LUA_REGISTRYINDEX);
    if registry == 0 {
        return None;
    }
    waiting_thread(slot, owner, registry)
}

pub(super) unsafe fn signal_slots(l: usize) -> Option<Vec<SignalSlot>> {
    let tv = lua_index2addr(l, 1);
    if tv == 0 || read_value(tv).tt != TT_USERDATA {
        return None;
    }
    let ud = read_value(tv).value;
    let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
    let own = rd(ud + USERDATA_OBJECT).filter(|&n| n != 0)?;
    let ctrl = rd(own + SIGNAL_CONNECTION_CONTROL).filter(|&c| c != 0)?;
    let header = rd(own + SIGNAL_CONNECTION_HEADER)?;
    if rd(ud + SIGNAL_USERDATA_CONTROL)? != ctrl || rd(header + SIGNAL_HEADER_MAGIC)? as u32 != SIGNAL_MAGIC as u32 {
        return None;
    }
    let global = gc_global(l)? as usize;
    let registry = table_ptr(l, LUA_REGISTRYINDEX);
    if registry == 0 {
        return None;
    }
    let handler = |slot: usize| live_lua_ref(rd(slot + SIGNAL_SLOT_LIVE_REF)?, global, registry);
    let mut slots = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut node = rd(header + SIGNAL_HEADER_FIRST)?;
    while node >= 0x10000 && seen.insert(node) {
        if let Some(slot) = rd(node + SIGNAL_NODE_SLOT).filter(|&s| node != own && s != 0) {
            let other = || if is_wait_slot(slot) { Handler::Wait(waiting_thread(slot, global, registry)) } else { Handler::Engine };
            slots.push(SignalSlot { node, slot, handler: handler(slot).unwrap_or_else(other) });
        }
        node = rd(node + SIGNAL_NODE_NEXT).unwrap_or(0);
    }
    Some(slots)
}

pub(super) unsafe fn disconnect_node(node: usize) -> bool {
    let f = SIGNAL_DISCONNECT_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f != 0 {
        let disconnect: unsafe extern "C" fn(*const usize) = std::mem::transmute(f);
        disconnect(&node);
    }
    f != 0
}
