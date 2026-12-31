// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::exec::owned::{is_owned, own_thread};
use crate::core::hooks::rearm::SEC_CTX_OWNER_L_OFF;
use crate::core::logging::RateLimit;
use crate::core::luau::offsets::{L_EXTRA, X_CAPS, X_IDENTITY};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::sec_ctx::current_sec_ctx;

const IDENTITY_CAPS: [usize; 13] = [
    0x2000000000000003,
    0x0000000000000000,
    0x300000000000000b,
    0x2000000000000003,
    0x2000000000000001,
    0x700000000000000b,
    0x200000000000003f,
    0x200000000000003f,
    0x000000000000000c,
    0x6000000000000003,
    0x2000000000000000,
    0x1000000000000000,
    0x000000000000000c,
];

const SCRIPT_BASE_CAPS: usize = 0x003f_ffff_ffff_ff00;

pub(crate) const EXEC_THREAD_BIT: usize = 1 << 63;

pub(crate) const EXEC_IDENTITY: u32 = 8;

pub(crate) fn identity_caps(id: u32, exec: bool) -> usize {
    let engine = (id as usize).checked_sub(1).and_then(|i| IDENTITY_CAPS.get(i)).copied().unwrap_or(0) | SCRIPT_BASE_CAPS;
    match (exec, id) {
        (true, EXEC_IDENTITY) => usize::MAX,
        (true, _) => engine | EXEC_THREAD_BIT,
        (false, _) => engine,
    }
}

pub(crate) unsafe fn thread_extra(l: usize) -> Option<usize> {
    let e = *((l + L_EXTRA) as *const usize);
    sig_rd(e.checked_add(X_CAPS)?).map(|_| e)
}

pub(crate) unsafe fn is_exec_thread(l: usize) -> bool {
    match thread_extra(l) {
        Some(e) => *((e + X_CAPS) as *const usize) & EXEC_THREAD_BIT != 0,
        None => is_owned(l),
    }
}

pub(super) unsafe fn write_identity(l: usize, ctx_id: u32, base_id: u32, caps: usize) -> bool {
    let ctx = current_sec_ctx();
    let Some(extra) = thread_extra(l).filter(|_| ctx != 0) else {
        static RL: RateLimit = RateLimit::new();
        RL.log(|| format!("setthreadidentity: no context for L={l:#x} (ctx={ctx:#x}), ignored"));
        return false;
    };
    if caps & EXEC_THREAD_BIT != 0 && !is_owned(l) {
        own_thread(l);
    }
    *((extra + X_CAPS) as *mut usize) = caps;
    *((extra + X_IDENTITY) as *mut u32) = base_id;
    *(ctx as *mut u32) = ctx_id;
    *((ctx + SEC_CTX_OWNER_L_OFF) as *mut usize) = l;
    *((ctx + 40) as *mut usize) = caps;
    *((ctx + 48) as *mut usize) = 0;
    true
}
