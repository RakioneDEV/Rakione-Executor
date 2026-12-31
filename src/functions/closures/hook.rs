// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C, CL_P};
use crate::core::roblox::state::{CClosure, LClosure, LuaState};
use crate::core::exec::blob::{FULL_PROTO_CAPS, grant_proto_caps};
use crate::core::logging::log;
use crate::core::luau::vm;
use crate::functions::environment::{registry_get, registry_set};
use crate::functions::compat::hook_chunk;
use crate::core::luau::addrs::{
    LUAF_NEWLCLOSURE_ADDR, LUAU_LOAD_ADDR, LUA_CREATETABLE_ADDR, LUA_PUSHCCLOSURE_ADDR,
    LUA_RAWSETFIELD_ADDR,
};
use crate::core::luau::heap::walk_threads;
use crate::core::luau::offsets::{
    CL_NUPS, CL_STACKSIZE, C_CONT, C_DEBUGNAME, C_FUNCTION, P_DEBUGNAME, P_LINEDEFINED, P_SOURCE, TT_FUNCTION,
    TT_PROTO, TT_STRING, TT_TABLE,
};
use crate::core::luau::stack::{arg_closure_ptr, lua_push_bool, lua_arg_string, lua_push_string, table_ptr, top_slot};
use crate::core::luau::thunk::{lua_raise, lua_raise_top};
use crate::core::luau::types::{CreateTableFn, LuauLoadFn, PushCClosureFn, SetFieldFn};
use crate::core::luau::values::{
    GcPause, RawValue, gc_barrier, is_dead, lua_push_raw, raw_field, read_value, thread_barrier,
    tstring_bytes, write_value,
};
use crate::functions::closures::forward::forward_entry;

use crate::functions::debug::stack::lua_frame;
use crate::functions::metatable::direct::{disable_direct_access, instance_mt_using};

pub(super) const CCLOSURE_UPVALUES: usize = std::mem::size_of::<CClosure>();

const LCLOSURE_UPVALUES: usize = std::mem::size_of::<LClosure>();

pub(super) const HOOK_FIELD: &[u8] = b"__h";

pub(super) const ORIGINAL_FIELD: &[u8] = b"__o";

const HANDLE_FIELD: &[u8] = b"__id";

const HANDLES: &std::ffi::CStr = c"__rk_hook_handles";

pub(super) const GUARD_FIELD: &[u8] = b"__g";

pub(crate) unsafe fn hooked_original(c: usize) -> Option<usize> {
    let hooked = if *((c + CL_IS_C) as *const u8) != 0 {
        let function = *((c + C_FUNCTION) as *const usize);
        forward_entry(true).is_some_and(|(f, _)| f == function)
    } else {
        let code = *((c + CL_P) as *const usize);
        stub_protos().contains(&code)
    };
    let env = *((c + CL_ENV) as *const usize);
    if !hooked || env == 0 {
        return None;
    }
    raw_field(env, ORIGINAL_FIELD).filter(|o| o.tt == TT_FUNCTION).map(|o| o.value)
}

fn stub_protos() -> std::sync::MutexGuard<'static, std::collections::HashSet<usize>> {
    static PROTOS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<usize>>> = std::sync::LazyLock::new(Default::default);
    PROTOS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) unsafe fn copy_debug_info(l: usize, from: usize, to: usize) {
    for field in [P_SOURCE, P_DEBUGNAME] {
        let value = *((from + field) as *const usize);
        *((to + field) as *mut usize) = value;
        if value != 0 {
            gc_barrier(l, to, RawValue { value, extra: 0, tt: TT_STRING });
        }
    }
    *((to + P_LINEDEFINED) as *mut i32) = *((from + P_LINEDEFINED) as *const i32);
}

