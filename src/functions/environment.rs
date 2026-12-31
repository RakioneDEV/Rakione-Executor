// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_ENV, CL_IS_C};
use std::collections::BTreeSet;
use std::sync::Mutex;

use crate::core::roblox::state::LuaState;
use crate::core::logging::log;
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_RAWSETFIELD_ADDR, LUA_SETMETATABLE_ADDR};
use crate::core::luau::heap::{gc_global, is_preload_closure, walk_gc_heap};
use crate::core::luau::offsets::{
    LUA_REGISTRYINDEX, TABLE_SAFEENV, TT_FUNCTION, TT_STRING, TT_TABLE, T_FLAGS};
use crate::core::luau::stack::{
    arg_closure_ptr, base_slot, lua_arg_string, lua_arg_u32, lua_push_nil, lua_push_string,
    table_ptr, top_slot};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{
    RawValue, is_dead, lua_push_raw, raw_field, read_value, table_entries, thread_barrier,
    tstring_bytes};
use crate::core::luau::vm;
use crate::functions::closures::checks::is_executor_closure;
use crate::functions::closures::hook::hooked_original;
use crate::functions::compat::{elevate_name, bad_argument, debugname_field, number_arg, strict};
use crate::functions::debug::stack::skip_forwarders;
use crate::functions::install_executor_api;

const GENV_FIELD: &std::ffi::CStr = c"__rk_genv";
pub(crate) const HELPERS_FIELD: &std::ffi::CStr = c"__rk_helpers";

pub(super) unsafe fn game_globals(l: usize) -> usize {
    let global = (*(l as *const LuaState)).global as usize;
    (*((global - 0x90) as *const LuaState)).gt as usize
}

unsafe fn push_table(l: usize, t: usize) {
    lua_push_raw(l, RawValue { value: t, extra: 0, tt: TT_TABLE });
}

extern "C" fn log_missing_global(l: usize) -> i32 {
    static SEEN: Mutex<BTreeSet<Vec<u8>>> = Mutex::new(BTreeSet::new());
    unsafe {
        let key = read_value(*base_slot(l) + 16);
        if key.tt != TT_STRING {
            lua_push_nil(l);
            return 1;
        }
        let name = tstring_bytes(key.value).to_vec();
        let Ok(cname) = std::ffi::CString::new(name.clone()) else {
            lua_push_nil(l);
            return 1;
        };
        push_table(l, game_globals(l));
        let found = vm::get_field(l, -1, &cname);
        if found.is_none() {
            lua_push_nil(l);
        }
        if found.is_none_or(|tag| tag == 0) && SEEN.lock().is_ok_and(|mut seen| seen.insert(name.clone())) {
            log!(&format!("missing global: {:?}", String::from_utf8_lossy(&name)));
        }
    }
    1
}

unsafe fn push_layer(l: usize, parent: usize) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let ct = LUA_CREATETABLE_ADDR.load(Relaxed);
    if ct == 0 || LUA_RAWSETFIELD_ADDR.load(Relaxed) == 0 || LUA_SETMETATABLE_ADDR.load(Relaxed) == 0 {
        return false;
    }
    let create: CreateTableFn = std::mem::transmute(ct);
    create(l, 0, 0);
    create(l, 0, 1);
    let hooked = parent == game_globals(l)
        && crate::core::logging::dev_var("RAKIONE_MISSLOG").is_some()
        && vm::push_cclosure(l, log_missing_global, c"__index");
    if !hooked {
        push_table(l, parent);
    }
    vm::set_field(l, -2, c"__index");
    if strict() {
        lua_push_string(l, b"The metatable is locked");
        vm::set_field(l, -2, c"__metatable");
    }
    vm::set_metatable(l, -2)
}

pub(crate) fn registry_slot(name: &std::ffi::CStr) -> i32 {
    let hash = name.to_bytes().iter().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
    (hash & 0x3fff_ffff | 0x4000_0001) as i32
}

fn registry_key(name: &std::ffi::CStr) -> std::ffi::CString {
    static SALT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let salt = SALT.get_or_init(crate::functions::compat::random_name);
    std::ffi::CString::new(format!("{salt}{:x}", registry_slot(name))).unwrap_or_default()
}

