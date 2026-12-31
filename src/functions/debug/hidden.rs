// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashSet;
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::RwLock;

use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::hooks::memory::detour;
use crate::core::logging::log;
use crate::core::luau::addrs::LUA_CREATETABLE_ADDR;
use crate::core::luau::offsets::TT_FUNCTION;
use crate::core::luau::stack::{arg_closure_ptr, lua_arg_bool, lua_push_nil, top_slot};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{RawValue, lua_push_raw};
use crate::core::luau::vm;
use crate::core::roblox::state::{CallInfo, LuaState};
use crate::functions::environment::{registry_get, registry_set};

type GetInfo = unsafe extern "C" fn(usize, i32, usize, usize) -> i32;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static ANY_HIDDEN: AtomicBool = AtomicBool::new(false);
static HIDDEN: RwLock<Option<HashSet<usize>>> = RwLock::new(None);

const ANCHORS: &CStr = c"__rk_hidden";

unsafe fn real_level(l: usize, level: i32) -> Option<i32> {
    let thread = l as *const LuaState;
    let (top, base) = ((*thread).ci as *const CallInfo, (*thread).base_ci as *const CallInfo);
    let frames = top.offset_from(base).max(0) as i32;
    let hidden = HIDDEN.read().unwrap_or_else(|e| e.into_inner());
    let hidden = hidden.as_ref()?;
    let mut left = level;
    for real in 0..frames {
        let function = (*top.sub(real as usize)).func as *const usize;
        if !function.is_null() && hidden.contains(&*function) {
            continue;
        }
        if left == 0 {
            return Some(real);
        }
        left -= 1;
    }
    None
}

unsafe extern "C" fn get_info(l: usize, level: i32, what: usize, ar: usize) -> i32 {
    let original: GetInfo = std::mem::transmute(ORIGINAL.load(Ordering::Acquire));
    if level < 0 || !ANY_HIDDEN.load(Ordering::Relaxed) {
        return original(l, level, what, ar);
    }
    match real_level(l, level) {
        Some(real) => original(l, real, what, ar),
        None => 0,
    }
}

pub(crate) fn install(img: &Image) {
    let Ok(addr) = resolve_one(img, &crate::core::roblox::sigs::LUA_GETINFO) else {
        log!("setstackhidden: lua_getinfo not found, unavailable");
        return;
    };
    if let Err(e) = unsafe { detour(addr, get_info as *const () as usize, &ORIGINAL) } {
        log!(&format!("setstackhidden: {e}"));
    }
}

pub(crate) extern "C" fn rk_setstackhidden(l: usize) -> i32 {
    unsafe {
        let function = arg_closure_ptr(l, 1);
        if function == 0 {
            return lua_raise(l, "invalid argument #1 to 'setstackhidden' (function expected)");
        }
        if ORIGINAL.load(Ordering::Acquire) == 0 {
            return lua_raise(l, "setstackhidden: engine function unresolved");
        }
        let hide = lua_arg_bool(l, 1);
        if registry_get(l, ANCHORS).is_none() {
            let create: CreateTableFn = std::mem::transmute(LUA_CREATETABLE_ADDR.load(Ordering::Relaxed));
            create(l, 0, 0);
            registry_set(l, ANCHORS);
        }
        let (Some(anchors), Ok(key)) = (registry_get(l, ANCHORS), CString::new(format!("{function:x}"))) else {
            return lua_raise(l, "setstackhidden: registry unavailable");
        };
        lua_push_raw(l, anchors);
        if hide {
            lua_push_raw(l, RawValue { value: function, extra: 0, tt: TT_FUNCTION });
        } else {
            lua_push_nil(l);
        }
        vm::set_field(l, -2, &key);
        *top_slot(l) -= 16;
        let mut hidden = HIDDEN.write().unwrap_or_else(|e| e.into_inner());
        let set = hidden.get_or_insert_default();
        if hide {
            set.insert(function);
        } else {
            set.remove(&function);
        }
        ANY_HIDDEN.store(!set.is_empty(), Ordering::Relaxed);
    }
    0
}