pub(super) unsafe fn push_closure_clone(l: usize, c: usize) -> Result<usize, &'static str> {
    let nup = *((c + CL_NUPS) as *const u8) as usize;
    let copy = if *((c + CL_IS_C) as *const u8) != 0 {
        let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if pcc == 0 {
            return Err("lua_pushcclosurek unresolved");
        }
        if nup > 12 {
            return Err("C function has too many upvalues");
        }
        for i in 0..nup {
            lua_push_raw(l, read_value(c + CCLOSURE_UPVALUES + 16 * i));
        }
        let push: PushCClosureFn = std::mem::transmute(pcc);
        push(l, *((c + C_FUNCTION) as *const usize), std::ptr::null(), nup as i32, *((c + C_CONT) as *const usize));
        let copy = (*((*top_slot(l) - 16) as *const usize)) as usize;
        *((copy + C_DEBUGNAME) as *mut usize) = *((c + C_DEBUGNAME) as *const usize);
        *((copy + CL_ENV) as *mut usize) = *((c + CL_ENV) as *const usize);
        copy
    } else {
        let new = LUAF_NEWLCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if new == 0 {
            return Err("luaF_newLclosure unresolved");
        }
        let new: unsafe extern "C" fn(usize, i32, usize, usize) -> usize = std::mem::transmute(new);
        let copy = new(l, nup as i32, *((c + CL_ENV) as *const usize), *((c + CL_P) as *const usize));
        for i in 0..nup {
            write_value(copy + LCLOSURE_UPVALUES + 16 * i, read_value(c + LCLOSURE_UPVALUES + 16 * i));
        }
        lua_push_raw(l, RawValue { value: copy, extra: 0, tt: TT_FUNCTION });
        copy
    };
    *((copy + CL_STACKSIZE) as *mut u8) = *((c + CL_STACKSIZE) as *const u8);
    Ok(copy)
}

fn new_handle() -> Option<std::ffi::CString> {
    let mut b = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).ok()?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let n = u128::from_be_bytes(b);
    std::ffi::CString::new(format!(
        "{:08X}-{:04X}-{:04X}-{:04X}-{:012X}",
        n >> 96,
        (n >> 80) & 0xffff,
        (n >> 64) & 0xffff,
        (n >> 48) & 0xffff,
        n & 0xffff_ffff_ffff,
    ))
    .ok()
}

unsafe fn remember_handle(l: usize, handle: &std::ffi::CStr, target: usize) -> Option<()> {
    if registry_get(l, HANDLES).is_none() {
        let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed));
        create(l, 0, 0);
        registry_set(l, HANDLES);
    }
    let handles = registry_get(l, HANDLES).filter(|t| t.tt == TT_TABLE)?;
    lua_push_raw(l, handles);
    lua_push_raw(l, RawValue { value: target, extra: 0, tt: TT_FUNCTION });
    vm::set_field(l, -2, handle);
    *top_slot(l) -= 16;
    Some(())
}

unsafe fn hooked_by(l: usize, handle: &[u8]) -> Option<usize> {
    let handles = registry_get(l, HANDLES).filter(|t| t.tt == TT_TABLE)?;
    raw_field(handles.value, handle).filter(|f| f.tt == TT_FUNCTION).map(|f| f.value)
}

pub(super) unsafe fn retarget_frames(global: *mut crate::core::roblox::state::GlobalState, from: usize, to: usize) {
    use crate::core::roblox::state::CallInfo;
    walk_threads(global, |addr| {
        if is_dead(global, addr) {
            return;
        }
        let thread = addr as *const LuaState;
        let (mut ci, base_ci) = ((*thread).ci as *const CallInfo, (*thread).base_ci as *const CallInfo);
        if base_ci.is_null() {
            return;
        }
        while ci > base_ci {
            let func = (*ci).func as usize;
            if func != 0 && *(func as *const usize) == from && *((func + 12) as *const u32) == TT_FUNCTION {
                thread_barrier(addr);
                *(func as *mut usize) = to;
            }
            ci = ci.sub(1);
        }
    });
}

fn hook_stub() -> Option<&'static [u8]> {
    static STUB: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    STUB.get_or_init(|| crate::core::luau::compiler::compile_verbatim("return __h(...)").map_err(|e| log!(&format!("hookfunction: {e}"))).ok())
        .as_deref()
}

pub(crate) extern "C" fn rk_clonefunction(l: usize) -> i32 {
    unsafe {
        let c = arg_closure_ptr(l, 1);
        if c == 0 {
            return lua_raise(l, "invalid argument #1 to 'clonefunction' (function expected)");
        }
        let _pause = GcPause::new((*(l as *const LuaState)).global);
        match push_closure_clone(l, c) {
            Ok(_) => 1,
            Err(e) => lua_raise(l, &format!("clonefunction: {e}")),
        }
    }
}

pub(crate) extern "C" fn rk_hookfunction(l: usize) -> i32 {
    unsafe { hook_closure(l, arg_closure_ptr(l, 1), arg_closure_ptr(l, 2)) }
}

