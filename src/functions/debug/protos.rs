// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C, CL_P};
use crate::core::roblox::state::Proto;
use crate::core::logging::log;
use crate::core::luau::addrs::{
    LUAF_CLONEPROTO_ADDR, LUAF_LOADPROTO_ADDR, LUAF_NEWLCLOSURE_ADDR, LUA_CREATETABLE_ADDR,
};
use crate::core::luau::heap::{gc_global, is_preload_closure, push_gc_array, walk_gc_heap};
use crate::core::luau::offsets::{C_CONT, C_FUNCTION, TT_FUNCTION, TT_PROTO, TT_USERDATA};
use crate::core::luau::addrs::LUA_PUSHCCLOSURE_ADDR;
use crate::core::luau::stack::{lua_index2addr, top_slot};
use crate::core::luau::types::PushCClosureFn;
use crate::core::luau::values::{thread_barrier, write_value};
use crate::core::luau::vm;
use crate::functions::scripts::hash::proto_digest_input;
use crate::core::luau::stack::{arg_closure_ptr, lua_arg_bool, lua_arg_u32, lua_rawseti};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{GcPause, RawValue, is_dead, lua_push_raw, read_value};
use crate::functions::debug::stack::{INSN_RETURN_NONE, lua_frame, skip_forwarders};
use crate::functions::debug::upvalues::debug_lclosure;

unsafe fn proto_owner(l: usize, what: &str) -> Result<usize, i32> {
    if arg_closure_ptr(l, 1) == 0 {
        if let Some(level) = lua_arg_u32(l, 1) {
            return Ok(lua_frame(l, l, skip_forwarders(l, level as usize), what)?.closure);
        }
    }
    debug_lclosure(l, what)
}

unsafe fn load_proto(l: usize, proto: usize) -> bool {
    let p = proto as *const Proto;
    let f = LUAF_LOADPROTO_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if !(*p).lazy.is_null() && f != 0 {
        let load: unsafe extern "C" fn(usize, usize) = std::mem::transmute(f);
        load(l, proto);
    }
    (*p).lazy.is_null()
}

unsafe fn closure_uses_proto(closure: usize, proto: usize) -> bool {
    let current = *((closure + CL_P) as *const usize);
    let mut p = proto;
    for _ in 0..16 {
        if p == 0 || u32::from((*(p as *const Proto)).tt) != TT_PROTO {
            return false;
        }
        if p == current {
            return true;
        }
        p = (*(p as *const Proto)).replacement as usize;
    }
    false
}

pub(super) unsafe fn proxy_function(l: usize, idx: i32) -> Option<usize> {
    if vm::type_tag(l, idx)? != TT_USERDATA || !vm::get_metatable(l, idx) {
        return None;
    }
    let found = vm::get_field(l, -1, c"__rk_proto").map(|_| {
        let c = arg_closure_ptr(l, -1);
        vm::pop(l, 1);
        c
    });
    vm::pop(l, 1);
    found.filter(|&c| c != 0)
}

pub(crate) unsafe fn proxy_original(l: usize, idx: i32) -> Option<usize> {
    if vm::type_tag(l, idx)? != TT_USERDATA || !vm::get_metatable(l, idx) {
        return None;
    }
    let found = vm::get_field(l, -1, c"__rk_original").map(|_| {
        let bits = read_value(*top_slot(l) - 16).value;
        vm::pop(l, 1);
        f64::from_bits(bits as u64) as usize
    });
    vm::pop(l, 1);
    found.filter(|&p| p != 0)
}

extern "C" fn proxy_call(_l: usize) -> i32 {
    0
}

unsafe fn push_proxy(l: usize, function: RawValue, hash: i32, original: usize) -> bool {
    vm::get_field(l, vm::GLOBALS, c"newproxy").is_some()
        && {
            vm::push_bool(l, false);
            vm::pcall(l, 1, 1) == Some(0)
        }
        && vm::type_tag(l, -1) == Some(TT_USERDATA)
        && vm::create_table(l, 0, 4)
        && {
            vm::push_number(l, original as f64);
            vm::set_field(l, -2, c"__rk_original")
        }
        && {
            lua_push_raw(l, function);
            vm::set_field(l, -2, c"__rk_proto")
        }
        && vm::create_table(l, 0, 1)
        && {
            vm::push_number(l, f64::from(hash));
            vm::set_field(l, -2, c"CodeHash")
        }
        && vm::set_field(l, -2, c"__index")
        && vm::push_cclosure(l, proxy_call, c"__call")
        && vm::set_field(l, -2, c"__call")
        && {
            vm::push_string(l, b"The metatable is locked");
            vm::set_field(l, -2, c"__metatable")
        }
        && vm::set_metatable(l, -2)
}

unsafe fn code_hash(proto: usize) -> i32 {
    let mut input = Vec::new();
    proto_digest_input(proto, &mut input);
    input.iter().fold(0x811c_9dc5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)) as i32
}

