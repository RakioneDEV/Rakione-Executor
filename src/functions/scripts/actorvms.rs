// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{ACTOR_NODE_ACTOR, ACTOR_NODE_VM, ACTOR_POOL_SIZE, ACTOR_VM_PARALLEL, ACTOR_VM_STATE, CONTEXT_ACTOR_POOLS, CONTEXT_PHASE, CONTEXT_VM_ASSIGNER, PHASE_PARALLEL, SHARED_ACTOR_VM, SHARED_SCRIPT_CONTEXT, THREAD_EXTRA, THREAD_EXTRA_ACTOR, THREAD_EXTRA_SHARED};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::core::exec::blob::exec_on;
use crate::core::hooks::resume::INJECTING;
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_NEWTHREAD_ADDR, VM_FOR_ACTOR_ADDR};
use crate::core::luau::heap::{collect_gc_objects, gc_global};
use crate::core::luau::offsets::{L_GLOBAL, TT_STRING, TT_TABLE, TT_USERDATA};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::stack::{
    lua_arg_string, lua_index2addr, lua_push_bool, lua_push_nil, lua_push_string, lua_rawseti,
    top_slot,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{
    GcPause, RawValue, lua_push_raw, read_value, table_entries, thread_barrier, tstring_bytes,
};
use crate::core::luau::vm;
use crate::functions::identity::api::START_IDENTITY;
use crate::functions::instances::lookup::{arg_instance, instance_of};
use crate::functions::scripts::running::push_weak_instance;

fn decode_state(vm: usize) -> Option<usize> {
    let key = (vm + ACTOR_VM_STATE) as u32;
    let words = sig_rd(vm + ACTOR_VM_STATE)?;
    let low = (words as u32).wrapping_sub(key);
    let high = ((words >> 32) as u32).wrapping_sub(key);
    Some(low as usize | (high as usize) << 32)
}

const EXTRA_ACTOR: usize = THREAD_EXTRA_ACTOR;

unsafe fn extra(thread: usize) -> Option<usize> {
    sig_rd(thread + THREAD_EXTRA).filter(|&e| e != 0)
}

unsafe fn script_context(l: usize) -> Option<usize> {
    let shared = sig_rd(extra(l)? + THREAD_EXTRA_SHARED)?;
    sig_rd(shared + SHARED_SCRIPT_CONTEXT)
}

unsafe fn parallel_phase(context: usize) -> bool {
    sig_rd(context + CONTEXT_PHASE).filter(|&p| p != 0).and_then(|p| sig_rd(p + PHASE_PARALLEL)).is_some_and(|b| b as u8 != 0)
}

unsafe fn actor_vms(context: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for pool in 0..2 {
        let mut node = sig_rd(context + CONTEXT_ACTOR_POOLS + ACTOR_POOL_SIZE * pool).unwrap_or(0);
        for _ in 0..4096 {
            if node == 0 {
                break;
            }
            if let (Some(actor), Some(vm)) = (sig_rd(node + ACTOR_NODE_ACTOR), sig_rd(node + ACTOR_NODE_VM)) {
                found.push((actor, vm));
            }
            node = sig_rd(node).unwrap_or(0);
        }
    }
    found
}

unsafe fn vm_of(context: usize, actor: usize) -> Option<usize> {
    if let Some((_, vm)) = actor_vms(context).into_iter().find(|&(a, _)| a == actor) {
        return Some(vm);
    }
    let assign = VM_FOR_ACTOR_ADDR.load(Ordering::Relaxed);
    if assign == 0 {
        return None;
    }
    let assign: unsafe extern "C" fn(usize, *const u32, *const usize) -> usize = std::mem::transmute(assign);
    let identity = 2u32;
    Some(assign(context + CONTEXT_VM_ASSIGNER, &identity, &actor)).filter(|&vm| vm != 0)
}

unsafe fn set_actor(thread: usize, (object, ctrl): (usize, usize)) {
    let Some(e) = extra(thread) else { return };
    if sig_rd(e + EXTRA_ACTOR) == Some(0) && ctrl != 0 {
        (&*((ctrl + 16) as *const AtomicUsize)).fetch_add(1, Ordering::AcqRel);
        *((e + EXTRA_ACTOR) as *mut [usize; 2]) = [object, ctrl];
    }
}

unsafe fn actor_of(thread: usize) -> Option<(usize, usize)> {
    let e = extra(thread)?;
    let (object, ctrl) = (sig_rd(e + EXTRA_ACTOR)?, sig_rd(e + EXTRA_ACTOR + 8)?);
    (object != 0 && ctrl != 0).then_some((object, ctrl))
}

unsafe fn copy_value(to: usize, v: RawValue, depth: u32) -> Result<(), &'static str> {
    match v.tt {
        0..=4 => lua_push_raw(to, v),
        TT_STRING => lua_push_string(to, tstring_bytes(v.value)),
        TT_TABLE => {
            if depth > 16 {
                return Err("table is nested too deeply or contains itself");
            }
            let create = LUA_CREATETABLE_ADDR.load(Ordering::Relaxed);
            if create == 0 {
                return Err("engine functions unresolved");
            }
            let create: CreateTableFn = std::mem::transmute(create);
            create(to, 0, 0);
            for (key, value) in table_entries(v.value) {
                match key.tt {
                    3 => {
                        let index = f64::from_bits(key.value as u64);
                        if index.fract() != 0.0 || !(1.0..=f64::from(i32::MAX)).contains(&index) {
                            return Err("unsupported table key");
                        }
                        copy_value(to, value, depth + 1)?;
                        lua_rawseti(to, -2, index as i32);
                    }
                    TT_STRING => {
                        let name = std::ffi::CString::new(tstring_bytes(key.value))
                            .map_err(|_| "unsupported table key")?;
                        copy_value(to, value, depth + 1)?;
                        vm::set_field(to, -2, &name);
                    }
                    _ => return Err("unsupported table key"),
                }
            }
        }
        TT_USERDATA => {
            let (object, ctrl) = instance_of(v).ok_or("only Instance userdata can be passed")?;
            push_weak_instance(to, [object, ctrl]);
        }
        _ => return Err("functions, threads and buffers cannot be passed"),
    }
    Ok(())
}