pub(crate) unsafe fn registry_set(l: usize, name: &std::ffi::CStr) {
    vm::set_field(l, LUA_REGISTRYINDEX, &registry_key(name));
}

pub(crate) unsafe fn registry_get(l: usize, name: &std::ffi::CStr) -> Option<RawValue> {
    let registry = table_ptr(l, LUA_REGISTRYINDEX);
    if registry == 0 {
        return None;
    }
    raw_field(registry, registry_key(name).to_bytes())
}

unsafe fn executor_globals(l: usize) -> Option<usize> {
    registry_get(l, GENV_FIELD).filter(|v| v.tt == TT_TABLE).map(|v| v.value)
}

unsafe fn set_globals(l: usize, t: usize) {
    thread_barrier(l);
    (*(l as *mut LuaState)).gt = t as *mut ();
}

pub(crate) unsafe fn enter_script_globals(l: usize) {
    let game = game_globals(l);
    let mut hidden = None;
    let (genv, new_vm) = match executor_globals(l) {
        Some(t) => (t, false),
        None => {
            let mut below = game;
            if push_layer(l, game) {
                below = table_ptr(l, -1);
            }
            if !push_layer(l, below) {
                log!("exec: table primitives unresolved, scripts share the game's globals");
                install_executor_api(l);
                return;
            }
            let t = table_ptr(l, -1);
            registry_set(l, GENV_FIELD);
            if push_layer(l, t) {
                registry_set(l, HELPERS_FIELD);
            }
            if below != game {
                *top_slot(l) -= 16;
                hidden = Some(below);
            }
            (t, true)
        }
    };
    set_globals(l, genv);
    if new_vm {
        install_executor_api(l);
        hide_helpers(l, hidden);
    }
    if push_layer(l, genv) {
        let own = table_ptr(l, -1);
        *((own + TABLE_SAFEENV) as *mut u8) = *((game + TABLE_SAFEENV) as *const u8);
        set_globals(l, own);
        *top_slot(l) -= 16;
    }
}

unsafe fn hide_helpers(l: usize, hidden: Option<usize>) {
    let (Some(genv), Some(helpers)) = (executor_globals(l), registry_get(l, HELPERS_FIELD)) else { return };
    for (k, v) in table_entries(genv) {
        if k.tt != TT_STRING || !tstring_bytes(k.value).starts_with(b"__rk_") {
            continue;
        }
        let Ok(key) = std::ffi::CString::new(tstring_bytes(k.value)) else { continue };
        push_table(l, helpers.value);
        lua_push_raw(l, v);
        vm::set_field(l, -2, &key);
        push_table(l, genv);
        vm::push_nil(l);
        vm::set_field(l, -2, &key);
        *top_slot(l) -= 32;
    }
    let elevate = raw_field(helpers.value, b"__rk_elevate");
    if let (Some(hidden), Some(elevate), Ok(name)) = (hidden, elevate, std::ffi::CString::new(elevate_name())) {
        push_table(l, hidden);
        lua_push_raw(l, elevate);
        vm::set_field(l, -2, &name);
        *top_slot(l) -= 16;
    }
}

pub(crate) unsafe fn use_prelude_globals(l: usize) -> Option<usize> {
    let helpers = registry_get(l, HELPERS_FIELD)?;
    let own = (*(l as *const LuaState)).gt as usize;
    set_globals(l, helpers.value);
    Some(own)
}

pub(crate) unsafe fn restore_globals(l: usize, own: usize) {
    set_globals(l, own);
}

pub(crate) unsafe fn name_closure(l: usize, c: usize, name: &str) {
    let field = debugname_field(c) as *mut usize;
    let (0, Some(helpers)) = (*field, registry_get(l, HELPERS_FIELD)) else { return };
    let Ok(key) = std::ffi::CString::new(format!("__rk_name_{name}")) else { return };
    push_table(l, helpers.value);
    lua_push_string(l, name.as_bytes());
    let text = read_value(*top_slot(l) - 16).value;
    vm::set_field(l, -2, &key);
    *top_slot(l) -= 16;
    *field = text;
}

pub(crate) extern "C" fn rk_name(l: usize) -> i32 {
    unsafe {
        let c = arg_closure_ptr(l, 1);
        if c != 0 && *((c + CL_IS_C) as *const u8) != 0 {
            if let Some(name) = lua_arg_string(l, 1) {
                name_closure(l, c, &name);
            }
        }
    }
    0
}

