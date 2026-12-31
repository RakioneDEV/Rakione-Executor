// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{UPVAL_VALUE};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::roblox::state::LuaState;
use crate::core::luau::addrs::LUAC_BARRIERF_ADDR;
use crate::core::luau::heap::is_preload_closure;
use crate::core::luau::offsets::{
    MARKED, TT_FUNCTION, TT_LAST_VALUE, TT_UPVAL, T_ARRAY, T_LSIZENODE, T_NODE, T_SIZEARRAY,
};
use crate::core::luau::stack::top_slot;

#[derive(Clone, Copy)]
pub(crate) struct RawValue {
    pub(crate) value: usize,
    pub(crate) extra: u32,
    pub(crate) tt: u32,
}

pub(crate) const RAW_NIL: RawValue = RawValue { value: 0, extra: 0, tt: 0 };

pub(crate) unsafe fn read_value(addr: usize) -> RawValue {
    RawValue {
        value: *(addr as *const usize),
        extra: *((addr + 8) as *const u32),
        tt: *((addr + 12) as *const u32),
    }
}

pub(crate) unsafe fn write_value(addr: usize, v: RawValue) {
    *(addr as *mut usize) = v.value;
    *((addr + 8) as *mut u32) = v.extra;
    *((addr + 12) as *mut u32) = v.tt;
}

pub(crate) fn same_value(a: RawValue, b: RawValue) -> bool {
    let nan = |v: RawValue| v.tt == 3 && f64::from_bits(v.value as u64).is_nan();
    raw_equal(a, b) || (nan(a) && nan(b))
}

pub(crate) fn raw_equal(a: RawValue, b: RawValue) -> bool {
    a.tt == b.tt
        && match a.tt {
            0 => true,
            1 => a.value as u32 == b.value as u32,
            3 => f64::from_bits(a.value as u64) == f64::from_bits(b.value as u64),
            2 | 4 => a.value == b.value && a.extra == b.extra,
            _ => a.value == b.value,
        }
}

pub(crate) unsafe fn tstring_bytes<'a>(ts: usize) -> &'a [u8] {
    let len = *((ts + TSTRING_LEN) as *const u32) as usize;
    std::slice::from_raw_parts((ts + TSTRING_DATA) as *const u8, len)
}

pub(crate) unsafe fn thread_barrier(l: usize) {
    let thread = l as *mut LuaState;
    let global = (*thread).global;
    if (*thread).marked & 4 != 0 && !global.is_null() {
        (*thread).marked &= !4;
        (*thread).gclist = (*global).gray_again as *mut LuaState;
        (*global).gray_again = thread.cast();
    }
}

pub(crate) unsafe fn lua_push_raw(l: usize, v: RawValue) {
    thread_barrier(l);
    let top = *top_slot(l);
    write_value(top, v);
    *top_slot(l) = top + 16;
}

pub(crate) unsafe fn gc_barrier(l: usize, owner: usize, v: RawValue) {
    let f = LUAC_BARRIERF_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f != 0 && v.tt >= 5 && *((owner + MARKED) as *const u8) & 4 != 0 && *((v.value + MARKED) as *const u8) & 3 != 0 {
        let barrier: unsafe extern "C" fn(usize, usize, usize) = std::mem::transmute(f);
        barrier(l, owner, v.value);
    }
}

pub(crate) struct GcPause {
    pub(crate) global: *mut crate::core::roblox::state::GlobalState,
    pub(crate) saved: usize,
}

impl GcPause {
    pub(crate) unsafe fn new(global: *mut crate::core::roblox::state::GlobalState) -> Self {
        let saved = (*global).gc_threshold;
        (*global).gc_threshold = usize::MAX;
        GcPause { global, saved }
    }
}

impl Drop for GcPause {
    fn drop(&mut self) {
        unsafe { (*self.global).gc_threshold = self.saved };
    }
}

pub(crate) unsafe fn is_dead(global: *const crate::core::roblox::state::GlobalState, obj: usize) -> bool {
    (*((obj + MARKED) as *const u8) & 0x0b) ^ ((*global).currentwhite & 3) == 3
}

pub(crate) unsafe fn table_any(t: usize, mut f: impl FnMut(RawValue, RawValue) -> bool) -> bool {
    let array = *((t + T_ARRAY) as *const usize);
    let sizearray = *((t + T_SIZEARRAY) as *const i32);
    if array != 0 {
        for i in 0..sizearray.max(0) as usize {
            let value = read_value(array + 16 * i);
            let key = RawValue { value: ((i + 1) as f64).to_bits() as usize, extra: 0, tt: 3 };
            if value.tt != 0 && f(key, value) {
                return true;
            }
        }
    }
    let node = *((t + T_NODE) as *const usize);
    let lsizenode = *((t + T_LSIZENODE) as *const u8);
    if node != 0 && lsizenode < 31 {
        for i in 0..1usize << lsizenode {
            let n = node + 32 * i;
            let value = read_value(n);
            if value.tt == 0 {
                continue;
            }
            let mut key = read_value(n + 16);
            key.tt &= 0xf;
            if f(key, value) {
                return true;
            }
        }
    }
    false
}

pub(crate) unsafe fn table_entries(t: usize) -> Vec<(RawValue, RawValue)> {
    let mut out = Vec::new();
    table_any(t, |k, v| {
        out.push((k, v));
        false
    });
    out
}

pub(crate) unsafe fn upvalue_value(c: usize, i: usize) -> RawValue {
    let mut v = read_value(c + size_of::<crate::core::roblox::state::LClosure>() + 16 * i);
    if v.tt == TT_UPVAL {
        v = read_value(*((v.value + UPVAL_VALUE) as *const usize));
    }
    if v.tt > TT_LAST_VALUE || (v.tt == TT_FUNCTION && is_preload_closure(v.value)) {
        return RAW_NIL;
    }
    v
}

pub(crate) unsafe fn raw_index(t: usize, i: usize) -> Option<RawValue> {
    let size = *((t + T_SIZEARRAY) as *const i32) as usize;
    if (1..=size).contains(&i) {
        return Some(read_value(*((t + T_ARRAY) as *const usize) + 16 * (i - 1)));
    }
    let mut found = None;
    table_any(t, |k, v| {
        if k.tt == 3 && f64::from_bits(k.value as u64) == i as f64 {
            found = Some(v);
        }
        found.is_some()
    });
    found
}

pub(crate) unsafe fn raw_field(t: usize, name: &[u8]) -> Option<RawValue> {
    let mut found = None;
    table_any(t, |k, v| {
        let hit = k.tt == 5 && tstring_bytes(k.value) == name;
        if hit {
            found = Some(v);
        }
        hit
    });
    found
}
