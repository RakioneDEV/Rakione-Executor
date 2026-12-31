// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{X_CAPS, X_IDENTITY};
use crate::core::luau::sec_ctx::current_sec_ctx;
use crate::core::luau::stack::{lua_arg_u32, lua_index2addr, lua_push_number};
use crate::core::luau::thunk::lua_raise;
use crate::functions::identity::caps::{
    EXEC_IDENTITY, EXEC_THREAD_BIT, identity_caps, is_exec_thread, thread_extra, write_identity,
};

pub(crate) extern "C" fn rk_getthreadidentity(l: usize) -> i32 {
    unsafe {
        let ctx = current_sec_ctx();
        let id = match thread_extra(l) {
            Some(e) if *((e + X_CAPS) as *const usize) == usize::MAX => EXEC_IDENTITY,
            Some(e) if *((e + X_CAPS) as *const usize) & EXEC_THREAD_BIT != 0 => *((e + X_IDENTITY) as *const u32),
            _ if ctx != 0 => *(ctx as *const u32),
            _ => 2,
        };
        lua_push_number(l, f64::from(id as i32));
    }
    1
}

pub(crate) static START_IDENTITY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

pub(crate) extern "C" fn rk_rawidentity(l: usize) -> i32 {
    unsafe {
        let ctx = current_sec_ctx();
        let id = match START_IDENTITY.load(std::sync::atomic::Ordering::Relaxed) {
            u32::MAX if ctx != 0 => *(ctx as *const u32),
            u32::MAX => 2,
            id => id,
        };
        lua_push_number(l, id as f64);
    }
    1
}

pub(crate) extern "C" fn rk_setthreadidentity(l: usize) -> i32 {
    unsafe {
        let tv = lua_index2addr(l, 1);
        let id = match if tv == 0 { 0 } else { *((tv + 12) as *const u32) } {
            3 => *(tv as *const f64) as i64 as u32,
            4 => *(tv as *const i32) as u32,
            _ => return lua_raise(l, "invalid argument #1 to 'setthreadidentity' (number expected)"),
        };
        write_identity(l, id, id, identity_caps(id, is_exec_thread(l)));
    }
    0
}

pub(crate) extern "C" fn rk_idbump(l: usize) -> i32 {
    unsafe {
        let ctx = current_sec_ctx();
        let Some(extra) = thread_extra(l).filter(|_| ctx != 0) else {
            return 0;
        };
        let ctx_id = *(ctx as *const u32);
        let base_id = *((extra + X_IDENTITY) as *const u32);
        let caps = *((extra + X_CAPS) as *const usize);
        if !write_identity(l, 8, 8, identity_caps(8, is_exec_thread(l))) {
            return 0;
        }
        for n in [ctx_id, base_id, (caps >> 32) as u32, caps as u32] {
            lua_push_number(l, n as f64);
        }
    }
    4
}

pub(crate) extern "C" fn rk_idrestore(l: usize) -> i32 {
    unsafe {
        if let (Some(ctx_id), Some(base_id), Some(hi), Some(lo)) =
            (lua_arg_u32(l, 1), lua_arg_u32(l, 2), lua_arg_u32(l, 3), lua_arg_u32(l, 4))
        {
            write_identity(l, ctx_id, base_id, (hi as usize) << 32 | lo as usize);
        }
    }
    0
}