extern "C" fn info_prepare(l: usize) {
    unsafe {
        for idx in 1..=2 {
            if let Some(c) = proxy_function(l, idx) {
                thread_barrier(l);
                write_value(lua_index2addr(l, idx), RawValue { value: c, extra: 0, tt: TT_FUNCTION });
            }
        }
    }
}

unsafe extern "C" {
    fn rakione_info_hook_setup(prepare: usize, orig: usize) -> usize;
}

pub(crate) unsafe fn wrap_debug_info(l: usize) {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if pcc == 0 || vm::get_field(l, -1, c"info").is_none() {
        return;
    }
    let c = arg_closure_ptr(l, -1);
    vm::pop(l, 1);
    if c == 0 || *((c + CL_IS_C) as *const u8) == 0 {
        return;
    }
    static ORIGINAL: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    let original = (*((c + C_FUNCTION) as *const usize), *((c + C_CONT) as *const usize));
    let hook = rakione_info_hook_setup(info_prepare as *const () as usize, ORIGINAL.get().unwrap_or(&original).0);
    if original.0 == hook {
        return;
    }
    let &(_, cont) = ORIGINAL.get_or_init(|| original);
    let push: PushCClosureFn = std::mem::transmute(pcc);
    push(l, hook, c"info".as_ptr(), 0, cont);
    vm::set_field(l, -2, c"info");
}

unsafe fn nested_protos(l: usize, c: usize) -> Vec<usize> {
    if proxy_function(l, 1).is_some() {
        return Vec::new();
    }
    let proto = *((c + CL_P) as *const *const Proto);
    if proto.is_null() || u32::from((*proto).tt) != TT_PROTO {
        return Vec::new();
    }
    if !load_proto(l, proto as usize) {
        log!("getproto: function not loaded yet and luaF_loadproto is unresolved");
        return Vec::new();
    }
    if (*proto).p.is_null() || (*proto).sizep <= 0 {
        return Vec::new();
    }
    let protos: Vec<usize> = (0..(*proto).sizep as usize).map(|i| *(*proto).p.add(i) as usize).collect();
    if protos.iter().any(|&p| p == 0 || u32::from((*(p as *const Proto)).tt) != TT_PROTO) {
        log!("getproto: unexpected nested proto array, ignored");
        return Vec::new();
    }
    protos
}

unsafe fn push_inactive_proto(l: usize, owner: usize, proto: usize) -> bool {
    let clone = LUAF_CLONEPROTO_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let new_closure = LUAF_NEWLCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if clone == 0 || new_closure == 0 || !load_proto(l, proto) || (*(proto as *const Proto)).sizecode <= 0 {
        return false;
    }
    let clone: unsafe extern "C" fn(usize, usize) -> usize = std::mem::transmute(clone);
    let new_closure: unsafe extern "C" fn(usize, i32, usize, usize) -> usize = std::mem::transmute(new_closure);
    let hash = code_hash(proto);
    let copy = clone(l, proto);
    let p = copy as *const Proto;
    *(*p).code = INSN_RETURN_NONE;
    let env = *((owner + CL_ENV) as *const usize);
    let c = new_closure(l, i32::from((*p).nups), env, copy);
    let top = *top_slot(l);
    if !push_proxy(l, RawValue { value: c, extra: 0, tt: TT_FUNCTION }, hash, proto) {
        *top_slot(l) = top;
        return false;
    }
    true
}

pub(crate) extern "C" fn rk_debug_getproto(l: usize) -> i32 {
    unsafe {
        let owner = match proto_owner(l, "getproto") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let protos = nested_protos(l, owner);
        let idx = lua_arg_u32(l, 2).unwrap_or(0) as usize;
        if idx == 0 || idx > protos.len() {
            return lua_raise(l, "getproto: index out of range");
        }
        let proto = protos[idx - 1];
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getproto: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        if lua_arg_bool(l, 2) {
            let mut live: Vec<(usize, u32)> = Vec::new();
            walk_gc_heap(global, |addr, tt| {
                if u32::from(tt) == TT_FUNCTION
                    && *((addr + CL_IS_C) as *const u8) == 0
                    && !is_dead(global, addr)
                    && !is_preload_closure(addr)
                    && closure_uses_proto(addr, proto)
                {
                    live.push((addr, TT_FUNCTION));
                }
            });
            push_gc_array(l, &live);
        } else if !push_inactive_proto(l, owner, proto) {
            return lua_raise(l, "getproto: VM primitives unresolved");
        }
    }
    1
}

pub(crate) extern "C" fn rk_debug_getprotos(l: usize) -> i32 {
    unsafe {
        let owner = match proto_owner(l, "getprotos") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let protos = nested_protos(l, owner);
        let Some(global) = gc_global(l) else {
            return lua_raise(l, "getprotos: VM primitives unresolved");
        };
        let _pause = GcPause::new(global);
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, protos.len() as u32, 0);
        for (i, &proto) in protos.iter().enumerate() {
            if !push_inactive_proto(l, owner, proto) {
                return lua_raise(l, "getprotos: VM primitives unresolved");
            }
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}
