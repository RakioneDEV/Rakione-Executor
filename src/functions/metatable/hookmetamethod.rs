// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C};
use crate::core::logging::log;
use crate::core::luau::addrs::{LUA_GETMETATABLE_ADDR, LUA_RAWSETFIELD_ADDR};
use crate::core::luau::offsets::{C_FUNCTION, L_GLOBAL, TT_FUNCTION, T_ARRAY, T_FLAGS, T_TMCACHE};
use crate::core::luau::stack::{lua_arg_string, lua_index2addr, lua_push_nil, table_ptr};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::{GetMetatableFn, SetFieldFn};
use crate::core::luau::values::{
    RAW_NIL, lua_push_raw, raw_field, read_value, tstring_bytes, write_value,
};
use crate::functions::closures::hook::hook_closure;
use crate::functions::metatable::direct::{G_TMNAME, TM_COUNT, disable_direct_access};
use crate::functions::metatable::namecall::{rakione_index_hook, rakione_namecall_hook};

pub(crate) extern "C" fn rk_hookmetamethod(l: usize) -> i32 {
    let gmf = LUA_GETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let sff = LUA_RAWSETFIELD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let name = unsafe { lua_arg_string(l, 1) }.and_then(|n| std::ffi::CString::new(n).ok());
    unsafe {
        if gmf == 0 || sff == 0 {
            lua_push_nil(l);
            return 1;
        }
        let hook_slot = lua_index2addr(l, 3);
        let hook = (hook_slot != 0).then(|| read_value(hook_slot));
        let (Some(name), Some(hook)) = (name, hook.filter(|h| h.tt == TT_FUNCTION)) else {
            return lua_raise(l, "hookmetamethod: expected (object, name, function)");
        };
        let gm: GetMetatableFn = std::mem::transmute(gmf);
        let setfield: SetFieldFn = std::mem::transmute(sff);
        if !gm(l, 1) {
            lua_push_nil(l);
            return 1;
        }
        let mt = table_ptr(l, -1);
        if mt == 0 {
            lua_push_nil(l);
            return 1;
        }
        let old_field = raw_field(mt, name.to_bytes());
        if let Some(old) = old_field.filter(|o| o.tt == TT_FUNCTION) {
            disable_direct_access(l, mt, name.to_bytes());
            log!(&format!("hookmetamethod: hooking function name={}", name.to_string_lossy()));
            return hook_closure(l, old.value, hook.value);
        }
        lua_push_raw(l, old_field.unwrap_or(RAW_NIL));
        let flags = *((mt + T_FLAGS) as *const u8);
        let cache0 = *((mt + T_ARRAY) as *const usize);
        let cached = flags & 2 != 0 && cache0 != 0;
        let absent0 = *((mt + T_TMCACHE) as *const u8);
        let g = *((l + L_GLOBAL) as *const usize);
        let mut target: Option<usize> = None;
        for tm in 0..TM_COUNT {
            let ts = *((g + G_TMNAME + 8 * tm) as *const usize);
            if ts != 0 && tstring_bytes(ts) == name.to_bytes() {
                target = Some(tm);
            }
        }
        let mut snap = [RAW_NIL; TM_COUNT];
        if cached {
            for (tm, s) in snap.iter_mut().enumerate() {
                *s = read_value(cache0 - 16 * (tm + 1));
            }
        }
        if !(cached && old_field.is_none()) {
            *((mt + T_FLAGS) as *mut u8) = 0;
            lua_push_raw(l, hook);
            setfield(l, -3, name.as_ptr());
            *((mt + T_FLAGS) as *mut u8) = flags;
        }
        let mut keep = absent0;
        if let Some(tm) = target {
            if tm < 8 {
                keep &= !(1u8 << tm);
            }
        }
        *((mt + T_TMCACHE) as *mut u8) = keep;
        let mut bad = false;
        if *((mt + T_ARRAY) as *const usize) != cache0 {
            *((mt + T_ARRAY) as *mut usize) = cache0;
            log!("hookmetamethod: restored array pointer after write");
        }
        if cached {
            if let Some(tm) = target {
                write_value(cache0 - 16 * (tm + 1), hook);
            }
            for (tm, s) in snap.iter().enumerate() {
                if Some(tm) == target {
                    continue;
                }
                let cur = read_value(cache0 - 16 * (tm + 1));
                if cur.value != s.value || cur.extra != s.extra || cur.tt != s.tt {
                    write_value(cache0 - 16 * (tm + 1), *s);
                    let ts = *((g + G_TMNAME + 8 * tm) as *const usize);
                    let nm = if ts != 0 { String::from_utf8_lossy(tstring_bytes(ts)).into_owned() } else { format!("#{tm}") };
                    log!(&format!("hookmetamethod: restored slot {nm} after write"));
                }
            }
            if target.is_none() {
                bad = true;
            }
        }
        if *((mt + T_FLAGS) as *const u8) != flags {
            *((mt + T_FLAGS) as *mut u8) = flags;
        }
        if bad {
            if let Some(ov) = old_field {
                *((mt + T_FLAGS) as *mut u8) = 0;
                lua_push_raw(l, ov);
                setfield(l, -3, name.as_ptr());
                *((mt + T_FLAGS) as *mut u8) = flags;
            }
            *((mt + T_TMCACHE) as *mut u8) = absent0;
            log!(&format!(
                "hookmetamethod: reverted name={} (cached table, not a tag method)",
                name.to_string_lossy()
            ));
            lua_push_nil(l);
            return 1;
        }
        let c = hook.value;
        let ours = [rakione_namecall_hook as *const () as usize, rakione_index_hook as *const () as usize];
        let internal = *((c + CL_IS_C) as *const u8) != 0 && ours.contains(&*((c + C_FUNCTION) as *const usize));
        if !internal {
            disable_direct_access(l, mt, name.to_bytes());
        }
        log!(&format!(
            "hookmetamethod: ok name={} cached={cached}",
            name.to_string_lossy()
        ));
    }
    1
}
