// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C, CL_P, MODULE_MAIN_STATE, MODULE_MAIN_VM, MODULE_VM_MAP, MODULE_VM_MAP_FIRST, MODULE_VM_NODE_STATE, MODULE_VM_NODE_VM, P_SOURCE};
use crate::core::luau::values::thread_barrier;
use crate::core::luau::addrs::LUA_NEWTHREAD_ADDR;
use crate::core::roblox::state::{GlobalState, LuaState};
use std::mem::offset_of;
use crate::core::exec::owned::{TT_THREAD, is_owned};
use crate::core::logging::log;
use crate::core::luau::addrs::{INSTANCE_PUSH_ADDR, LUA_CREATETABLE_ADDR};
use crate::core::luau::heap::{collect_gc_objects, gc_global, push_gc_array};
use crate::core::luau::offsets::{L_EXTRA, L_GLOBAL, TT_FUNCTION, TT_STRING, TT_TABLE, TT_USERDATA, X_SCRIPT};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::stack::{lua_push_bool, lua_arg_bool, lua_index2addr, lua_push_nil, lua_rawseti, table_ptr, top_slot};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{
    GcPause, RawValue, lua_push_raw, read_value, table_any, table_entries, tstring_bytes,
};
use crate::functions::closures::checks::is_executor_closure;
use crate::functions::gc::getgc::{instance_ptr, push_scripts_where};
use crate::functions::identity::caps::{is_exec_thread, thread_extra};
use crate::functions::instances::lookup::arg_instance;

pub(crate) extern "C" fn rk_running_scripts(l: usize) -> i32 {
    unsafe {
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getrunningscripts: VM primitives unresolved");
        };
        if table_ptr(l, 1) == 0 {
            return lua_raise(l, "getrunningscripts: table expected");
        }
        let _pause = GcPause::new(global);
        let thread = u32::from(TT_THREAD);
        let mut running = std::collections::HashSet::new();
        let mut envs = std::collections::HashSet::new();
        let mut sources: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
        for (addr, tt) in collect_gc_objects(global, |tt| tt == TT_FUNCTION || tt == thread) {
            if tt == thread {
                let extra = *((addr + L_EXTRA) as *const usize);
                let alive = sig_rd(extra.wrapping_add(X_SCRIPT + 8))
                    .and_then(|ctrl| sig_rd(ctrl.wrapping_add(8)))
                    .is_some_and(|count| count as isize >= 0);
                if alive && !is_owned(addr) {
                    running.extend(sig_rd(extra.wrapping_add(X_SCRIPT)));
                }
                continue;
            }
            let env = *((addr + CL_ENV) as *const usize);
            if *((addr + CL_IS_C) as *const u8) != 0 || env == 0 || is_executor_closure(addr) || !envs.insert(env) {
                continue;
            }
            let named = table_any(env, |k, v| {
                let found = k.tt == TT_STRING && tstring_bytes(k.value) == b"script";
                if found {
                    running.extend(instance_ptr(v));
                }
                found
            });
            let proto = *((addr + CL_P) as *const usize);
            let source = if named || proto == 0 { 0 } else { *((proto + P_SOURCE) as *const usize) };
            if source != 0 {
                let source = tstring_bytes(source);
                sources.insert(source.strip_prefix(b"=").unwrap_or(source));
            }
        }
        if table_ptr(l, 2) != 0 {
            let scripts: std::collections::HashMap<usize, RawValue> =
                table_entries(table_ptr(l, 1)).into_iter().map(|(k, v)| (k.value, v)).collect();
            let mut by_name: std::collections::HashMap<&[u8], Vec<usize>> = std::collections::HashMap::new();
            for (i, name) in table_entries(table_ptr(l, 2)) {
                let script = scripts.get(&i.value).and_then(|v| instance_ptr(*v));
                if let (TT_STRING, Some(script)) = (name.tt, script) {
                    by_name.entry(tstring_bytes(name.value)).or_default().push(script);
                }
            }
            for source in &sources {
                if let Some([only]) = by_name.get(source).map(Vec::as_slice) {
                    running.insert(*only);
                }
            }
        }
        push_scripts_where(l, |inst| running.contains(&inst));
        log!(&format!("getrunningscripts: {} envs, {} script pointers", envs.len(), running.len()));
    }
    1
}

