// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C, CL_P};
use std::ffi::CString;

use crate::core::exec::blob::{FULL_PROTO_CAPS, grant_proto_caps};
use crate::core::roblox::state::{LuaState, Proto};
use crate::core::luau::addrs::{LUAF_NEWLCLOSURE_ADDR, LUAU_LOAD_ADDR, LUA_CREATETABLE_ADDR};
use crate::core::luau::heap::walk_gc_heap;
use crate::core::luau::offsets::{CL_STACKSIZE, TT_FUNCTION, TT_PROTO, TT_STRING, TT_TABLE};
use crate::core::luau::stack::{arg_closure_ptr, lua_push_bool, lua_push_nil, top_slot};
use crate::core::luau::thunk::{lua_raise, lua_raise_top};
use crate::core::luau::types::{CreateTableFn, LuauLoadFn};
use crate::core::luau::values::{
    GcPause, RawValue, gc_barrier, is_dead, lua_push_raw, raw_field, read_value, write_value,
};
use crate::core::luau::vm;
use crate::functions::closures::hook::{copy_debug_info, push_closure_clone, retarget_frames};
use crate::functions::debug::protos::proxy_original;
use crate::functions::environment::{registry_get, registry_set};

const HOOKS: &std::ffi::CStr = c"__rk_proto_hooks";

fn key(kind: char, proto: usize) -> CString {
    CString::new(format!("{kind}{proto:x}")).unwrap_or_default()
}

unsafe fn hooks(l: usize) -> Option<RawValue> {
    if registry_get(l, HOOKS).is_none() {
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, 0, 0);
        registry_set(l, HOOKS);
    }
    registry_get(l, HOOKS).filter(|t| t.tt == TT_TABLE)
}

unsafe fn proto_of(closure: usize) -> usize {
    *((closure + CL_P) as *const usize)
}

unsafe fn anchored(table: usize, kind: char, proto: usize) -> Option<usize> {
    raw_field(table, key(kind, proto).as_bytes()).filter(|v| v.tt == TT_FUNCTION).map(|v| v.value)
}

unsafe fn anchor(l: usize, table: RawValue, kind: char, proto: usize) -> bool {
    let value = read_value(*top_slot(l) - 16);
    lua_push_raw(l, table);
    lua_push_raw(l, value);
    let stored = vm::set_field(l, -2, &key(kind, proto));
    *top_slot(l) -= 32;
    stored
}

unsafe fn target(l: usize, table: RawValue) -> Option<usize> {
    let proto = proxy_original(l, 1)?;
    Some(anchored(table.value, 'f', proto).map_or(proto, |c| proto_of(c)))
}

unsafe fn swap(l: usize, from: usize, to: usize, keep: &[usize]) -> Result<(), &'static str> {
    let global = (*(l as *const LuaState)).global;
    let mut closures = Vec::new();
    let mut parents = Vec::new();
    walk_gc_heap(global, |addr, tt| {
        if is_dead(global, addr) {
            return;
        }
        if u32::from(tt) == TT_FUNCTION && *((addr + CL_IS_C) as *const u8) == 0 && proto_of(addr) == from {
            closures.push(addr);
        } else if u32::from(tt) == TT_PROTO {
            let p = addr as *const Proto;
            if !(*p).p.is_null() {
                for i in 0..(*p).sizep.max(0) as usize {
                    if *(*p).p.add(i) as usize == from {
                        parents.push((addr, i));
                    }
                }
            }
        }
    });
    let value = RawValue { value: to, extra: 0, tt: TT_PROTO };
    for (parent, i) in parents {
        *(*(parent as *const Proto)).p.add(i) = to as *mut Proto;
        gc_barrier(l, parent, value);
    }
    for closure in closures.into_iter().filter(|c| !keep.contains(c)) {
        let top = *top_slot(l);
        let running = push_closure_clone(l, closure)?;
        retarget_frames(global, closure, running);
        *top_slot(l) = top;
        *((closure + CL_P) as *mut usize) = to;
        *((closure + CL_STACKSIZE) as *mut u8) = (*(to as *const Proto)).maxstacksize;
        gc_barrier(l, closure, value);
    }
    Ok(())
}