pub(crate) extern "C" fn rk_finish(l: usize) -> i32 {
    unsafe {
        let Some(genv) = executor_globals(l) else { return 0 };
        for name in ["debug", "crypt", "cache", "base64", "Drawing", "WebSocket"] {
            if let Some(t) = raw_field(genv, name.as_bytes()).filter(|t| t.tt == TT_TABLE) {
                *((t.value + T_FLAGS) as *mut u8) = 1;
            }
        }
    }
    0
}

pub(super) extern "C" fn rk_getgenv(l: usize) -> i32 {
    unsafe { push_table(l, executor_globals(l).unwrap_or_else(|| game_globals(l))) };
    1
}

unsafe fn strict_level(l: usize) -> Result<u32, String> {
    let text = || lua_arg_string(l, 0)?.trim().parse::<f64>().ok();
    let n = number_arg(l).or_else(text).ok_or_else(|| bad_argument(l, "getfenv", "number"))?;
    u32::try_from(n as i32).map_err(|_| "invalid argument #1 to 'getfenv' (level must be non-negative)".into())
}

pub(super) extern "C" fn rk_getfenv(l: usize) -> i32 {
    unsafe {
        let c = arg_closure_ptr(l, 1);
        let closure = if c != 0 {
            hooked_original(c).unwrap_or(c)
        } else {
            let level = if vm::type_tag(l, 1).unwrap_or(0) == 0 {
                Some(1)
            } else if strict() {
                match strict_level(l) {
                    Ok(level) => Some(level),
                    Err(msg) => return lua_raise(l, &msg),
                }
            } else {
                lua_arg_u32(l, 1)
            };
            let closure = closure_at(l, level.unwrap_or(1) as usize);
            if closure == 0 && level.is_some_and(|n| n > 0) {
                return lua_raise(l, "invalid argument #1 to 'getfenv' (invalid level)");
            }
            closure
        };
        let env = if closure != 0 && *((closure + CL_IS_C) as *const u8) == 0 {
            *((closure + CL_ENV) as *const usize)
        } else {
            (*(l as *const LuaState)).gt as usize
        };
        let env = match registry_get(l, HELPERS_FIELD) {
            Some(helpers) if helpers.value == env => (*(l as *const LuaState)).gt as usize,
            _ => env,
        };
        *((env + TABLE_SAFEENV) as *mut u8) = 0;
        push_table(l, env);
    }
    1
}

unsafe fn closure_at(l: usize, level: usize) -> usize {
    use crate::core::roblox::state::CallInfo;
    let st = l as *const LuaState;
    let depth = ((*st).ci as usize - (*st).base_ci as usize) / std::mem::size_of::<CallInfo>();
    let real = skip_forwarders(l, level);
    if level == 0 || real >= depth {
        return 0;
    }
    *((*((*st).ci as *const CallInfo).sub(real)).func as *const usize)
}

pub(super) extern "C" fn rk_getrenv(l: usize) -> i32 {
    unsafe {
        let game = game_globals(l);
        push_table(l, game);
        if raw_field(game, b"_G").is_none() {
            if let Some([g, shared]) = game_shared_tables(l) {
                lua_push_raw(l, g);
                vm::set_field(l, -2, c"_G");
                lua_push_raw(l, shared);
                vm::set_field(l, -2, c"shared");
            }
        }
    }
    1
}

unsafe fn game_shared_tables(l: usize) -> Option<[RawValue; 2]> {
    let global = gc_global(l)?;
    let ours = executor_globals(l).unwrap_or(0);
    let mut found = None;
    walk_gc_heap(global, |addr, tt| {
        if found.is_some() || u32::from(tt) != TT_FUNCTION || is_dead(global, addr) {
            return;
        }
        let env = *((addr + CL_ENV) as *const usize);
        if *((addr + CL_IS_C) as *const u8) != 0 || is_preload_closure(addr) || env == 0 || env == ours || is_executor_closure(addr) {
            return;
        }
        let table = |name: &[u8]| raw_field(env, name).filter(|v| v.tt == TT_TABLE);
        if let (Some(_), Some(g), Some(shared)) = (raw_field(env, b"script"), table(b"_G"), table(b"shared")) {
            found = Some([g, shared]);
        }
    });
    found
}