fn module_state(inst: usize, vm: usize, any: Option<u8>) -> Option<u8> {
    let first = sig_rd(inst + MODULE_MAIN_VM)? & !7;
    if first == vm || (first != 0 && Some(sig_rd(inst + MODULE_MAIN_STATE)? as u8) == any) {
        return Some(sig_rd(inst + MODULE_MAIN_STATE)? as u8);
    }
    let map = sig_rd(inst + MODULE_VM_MAP)? & !7;
    if map == 0 {
        return Some(0);
    }
    let mut node = sig_rd(map + MODULE_VM_MAP_FIRST)?;
    for _ in 0..256 {
        if node == 0 {
            break;
        }
        if sig_rd(node + MODULE_VM_NODE_VM)? == vm || Some(sig_rd(node + MODULE_VM_NODE_STATE)? as u8) == any {
            return Some(sig_rd(node + MODULE_VM_NODE_STATE)? as u8);
        }
        node = sig_rd(node)?;
    }
    Some(0)
}

pub(crate) extern "C" fn rk_loaded_modules(l: usize) -> i32 {
    unsafe {
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getloadedmodules: VM primitives unresolved");
        };
        if table_ptr(l, 1) == 0 {
            return lua_raise(l, "getloadedmodules: table expected");
        }
        let vm = sig_rd(global as usize + offset_of!(GlobalState, mainthread)).unwrap_or(0);
        if vm < 0x10000 || sig_rd(vm.wrapping_add(L_GLOBAL)) != Some(global as usize) {
            return lua_raise(l, "getloadedmodules: main thread not found");
        }
        const REQUIRED: u8 = 3;
        let any = lua_arg_bool(l, 1).then_some(REQUIRED);
        let _pause = GcPause::new(global);
        push_scripts_where(l, |inst| module_state(inst, vm, any) == Some(REQUIRED));
    }
    1
}

pub(crate) unsafe fn push_weak_instance(l: usize, shared: [usize; 2]) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let push = INSTANCE_PUSH_ADDR.load(Ordering::Relaxed);
    let ctrl = shared[1];
    if push == 0 || shared[0] == 0 || ctrl == 0 || sig_rd(ctrl + 8).is_none() || sig_rd(ctrl + 16).is_none() {
        return lua_push_nil(l);
    }
    let strong = &*((ctrl + 8) as *const AtomicUsize);
    let locked = strong.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| (n != usize::MAX).then(|| n + 1));
    if locked.is_err() {
        return lua_push_nil(l);
    }
    let push: unsafe extern "C" fn(usize, *const [usize; 2]) = std::mem::transmute(push);
    push(l, &shared);
    if strong.fetch_sub(1, Ordering::AcqRel) == 0 {
        type CtrlFn = unsafe extern "C" fn(usize);
        let vt = *(ctrl as *const usize);
        let on_zero_shared: CtrlFn = std::mem::transmute(*((vt + 0x10) as *const usize));
        on_zero_shared(ctrl);
        if (&*((ctrl + 16) as *const AtomicUsize)).fetch_sub(1, Ordering::AcqRel) == 0 {
            let on_zero_weak: CtrlFn = std::mem::transmute(*((vt + 0x20) as *const usize));
            on_zero_weak(ctrl);
        }
    }
}

pub(crate) extern "C" fn rk_getcallingscript(l: usize) -> i32 {
    unsafe {
        let script = thread_extra(l).and_then(|e| Some([sig_rd(e + X_SCRIPT)?, sig_rd(e + X_SCRIPT + 8)?]));
        push_weak_instance(l, script.unwrap_or([0, 0]));
    }
    1
}

pub(crate) extern "C" fn rk_thread_scripts(l: usize) -> i32 {
    unsafe {
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getrunningscripts: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let mut found = std::collections::BTreeMap::new();
        for (addr, _) in collect_gc_objects(global, |tt| tt == u32::from(TT_THREAD)) {
            if let Some((object, ctrl)) = thread_script(addr).filter(|_| !is_owned(addr)) {
                found.insert(ctrl, object);
            }
        }
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, 0, 0);
        let mut n = 0;
        for (ctrl, object) in found {
            push_weak_instance(l, [object, ctrl]);
            if read_value(*top_slot(l) - 16).tt == TT_USERDATA {
                n += 1;
                lua_rawseti(l, -2, n);
            } else {
                *top_slot(l) -= 16;
            }
        }
    }
    1
}

