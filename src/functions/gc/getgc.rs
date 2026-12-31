// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, INSTANCE_USERDATA_SIZE, USERDATA_HEAD, USERDATA_LEN, USERDATA_OBJECT, USERDATA_TAG};
use crate::core::logging::log;
use crate::core::luau::addrs::LUA_CREATETABLE_ADDR;
use crate::core::luau::heap::{collect_gc_objects, fill_gc_array, gc_global, push_gc_array};
use crate::core::luau::offsets::{MAX_GC_RESULTS, TT_FUNCTION, TT_TABLE, TT_USERDATA};
use crate::core::luau::stack::{
    lua_arg_bool, lua_index2addr, lua_push_string, table_ptr};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{GcPause, RawValue, read_value, table_entries};
use crate::core::luau::vm;
use crate::functions::compat::strict;
use crate::functions::debug::info::closure_debugname;
use crate::functions::instances::lookup::instance_of;
use std::collections::HashSet;

unsafe fn push_weak_array(l: usize, n: usize) {
    let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
    create(l, n as u32, 0);
    create(l, 0, 1);
    lua_push_string(l, b"kvs");
    vm::set_field(l, -2, c"__mode");
    vm::set_metatable(l, -2);
}

pub(crate) extern "C" fn rk_getgc(l: usize) -> i32 {
    unsafe {
        let include_tables = lua_arg_bool(l, 0);
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getgc: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let wanted = |tt| tt == TT_FUNCTION || tt == TT_USERDATA || (include_tables && tt == TT_TABLE);
        let mut objs = collect_gc_objects(global, wanted);
        push_weak_array(l, (objs.len() + 2).min(MAX_GC_RESULTS));
        objs = collect_gc_objects(global, wanted);
        if strict() {
            objs.retain(|&(addr, tt)| {
                tt != TT_FUNCTION
                    || *((addr + CL_IS_C) as *const u8) == 0
                    || !closure_debugname(addr).is_some_and(|n| n.starts_with(b"__rk_"))
            });
        }
        fill_gc_array(l, &objs);
        log!(&format!("getgc: {} objects (include_tables={include_tables})", objs.len()));
    }
    1
}

pub(crate) unsafe fn instance_ptr(v: RawValue) -> Option<usize> {
    if v.tt != TT_USERDATA || *((v.value + USERDATA_LEN) as *const i32) != INSTANCE_USERDATA_SIZE as i32 {
        return None;
    }
    Some(*((v.value + USERDATA_OBJECT) as *const usize)).filter(|&p| p >= 0x10000)
}

pub(crate) extern "C" fn rk_heap_instances(l: usize) -> i32 {
    unsafe {
        let tv = lua_index2addr(l, 1);
        if tv == 0 || instance_ptr(read_value(tv)).is_none() {
            return lua_raise(l, "getinstances: no sample Instance");
        }
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getinstances: VM primitives unresolved");
        };
        let kind = |u: usize| {
            (*((u + USERDATA_TAG) as *const u8), *((u + USERDATA_LEN) as *const i32), *((u + USERDATA_HEAD) as *const usize))
        };
        let sample = kind(read_value(tv).value);
        let _pause = GcPause::new(global);
        let mut objs = collect_gc_objects(global, |tt| tt == TT_USERDATA);
        let mut seen = HashSet::new();
        objs.retain(|&(value, tt)| {
            kind(value) == sample
                && instance_of(RawValue { value, extra: 0, tt }).is_some_and(|(object, _)| seen.insert(object))
        });
        push_gc_array(l, &objs);
        log!(&format!("getinstances: {} in the heap", objs.len()));
    }
    1
}

pub(crate) unsafe fn push_scripts_where(l: usize, keep: impl Fn(usize) -> bool) {
    let mut objs: Vec<(usize, u32)> = Vec::new();
    for (_, v) in table_entries(table_ptr(l, 1)) {
        if instance_ptr(v).is_some_and(&keep) {
            objs.push((v.value, v.tt));
        }
    }
    push_gc_array(l, &objs);
}