pub(crate) unsafe fn hook_closure(l: usize, target: usize, mut hook: usize) -> i32 {
    use std::sync::atomic::Ordering::Relaxed;
    unsafe {
        if target == 0 || hook == 0 {
            let n = if target == 0 { 1 } else { 2 };
            return lua_raise(l, &format!("invalid argument #{n} to 'hookfunction' (function expected)"));
        }
        let (ct, sf, load) = (LUA_CREATETABLE_ADDR.load(Relaxed), LUA_RAWSETFIELD_ADDR.load(Relaxed), LUAU_LOAD_ADDR.load(Relaxed));
        let (Some(entry), Some(stub)) = (forward_entry(true), hook_stub()) else {
            return lua_raise(l, "hookfunction: engine functions unresolved");
        };
        if ct == 0 || sf == 0 || load == 0 {
            return lua_raise(l, "hookfunction: engine functions unresolved");
        }
        if protected().contains(&target) {
            return lua_raise(l, "hookfunction: this function cannot be hooked");
        }
        if lua_frame(l, l, 1, "hookfunction").is_ok_and(|f| f.closure == target) {
            return lua_raise(l, "hookfunction: a function cannot hook itself while it runs");
        }
        if std::iter::successors(hooked_original(target), |&c| hooked_original(c)).take(16).any(|c| c == hook) {
            return restore_to(l, target, hook);
        }
        let global = (*(l as *const LuaState)).global;
        let _pause = GcPause::new(global);
        let original = match push_closure_clone(l, target) {
            Ok(c) => c,
            Err(e) => return lua_raise(l, &format!("hookfunction: {e}")),
        };
        if hook == target {
            hook = original;
        }
        let create: CreateTableFn = std::mem::transmute(ct);
        let setfield: SetFieldFn = std::mem::transmute(sf);
        let guarded = if *((target + CL_IS_C) as *const u8) != 0 { instance_mt_using(l, target) } else { None };
        create(l, 0, 4);
        let env = table_ptr(l, -1);
        lua_push_raw(l, RawValue { value: hook, extra: 0, tt: TT_FUNCTION });
        setfield(l, -2, c"__h".as_ptr());
        lua_push_raw(l, RawValue { value: original, extra: 0, tt: TT_FUNCTION });
        setfield(l, -2, c"__o".as_ptr());
        if let Some((_, event)) = guarded {
            lua_push_string(l, event);
            setfield(l, -2, c"__g".as_ptr());
        }

        let Some(handle) = new_handle() else {
            return lua_raise(l, "hookfunction: no random bytes for the handle");
        };
        lua_push_string(l, handle.as_bytes());
        setfield(l, -2, c"__id".as_ptr());

        let is_c = *((target + CL_IS_C) as *const u8) != 0;
        if !is_c {
            let load: LuauLoadFn = std::mem::transmute(load);
            if load(l, hook_chunk().as_ptr().cast(), stub.as_ptr(), stub.len(), 0) != 0 {
                return lua_raise_top();
            }
            grant_proto_caps(l, &FULL_PROTO_CAPS);
        }
        retarget_frames(global, target, original);
        if is_c {
            if let Some((mt, event)) = guarded {
                disable_direct_access(l, mt, event);
            }
            *((target + C_FUNCTION) as *mut usize) = entry.0;
            *((target + C_CONT) as *mut usize) = entry.1;
        } else {
            let stub = *((*top_slot(l) - 16) as *const usize);
            let proto = *((stub + CL_P) as *const usize);
            copy_debug_info(l, *((target + CL_P) as *const usize), proto);
            stub_protos().insert(proto);
            *((target + CL_P) as *mut usize) = proto;
            *((target + CL_STACKSIZE) as *mut u8) = *((stub + CL_STACKSIZE) as *const u8);
            gc_barrier(l, target, RawValue { value: proto, extra: 0, tt: TT_PROTO });
        }
        *((target + CL_ENV) as *mut usize) = env;
        gc_barrier(l, target, RawValue { value: env, extra: 0, tt: TT_TABLE });
        if remember_handle(l, &handle, target).is_none() {
            log!("hookfunction: handle not stored, restorefunction cannot use it");
        }
        lua_push_raw(l, RawValue { value: original, extra: 0, tt: TT_FUNCTION });
        lua_push_string(l, handle.as_bytes());
        2
    }
}

pub(crate) extern "C" fn rk_isfunctionhooked(l: usize) -> i32 {
    unsafe {
        let target = arg_closure_ptr(l, 1);
        if target == 0 {
            return lua_raise(l, "invalid argument #1 to 'isfunctionhooked' (function expected)");
        }
        lua_push_bool(l, hooked_original(target).is_some());
        1
    }
}