unsafe fn hook(l: usize, hook: usize) -> Result<(), &'static str> {
    let load = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let new = LUAF_NEWLCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let code = crate::core::luau::compiler::compile_verbatim("local h = \"__rk_hook\" return h(...)")
        .map_err(|_| "the stub did not compile")?;
    let table = hooks(l).filter(|_| load != 0 && new != 0).ok_or("engine functions unresolved")?;
    let original = target(l, table).ok_or("invalid argument #1 (a proto from debug.getproto expected)")?;
    if anchored(table.value, 's', original).is_some() {
        return Err("the proto is already hooked");
    }
    let _pause = GcPause::new((*(l as *const LuaState)).global);
    let load: LuauLoadFn = std::mem::transmute(load);
    if load(l, c"=hookproto".as_ptr().cast(), code.as_ptr(), code.len(), 0) != 0 {
        lua_raise_top();
    }
    grant_proto_caps(l, &FULL_PROTO_CAPS);
    let stub_closure = *((*top_slot(l) - 16) as *const usize);
    let stub = proto_of(stub_closure);
    let p = stub as *mut Proto;
    let constant = (*p).k as usize;
    if (*p).sizek != 1 || read_value(constant).tt != TT_STRING {
        return Err("unexpected stub layout");
    }
    let hook = RawValue { value: hook, extra: 0, tt: TT_FUNCTION };
    write_value(constant, hook);
    gc_barrier(l, stub, hook);
    (*p).nups = (*(original as *const Proto)).nups;
    copy_debug_info(l, original, stub);

    let new: unsafe extern "C" fn(usize, i32, usize, usize) -> usize = std::mem::transmute(new);
    let env = *((stub_closure + CL_ENV) as *const usize);
    let original_closure = new(l, i32::from((*(original as *const Proto)).nups), env, original);
    lua_push_raw(l, RawValue { value: original_closure, extra: 0, tt: TT_FUNCTION });
    let kept = read_value(*top_slot(l) - 16);
    if !anchor(l, table, 'o', original) {
        return Err("could not store the hook");
    }
    lua_push_raw(l, kept);
    anchor(l, table, 'f', stub);
    if !anchor(l, table, 's', original) {
        return Err("could not store the hook");
    }
    swap(l, original, stub, &[original_closure, stub_closure])
}

pub(crate) extern "C" fn rk_hookproto(l: usize) -> i32 {
    unsafe {
        let function = arg_closure_ptr(l, 2);
        if function == 0 {
            return lua_raise(l, "invalid argument #2 to 'hookproto' (function expected)");
        }
        match hook(l, function) {
            Ok(()) => 0,
            Err(e) => lua_raise(l, &format!("hookproto: {e}")),
        }
    }
}

pub(crate) extern "C" fn rk_isprotohooked(l: usize) -> i32 {
    unsafe {
        let Some((table, original)) = hooks(l).and_then(|t| Some((t, target(l, t)?))) else {
            return lua_raise(l, "isprotohooked: a proto from debug.getproto expected");
        };
        lua_push_bool(l, anchored(table.value, 's', original).is_some());
    }
    1
}

pub(crate) extern "C" fn rk_restoreproto(l: usize) -> i32 {
    unsafe {
        let Some((table, original)) = hooks(l).and_then(|t| Some((t, target(l, t)?))) else {
            return lua_raise(l, "restoreproto: a proto from debug.getproto expected");
        };
        let (Some(stub_closure), Some(original_closure)) =
            (anchored(table.value, 's', original), anchored(table.value, 'o', original))
        else {
            return lua_raise(l, "restoreproto: the proto is not hooked");
        };
        let stub = proto_of(stub_closure);
        let _pause = GcPause::new((*(l as *const LuaState)).global);
        if let Err(e) = swap(l, stub, original, &[original_closure, stub_closure]) {
            return lua_raise(l, &format!("restoreproto: {e}"));
        }
        for (kind, proto) in [('o', original), ('s', original), ('f', stub)] {
            lua_push_nil(l);
            anchor(l, table, kind, proto);
        }
    }
    0
}
