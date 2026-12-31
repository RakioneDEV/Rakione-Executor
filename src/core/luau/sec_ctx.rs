// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::addrs::SEC_CTX_GET_ADDR;
use crate::core::luau::types::SecCtxGetFn;

pub(crate) static SEC_CTX_DESCRIPTOR_ADDR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn find_sec_ctx_descriptor(code: &[u8], at: usize, get: usize) -> Option<usize> {
    let rip = |end: usize, disp: &[u8]| {
        let disp = i32::from_le_bytes(disp.try_into().ok()?);
        Some((at + end).wrapping_add_signed(disp as isize))
    };
    code.windows(17).enumerate().find_map(|(i, w)| {
        if w[..3] != [0x48, 0x8D, 0x3D] || w[7..13] != [0xBE, 1, 0, 0, 0, 0xE8] {
            return None;
        }
        if rip(i + 17, &w[13..17])? != get {
            return None;
        }
        rip(i + 7, &w[3..7])
    })
}

const SEC_CTX_MODE: i32 = 1;

pub(crate) unsafe fn current_sec_ctx() -> usize {
    let f = SEC_CTX_GET_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let descriptor = SEC_CTX_DESCRIPTOR_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 || descriptor == 0 {
        return 0;
    }
    let get: SecCtxGetFn = std::mem::transmute(f);
    get(descriptor, SEC_CTX_MODE)
}