unsafe fn run(
    state: usize,
    parent: Option<usize>,
    source: &[u8],
    prepare: &mut dyn FnMut(usize) -> i32,
) -> Result<(), String> {
    let (prelude, script) = crate::core::exec::compile_for_vm(source)?;
    let was_injecting = INJECTING.with(|f| f.replace(true));
    let identity = START_IDENTITY.load(Ordering::Relaxed);
    exec_on(state, parent, &prelude, Some(&script), prepare, &mut String::new());
    START_IDENTITY.store(identity, Ordering::Relaxed);
    INJECTING.with(|f| f.set(was_injecting));
    Ok(())
}

unsafe fn run_on_actor(l: usize) -> Result<(), String> {
    let actor = arg_instance(l, 1).ok_or("Actor expected")?;
    let source = lua_arg_string(l, 1).ok_or("source string expected")?;
    let context = script_context(l).ok_or("no ScriptContext")?;
    if parallel_phase(context) {
        return Err("cannot be called while desynchronized".into());
    }
    let vm = vm_of(context, actor.0).ok_or("the actor has no VM")?;
    let state = decode_state(vm).filter(|&s| s != 0).ok_or("the actor's VM is closed")?;
    let args: Vec<RawValue> = (3..)
        .map(|n| lua_index2addr(l, n))
        .take_while(|&tv| tv != 0)
        .map(|tv| read_value(tv))
        .collect();
    let (Some(from), Some(to)) = (gc_global(l), gc_global(state)) else {
        return Err("VM primitives unresolved".into());
    };
    let _from = GcPause::new(from);
    let _to = (from != to).then(|| GcPause::new(to));
    let mut failed = None;
    run(state, None, source.as_bytes(), &mut |thread| {
        set_actor(thread, actor);
        for &value in &args {
            let top = *top_slot(thread);
            if let Err(e) = copy_value(thread, value, 0) {
                failed = Some(e);
                *top_slot(thread) = top;
                lua_push_nil(thread);
            }
        }
        args.len() as i32
    })?;
    failed.map_or(Ok(()), |e| Err(e.into()))
}

pub(crate) extern "C" fn rk_runonactor(l: usize) -> i32 {
    match unsafe { run_on_actor(l) } {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("run_on_actor: {e}")) },
    }
}