unsafe fn restore_to(l: usize, target: usize, original: usize) -> i32 {
    unsafe {
        let _pause = GcPause::new((*(l as *const LuaState)).global);
        let Some(handle) = new_handle() else {
            return lua_raise(l, "hookfunction: no random bytes for the handle");
        };
        let previous = match push_closure_clone(l, target) {
            Ok(c) => c,
            Err(e) => return lua_raise(l, &format!("hookfunction: {e}")),
        };
        if let Err(e) = unhook(l, target, original) {
            return lua_raise(l, &format!("hookfunction: {e}"));
        }
        lua_push_raw(l, RawValue { value: previous, extra: 0, tt: TT_FUNCTION });
        lua_push_string(l, handle.as_bytes());
        2
    }
}

unsafe fn unhook(l: usize, node: usize, original: usize) -> Result<(), &'static str> {
    let global = (*(l as *const LuaState)).global;
    let _pause = GcPause::new(global);
    let hooked = push_closure_clone(l, node)?;
    retarget_frames(global, node, hooked);
    *((node + CL_STACKSIZE) as *mut u8) = *((original + CL_STACKSIZE) as *const u8);
    let env = *((original + CL_ENV) as *const usize);
    *((node + CL_ENV) as *mut usize) = env;
    gc_barrier(l, node, RawValue { value: env, extra: 0, tt: TT_TABLE });
    if *((node + CL_IS_C) as *const u8) != 0 {
        *((node + C_FUNCTION) as *mut usize) = *((original + C_FUNCTION) as *const usize);
        let cont = *((original + C_CONT) as *const usize);
        if cont != 0 {
            *((node + C_CONT) as *mut usize) = cont;
        }
    } else {
        let proto = *((original + CL_P) as *const usize);
        *((node + CL_P) as *mut usize) = proto;
        gc_barrier(l, node, RawValue { value: proto, extra: 0, tt: TT_PROTO });
    }
    Ok(())
}

pub(crate) extern "C" fn rk_restorefunction(l: usize) -> i32 {
    unsafe {
        let is_string = |n| vm::type_tag(l, n) == Some(TT_STRING);
        let by_handle = is_string(1);
        let handle = if by_handle {
            lua_arg_string(l, 0)
        } else if is_string(2) {
            lua_arg_string(l, 1)
        } else {
            None
        };
        let owner = handle.as_ref().and_then(|h| hooked_by(l, h.as_bytes()));
        let target = if by_handle { owner.unwrap_or(0) } else { arg_closure_ptr(l, 1) };
        if target == 0 {
            if by_handle {
                return 0;
            }
            return lua_raise(l, "invalid argument #1 to 'restorefunction' (function or handle expected)");
        }
        let result = if let Some(handle) = handle {
            if owner.is_some_and(|f| f != target) {
                return lua_raise(l, "restorefunction: the handle belongs to another function");
            }
            let mut node = target;
            loop {
                let Some(original) = hooked_original(node) else { break Ok(()) };
                let env = *((node + CL_ENV) as *const usize);
                let found = raw_field(env, HANDLE_FIELD)
                    .is_some_and(|v| v.tt == TT_STRING && tstring_bytes(v.value) == handle.as_bytes());
                if found {
                    break unhook(l, node, original);
                }
                node = original;
            }
        } else {
            let Some(mut original) = hooked_original(target) else {
                return lua_raise(l, "restorefunction: function is not hooked");
            };
            while let Some(older) = hooked_original(original) {
                original = older;
            }
            unhook(l, target, original)
        };
        match result {
            Ok(()) => 0,
            Err(e) => lua_raise(l, &format!("restorefunction: {e}")),
        }
    }
}

fn protected() -> std::sync::MutexGuard<'static, std::collections::HashSet<usize>> {
    static SET: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<usize>>> = std::sync::LazyLock::new(Default::default);
    SET.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) extern "C" fn rk_protect(l: usize) -> i32 {
    let c = unsafe { arg_closure_ptr(l, 1) };
    if c != 0 {
        protected().insert(c);
    }
    0
}

pub(crate) extern "C" fn rk_unhooked(l: usize) -> i32 {
    unsafe {
        let mut c = arg_closure_ptr(l, 1);
        if c == 0 {
            return lua_raise(l, "function expected");
        }
        for _ in 0..16 {
            match hooked_original(c) {
                Some(original) => c = original,
                None => break,
            }
        }
        lua_push_raw(l, RawValue { value: c, extra: 0, tt: TT_FUNCTION });
    }
    1
}
