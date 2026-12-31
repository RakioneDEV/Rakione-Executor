// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::stack::lua_arg_string;

pub(crate) static WRONG_DM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) extern "C" fn rk_notgame(_l: usize) -> i32 {
    WRONG_DM.store(true, std::sync::atomic::Ordering::Relaxed);
    0
}

pub(crate) extern "C" fn rk_gameok(l: usize) -> i32 {
    if let Some(id) = unsafe { lua_arg_string(l, 0) } {
        crate::functions::http::web_id::set_job_id(&id);
    }
    crate::core::exec::ran(true);
    0
}