pub(super) fn thread_script(thread: usize) -> Option<(usize, usize)> {
    let extra = sig_rd(thread + L_EXTRA)?;
    let (object, ctrl) = (sig_rd(extra + X_SCRIPT)?, sig_rd(extra + X_SCRIPT + 8)?);
    if object < 0x10000 || (sig_rd(ctrl + 8)? as i64) < 0 {
        return None;
    }
    Some((object, ctrl))
}

pub(crate) extern "C" fn rk_getscriptfromthread(l: usize) -> i32 {
    unsafe {
        let tv = lua_index2addr(l, 1);
        if tv == 0 || read_value(tv).tt != u32::from(TT_THREAD) {
            return lua_raise(l, "invalid argument #1 to 'getscriptfromthread' (thread expected)");
        }
        let thread = read_value(tv).value;
        let (object, ctrl) = thread_script(thread).filter(|_| !is_owned(thread)).unwrap_or((0, 0));
        push_weak_instance(l, [object, ctrl]);
    }
    1
}

unsafe fn finished(thread: usize) -> bool {
    let t = &*(thread as *const LuaState);
    match t.status {
        0 => t.ci == t.base_ci && t.top == t.base,
        status => status > 1,
    }
}

pub(crate) extern "C" fn rk_getscriptthread(l: usize) -> i32 {
    unsafe {
        let Some(script) = arg_instance(l, 1) else {
            return lua_raise(l, "invalid argument #1 to 'getscriptthread' (script expected)");
        };
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getscriptthread: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let found = collect_gc_objects(global, |tt| tt == u32::from(TT_THREAD))
            .into_iter()
            .find(|&(t, _)| thread_script(t) == Some(script) && !is_owned(t) && !finished(t));
        match found {
            Some((value, tt)) => lua_push_raw(l, RawValue { value, extra: 0, tt }),
            None => lua_push_nil(l),
        }
    }
    1
}

pub(crate) extern "C" fn rk_isexecutorthread(l: usize) -> i32 {
    unsafe {
        let tv = lua_index2addr(l, 1);
        if tv == 0 || read_value(tv).tt != u32::from(TT_THREAD) {
            return lua_raise(l, "invalid argument #1 to 'isexecutorthread' (thread expected)");
        }
        lua_push_bool(l, is_exec_thread(read_value(tv).value));
    }
    1
}

pub(crate) extern "C" fn rk_getallthreads(l: usize) -> i32 {
    unsafe {
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getallthreads: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        push_gc_array(l, &collect_gc_objects(global, |tt| tt == u32::from(TT_THREAD)));
    }
    1
}

pub(crate) extern "C" fn rk_threadenv(l: usize) -> i32 {
    unsafe {
        let tv = lua_index2addr(l, 1);
        if tv == 0 || read_value(tv).tt != u32::from(TT_THREAD) {
            return lua_raise(l, "invalid argument #1 to 'gettenv' (thread expected)");
        }
        let thread = read_value(tv).value as *const LuaState;
        lua_push_raw(l, RawValue { value: (*thread).gt as usize, extra: 0, tt: TT_TABLE });
    }
    1
}

pub(crate) extern "C" fn rk_threadof(l: usize) -> i32 {
    unsafe {
        let (thread, function) = (lua_index2addr(l, 1), lua_index2addr(l, 2));
        let newthread = LUA_NEWTHREAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if thread == 0 || function == 0 || read_value(thread).tt != u32::from(TT_THREAD) || newthread == 0 {
            return lua_raise(l, "trampolinecall: invalid thread option");
        }
        let thread = read_value(thread).value;
        let function = read_value(function);
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "trampolinecall: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let newthread: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(newthread);
        thread_barrier(thread);
        let new = newthread(thread);
        let value = read_value(*top_slot(thread) - 16);
        *top_slot(thread) -= 16;
        lua_push_raw(l, value);
        lua_push_raw(new, function);
    }
    1
}
