// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::logging::{log, tell};
use crate::core::luau::offsets::TT_STRING;
use crate::core::luau::stack::{lua_arg_bytes, lua_arg_string, lua_push_bool, lua_push_string, lua_pushvalue};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::vm;
use crate::functions::compat::bad_argument;
use crate::functions::identity::caps::is_exec_thread;

pub(crate) extern "C" fn rk_getclipboard(l: usize) -> i32 {
    let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
    unsafe { lua_push_string(l, text.as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_executecode(l: usize) -> i32 {
    if unsafe { vm::type_tag(l, 1) } != Some(TT_STRING) {
        return unsafe { lua_raise(l, &bad_argument(l, "executecode", "string")) };
    }
    let src = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    match crate::core::exec::queue_script(&src) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("executecode: {e}")) },
    }
}

pub(crate) extern "C" fn rk_setclipboard(l: usize) -> i32 {
    let s = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    match arboard::Clipboard::new().and_then(|mut c| c.set_text(s.clone())) {
        Ok(()) => log!(&format!("setclipboard: {} bytes", s.len())),
        Err(e) => tell(&format!("setclipboard: FAILED ({e}), {} bytes dropped", s.len())),
    }
    0
}

pub(crate) const IDENTITY_VERSION: &str = concat!("A-", env!("CARGO_PKG_VERSION"));

pub(crate) extern "C" fn rk_identifyexecutor(l: usize) -> i32 {
    unsafe {
        lua_push_string(l, b"Rakione");
        lua_push_string(l, IDENTITY_VERSION.as_bytes());
    }
    2
}

pub(crate) extern "C" fn rk_gethwid(l: usize) -> i32 {
    unsafe { lua_push_string(l, crate::functions::http::client::hwid().as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_getreg(l: usize) -> i32 {
    unsafe { lua_pushvalue(l, -10000) };
    1
}

pub(crate) extern "C" fn rk_checkcaller(l: usize) -> i32 {
    unsafe { lua_push_bool(l, is_exec_thread(l)) };
    1
}