fn proxies() -> MutexGuard<'static, Option<HashMap<usize, (usize, usize)>>> {
    static PROXIES: Mutex<Option<HashMap<usize, (usize, usize)>>> = Mutex::new(None);
    PROXIES.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe fn push_actor_threads(l: usize) -> Result<(), &'static str> {
    let context = script_context(l).ok_or("no ScriptContext")?;
    if parallel_phase(context) {
        return Err("cannot be called while desynchronized");
    }
    let create = LUA_CREATETABLE_ADDR.load(Ordering::Relaxed);
    let newthread = LUA_NEWTHREAD_ADDR.load(Ordering::Relaxed);
    let here = gc_global(l).filter(|_| create != 0 && newthread != 0).ok_or("VM primitives unresolved")?;
    let create: CreateTableFn = std::mem::transmute(create);
    let newthread: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(newthread);
    let _pause = GcPause::new(here);
    let mut vms: Vec<usize> = actor_vms(context).into_iter().map(|(_, vm)| vm).collect();
    vms.sort_unstable();
    vms.dedup();
    create(l, 0, 0);
    let mut count = 0;
    for state in vms.into_iter().filter_map(|vm| decode_state(vm)).filter(|&s| s != 0) {
        let Some(global) = gc_global(state) else { continue };
        for (thread, tt) in collect_gc_objects(global, |tt| tt == u32::from(crate::core::exec::owned::TT_THREAD)) {
            let Some(actor) = actor_of(thread) else { continue };
            if global == here {
                lua_push_raw(l, RawValue { value: thread, extra: 0, tt });
            } else {
                thread_barrier(l);
                let proxy = newthread(l);
                set_actor(proxy, actor);
                proxies().get_or_insert_default().insert(proxy, (state, thread));
            }
            count += 1;
            lua_rawseti(l, -2, count);
        }
    }
    Ok(())
}

pub(crate) extern "C" fn rk_getactorthreads(l: usize) -> i32 {
    match unsafe { push_actor_threads(l) } {
        Ok(()) => 1,
        Err(e) => unsafe { lua_raise(l, &format!("getactorthreads: {e}")) },
    }
}

unsafe fn arg_thread(l: usize, n: i32) -> Option<usize> {
    let tv = lua_index2addr(l, n);
    (tv != 0 && read_value(tv).tt == u32::from(crate::core::exec::owned::TT_THREAD)).then(|| read_value(tv).value)
}

pub(crate) extern "C" fn rk_getactorfromthread(l: usize) -> i32 {
    unsafe {
        let thread = if lua_index2addr(l, 1) == 0 { Some(l) } else { arg_thread(l, 1) };
        let Some(thread) = thread else {
            return lua_raise(l, "getactorfromthread: thread expected");
        };
        let (object, ctrl) = actor_of(thread).unwrap_or((0, 0));
        push_weak_instance(l, [object, ctrl]);
    }
    1
}

pub(crate) extern "C" fn rk_runonthread(l: usize) -> i32 {
    unsafe {
        let (Some(thread), Some(source)) = (arg_thread(l, 1), lua_arg_string(l, 1)) else {
            return lua_raise(l, "runonthread: thread and source string expected");
        };
        let proxied = proxies().as_ref().and_then(|p| p.get(&thread).copied());
        let (state, parent) = proxied.unwrap_or((l, thread));
        let (Some(from), Some(to)) = (gc_global(l), gc_global(state)) else {
            return lua_raise(l, "runonthread: VM primitives unresolved");
        };
        if proxied.is_some() && !collect_gc_objects(to, |tt| tt == u32::from(crate::core::exec::owned::TT_THREAD)).iter().any(|&(t, _)| t == parent) {
            return lua_raise(l, "runonthread: the thread is gone");
        }
        let _from = GcPause::new(from);
        let _to = (from != to).then(|| GcPause::new(to));
        match run(state, Some(parent), source.as_bytes(), &mut |_| 0) {
            Ok(()) => 0,
            Err(e) => lua_raise(l, &format!("runonthread: {e}")),
        }
    }
}

pub(crate) extern "C" fn rk_isparallel(l: usize) -> i32 {
    unsafe {
        let actor_vm = extra(l)
            .and_then(|e| sig_rd(e + THREAD_EXTRA_SHARED))
            .and_then(|shared| sig_rd(shared + SHARED_ACTOR_VM))
            .and_then(|vm| sig_rd(vm + ACTOR_VM_PARALLEL))
            .is_some_and(|flag| flag as u8 == 1);
        lua_push_bool(l, actor_vm && script_context(l).is_some_and(|c| parallel_phase(c)));
    }
    1
}
