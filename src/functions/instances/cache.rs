// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{INSTANCE_USERDATA_SIZE, LUA_REGISTRYINDEX, PUSH_INSTANCE_GETP_CALL, PUSH_INSTANCE_KEY_REF, PUSH_INSTANCE_SETP_CALL, PUSH_INSTANCE_TAG_REF, TT_USERDATA, USERDATA_CONTROL, USERDATA_LEN, USERDATA_OBJECT, USERDATA_TAG};
use crate::core::logging::log;
use crate::core::luau::addrs::PUSH_INSTANCE_ADDR;
use crate::core::luau::offsets::TT_TABLE;
use crate::core::luau::stack::{
    lua_index2addr, lua_push_bool, lua_push_nil, lua_pushvalue, top_slot,
};
use crate::core::luau::thunk::lua_raise;

pub(crate) struct InstCache {
    pub(crate) push: unsafe extern "C" fn(usize, usize),
    pub(super) getp: unsafe extern "C" fn(usize, i32, usize, i32) -> i32,
    pub(super) setp: unsafe extern "C" fn(usize, i32, usize, i32),
    pub(super) key: usize,
    pub(super) tag: i32,
}

pub(crate) unsafe fn inst_cache() -> Option<InstCache> {
    let f = PUSH_INSTANCE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        return None;
    }
    let rel = |at: usize| (f + at + 4).wrapping_add_signed(((f + at) as *const i32).read_unaligned() as isize);
    Some(InstCache {
        push: std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(f),
        getp: std::mem::transmute::<usize, unsafe extern "C" fn(usize, i32, usize, i32) -> i32>(rel(PUSH_INSTANCE_GETP_CALL)),
        setp: std::mem::transmute::<usize, unsafe extern "C" fn(usize, i32, usize, i32)>(rel(PUSH_INSTANCE_SETP_CALL)),
        key: rel(PUSH_INSTANCE_KEY_REF),
        tag: (rel(PUSH_INSTANCE_TAG_REF) as *const i32).read_unaligned(),
    })
}

impl InstCache {
    pub(crate) unsafe fn arg(&self, l: usize, idx: i32) -> Option<(usize, usize)> {
        let a = lua_index2addr(l, idx);
        if a == 0 || *((a + 12) as *const u32) != TT_USERDATA {
            return None;
        }
        let u = *(a as *const usize);
        if u < 0x10000 || *((u + USERDATA_TAG) as *const u8) as i32 != self.tag || *((u + USERDATA_LEN) as *const i32) != INSTANCE_USERDATA_SIZE as i32 {
            return None;
        }
        let inst = *((u + USERDATA_OBJECT) as *const usize);
        (inst >= 0x10000).then_some((u, inst))
    }

    pub(super) unsafe fn push_table(&self, l: usize) -> bool {
        if (self.getp)(l, LUA_REGISTRYINDEX, self.key, 0) as u32 == TT_TABLE {
            return true;
        }
        *top_slot(l) -= 16;
        log!("instance cache: table not found in this VM's registry");
        false
    }
}

pub(crate) extern "C" fn rk_cloneref(l: usize) -> i32 {
    unsafe {
        let Some(c) = inst_cache() else {
            log!("cloneref: push_instance unresolved, returning the same reference");
            lua_pushvalue(l, 1);
            return 1;
        };
        let Some((u, inst)) = c.arg(l, 1) else {
            return lua_raise(l, "cloneref: expected an Instance");
        };
        if !c.push_table(l) {
            return lua_raise(l, "cloneref: instance cache not found");
        }
        (c.getp)(l, -1, inst, 0);
        lua_push_nil(l);
        (c.setp)(l, -3, inst, 0);
        (c.push)(l, u + USERDATA_OBJECT);
        lua_pushvalue(l, -2);
        (c.setp)(l, -4, inst, 0);
    }
    1
}

pub(crate) extern "C" fn rk_cache_invalidate(l: usize) -> i32 {
    unsafe {
        let Some(c) = inst_cache() else {
            return lua_raise(l, "cache.invalidate: push_instance unresolved");
        };
        let Some((_, inst)) = c.arg(l, 1) else {
            return lua_raise(l, "cache.invalidate: expected an Instance");
        };
        if !c.push_table(l) {
            return lua_raise(l, "cache.invalidate: instance cache not found");
        }
        lua_push_nil(l);
        (c.setp)(l, -2, inst, 0);
    }
    0
}

pub(crate) extern "C" fn rk_cache_iscached(l: usize) -> i32 {
    unsafe {
        let Some(c) = inst_cache() else {
            return lua_raise(l, "cache.iscached: push_instance unresolved");
        };
        let Some((_, inst)) = c.arg(l, 1) else {
            return lua_raise(l, "cache.iscached: expected an Instance");
        };
        if !c.push_table(l) {
            return lua_raise(l, "cache.iscached: instance cache not found");
        }
        let cached = (c.getp)(l, -1, inst, 0) != 0;
        lua_push_bool(l, cached);
    }
    1
}

pub(crate) extern "C" fn rk_cache_replace(l: usize) -> i32 {
    unsafe {
        let Some(c) = inst_cache() else {
            return lua_raise(l, "cache.replace: push_instance unresolved");
        };
        let (Some((ua, a)), Some((_, b))) = (c.arg(l, 1), c.arg(l, 2)) else {
            return lua_raise(l, "cache.replace: expected two Instances");
        };
        if !c.push_table(l) {
            return lua_raise(l, "cache.replace: instance cache not found");
        }
        let ctrl = *((ua + USERDATA_CONTROL) as *const usize);
        if a != b && ctrl >= 0x10000 {
            (*((ctrl + 8) as *const std::sync::atomic::AtomicU64)).fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        lua_pushvalue(l, 2);
        (c.setp)(l, -2, a, 0);
    }
    0
}
