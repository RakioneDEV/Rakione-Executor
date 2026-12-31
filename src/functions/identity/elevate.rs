// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{SEC_CTX_CAPS, SEC_CTX_RESOLVER};
use crate::core::exec::owned::{maybe_prune, own_thread};
use crate::core::logging::{RateLimit, log};
use crate::core::luau::offsets::{L_EXTRA, X_CAPS, X_IDENTITY};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::sec_ctx::current_sec_ctx;
use crate::core::luau::stack::lua_arg_string;
use crate::functions::identity::api::START_IDENTITY;
use crate::functions::identity::caps::{EXEC_IDENTITY, identity_caps, thread_extra, write_identity};

pub(crate) extern "C" fn rk_markself(l: usize) -> i32 {
    own_thread(l);
    0
}

pub(crate) extern "C" fn rk_capsnap(l: usize) -> i32 {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| crate::core::logging::dev_var("RAKIONE_CAPPROBE").as_deref() == Some("1")) {
        return 0;
    }
    unsafe {
        let label = lua_arg_string(l, 0).unwrap_or_default();
        let ctx = current_sec_ctx();
        if ctx == 0 {
            log!(&format!("capsnap {label}: ctx=null"));
            return 0;
        }
        let caps = *((ctx + SEC_CTX_CAPS) as *const usize);
        let resolver = *((ctx + SEC_CTX_RESOLVER) as *const usize);
        static RL: RateLimit = RateLimit::new();
        RL.log(|| format!("capsnap {label}: ctx={ctx:#x} caps={caps:#x} resolver={resolver:#x}"));
    }
    0
}

pub(crate) extern "C" fn rk_elevate(l: usize) -> i32 {
    unsafe {
        let ctx = current_sec_ctx();
        if ctx == 0 {
            return 0;
        }
        if let Some(e) = thread_extra(l) {
            let (id, caps) = (*((e + X_IDENTITY) as *const u32), *((e + X_CAPS) as *const usize));
            if caps != usize::MAX && caps == identity_caps(id, true) {
                write_identity(l, id, id, caps);
                return 0;
            }
        }
        let old_id = *(ctx as *const u32);
        let old_caps = *((ctx + SEC_CTX_CAPS) as *const usize);
        let _ = START_IDENTITY.compare_exchange(
            u32::MAX,
            old_id,
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
        );
        *(ctx as *mut u32) = EXEC_IDENTITY;
        *((ctx + SEC_CTX_CAPS) as *mut usize) = usize::MAX;
        let extra = *((l + L_EXTRA) as *const usize);
        if sig_rd(extra + X_CAPS).is_some() {
            *((extra + X_CAPS) as *mut usize) = usize::MAX;
            *((extra + X_IDENTITY) as *mut u32) = EXEC_IDENTITY;
        }
        own_thread(l);
        maybe_prune(l);
        *((ctx + SEC_CTX_RESOLVER) as *mut usize) = 0;
        static RL: RateLimit = RateLimit::new();
        RL.log(|| {
            format!(
                "elevate: ctx={ctx:#x} identity {old_id}->{EXEC_IDENTITY} caps {old_caps:#x}->{:#x}",
                usize::MAX
            )
        });
    }
    0
}
