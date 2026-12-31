// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P, P_SOURCE};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_RAWSETFIELD_ADDR};
use crate::core::luau::offsets::{CL_NUPS, P_IS_VARARG, P_NUMPARAMS, TT_FUNCTION};
use crate::core::luau::peek::{read_bytes, sig_rd};
use crate::core::luau::stack::{
    arg_closure_ptr, lua_push_nil, lua_push_number, lua_push_string, lua_pushvalue,
};
use crate::core::luau::types::{CreateTableFn, SetFieldFn};
use crate::core::luau::values::{RawValue, lua_push_raw};
use crate::core::luau::vm;
use crate::functions::compat::{debugname_field, is_wrapper, strict};
use crate::functions::debug::stack::{arg_thread, skip_forwarders, stack_closure_at};

pub(crate) unsafe fn closure_debugname(c: usize) -> Option<Vec<u8>> {
    let ts = sig_rd(debugname_field(c))?;
    let len = sig_rd(ts.checked_add(0x10)?)? >> 32;
    if len > 4096 {
        return None;
    }
    read_bytes(ts + TSTRING_DATA, len)
}

pub(crate) extern "C" fn rk_debug_getinfo(l: usize) -> i32 {
    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let sff = LUA_RAWSETFIELD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ct == 0 || sff == 0 {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    unsafe {
        let create: CreateTableFn = std::mem::transmute(ct);
        let setfield: SetFieldFn = std::mem::transmute(sff);
        let (thread, shift) = arg_thread(l);
        let arg = shift + 1;
        let proxy = crate::functions::debug::protos::proxy_function(l, arg);
        let c = match vm::type_tag(l, arg) {
            Some(TT_FUNCTION) => arg_closure_ptr(l, arg),
            _ if proxy.is_some() => proxy.unwrap_or(0),
            _ => {
                let level = vm::arg_f64(l, arg)
                    .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                    .map(|n| n as usize);
                level
                    .and_then(|n| stack_closure_at(thread, skip_forwarders(thread, n)))
                    .unwrap_or(0)
            }
        };
        if c == 0 {
            lua_push_nil(l);
            return 1;
        }
        let is_c = *((c + CL_IS_C) as *const u8) != 0;
        let nups = if strict() && is_wrapper(c) { 0.0 } else { *((c + CL_NUPS) as *const u8) as f64 };
        let (numparams, is_vararg) = if !is_c && c != 0 {
            let proto = *((c + CL_P) as *const usize);
            if proto != 0 {
                (
                    *((proto + P_NUMPARAMS) as *const u8) as f64,
                    *((proto + P_IS_VARARG) as *const u8) as f64,
                )
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };
        create(l, 0, 8);
        lua_push_string(l, if is_c { b"C" } else { b"Lua" });
        setfield(l, -2, b"what\0".as_ptr().cast());
        if !is_c && c != 0 {
            let proto = *((c + CL_P) as *const usize);
            let ts = if proto != 0 { *((proto + P_SOURCE) as *const usize) } else { 0 };
            if ts != 0 {
                let len = *((ts + TSTRING_LEN) as *const u32) as usize;
                let bytes = std::slice::from_raw_parts((ts + TSTRING_DATA) as *const u8, len);
                lua_push_string(l, bytes);
                setfield(l, -2, b"source\0".as_ptr().cast());
                lua_push_string(l, bytes);
                setfield(l, -2, b"short_src\0".as_ptr().cast());
            }
        } else {
            lua_push_string(l, b"[C]");
            setfield(l, -2, b"source\0".as_ptr().cast());
            lua_push_string(l, b"[C]");
            setfield(l, -2, b"short_src\0".as_ptr().cast());
        }
        lua_push_number(l, nups);
        setfield(l, -2, b"nups\0".as_ptr().cast());
        lua_push_number(l, numparams);
        setfield(l, -2, b"numparams\0".as_ptr().cast());
        lua_push_number(l, is_vararg);
        setfield(l, -2, b"is_vararg\0".as_ptr().cast());
        lua_push_number(l, -1.0);
        setfield(l, -2, b"currentline\0".as_ptr().cast());
        if let Some(name) = closure_debugname(c).filter(|n| !n.is_empty()) {
            lua_push_string(l, &name);
            setfield(l, -2, b"name\0".as_ptr().cast());
        }
        match proxy {
            Some(_) => lua_pushvalue(l, arg),
            None => lua_push_raw(l, RawValue { value: c, extra: 0, tt: TT_FUNCTION }),
        }
        setfield(l, -2, b"func\0".as_ptr().cast());
    }
    1
}

pub(crate) extern "C" fn rk_debug_setinfo(l: usize) -> i32 {
    use crate::core::luau::offsets::{P_DEBUGNAME, TT_STRING};
    use crate::core::luau::stack::{arg_closure_ptr, table_ptr};
    use crate::core::luau::thunk::lua_raise;
    use crate::core::luau::values::{gc_barrier, raw_field};
    unsafe {
        let function = arg_closure_ptr(l, 1);
        if function == 0 || *((function + CL_IS_C) as *const u8) != 0 {
            return lua_raise(l, "invalid argument #1 to 'setinfo' (Luau function expected)");
        }
        let info = table_ptr(l, 2);
        if info == 0 {
            return lua_raise(l, "invalid argument #2 to 'setinfo' (table expected)");
        }
        if let Some(name) = raw_field(info, b"name").filter(|v| v.tt == TT_STRING) {
            let proto = *((function + CL_P) as *const usize);
            *((proto + P_DEBUGNAME) as *mut usize) = name.value;
            gc_barrier(l, proto, name);
        }
    }
    0
}
