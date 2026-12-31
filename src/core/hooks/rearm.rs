// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{REARM_A_MOV_BYTES, REARM_B_MOV_BYTES, REARM_STORE_BYTES, SEC_CTX_CAPS, SEC_CTX_OWNER, SEC_CTX_RESOLVER};
use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::exec::owned::is_owned;
use crate::core::hooks::memory::{alloc_trampoline, patch_via_shared_alias, write_jmp_rax};
use crate::core::hooks::resume::INJECTING;
use crate::core::logging::{RateLimit, log};
use crate::core::luau::offsets::{X_CAPS, X_IDENTITY};
use crate::functions::identity::caps::{EXEC_IDENTITY, EXEC_THREAD_BIT, identity_caps, thread_extra};

pub(crate) const SEC_CTX_OWNER_L_OFF: usize = SEC_CTX_OWNER;

pub(super) extern "C" fn rearm_fixup(ctx: usize) {
    if ctx == 0 {
        return;
    }
    unsafe {
        let l = *((ctx + SEC_CTX_OWNER_L_OFF) as *const usize);
        if l == 0 {
            return;
        }
        let injecting = INJECTING.with(|f| f.get()).then_some(usize::MAX);
        let caps = *((ctx + SEC_CTX_CAPS) as *const usize);
        let marked = caps & EXEC_THREAD_BIT != 0;
        let armed = *((ctx + SEC_CTX_RESOLVER) as *const usize) != 0;
        let wanted = if marked && !armed {
            (*(ctx as *const u32) == EXEC_IDENTITY).then_some(usize::MAX)
        } else if marked || is_owned(l) {
            match thread_extra(l) {
                Some(e) if *((e + X_CAPS) as *const usize) & EXEC_THREAD_BIT != 0 => {
                    Some(identity_caps(*((e + X_IDENTITY) as *const u32), true))
                }
                _ => injecting,
            }
        } else {
            injecting
        };
        let Some(wanted) = wanted else { return };
        if capprobe_on() {
            static RL: RateLimit = RateLimit::new();
            RL.log(|| format!("rearm_fixup: ctx={ctx:#x} owner_l={l:#x} armed={armed} caps {caps:#x}->{wanted:#x}"));
        }
        *((ctx + SEC_CTX_CAPS) as *mut usize) = wanted;
        *((ctx + SEC_CTX_RESOLVER) as *mut usize) = 0;
    }
}

pub(crate) fn capprobe_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::core::logging::dev_var("RAKIONE_CAPPROBE").as_deref() == Some("1"))
}

unsafe fn install_rearm_hook(name: &str, addr: usize, mov_r13_18: [u8; 4], patch_len: usize) {
    unsafe {
        let disp = std::ptr::read_unaligned((addr + 3) as *const i32);
        let target_fn = (addr + 7).wrapping_add_signed(disp as isize);
        let Some(tramp) = alloc_trampoline() else {
            log!(&format!("{name}: mmap failed, skipping"));
            return;
        };
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
        let mut off = 0usize;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(target_fn as u64).to_le_bytes());
        off += 10;
        buf[off..off + 4].copy_from_slice(&REARM_STORE_BYTES);
        off += 4;
        buf[off..off + 4].copy_from_slice(&mov_r13_18);
        off += 4;
        buf[off..off + 11].copy_from_slice(&[
            0x51, 0x52, 0x56,
            0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
        ]);
        off += 11;
        buf[off..off + 3].copy_from_slice(&[0x4C, 0x89, 0xEF]);
        off += 3;
        buf[off..off + 8].copy_from_slice(&[
            0x55,
            0x48, 0x89, 0xE5,
            0x48, 0x83, 0xE4, 0xF0,
        ]);
        off += 8;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(rearm_fixup as usize as u64).to_le_bytes());
        off += 10;
        buf[off..off + 2].copy_from_slice(&[0xFF, 0xD0]);
        off += 2;
        buf[off..off + 4].copy_from_slice(&[0x48, 0x89, 0xEC, 0x5D]);
        off += 4;
        buf[off..off + 2].copy_from_slice(&[0x41, 0x5B]);
        off += 2;
        buf[off..off + 2].copy_from_slice(&[0x41, 0x5A]);
        off += 2;
        buf[off..off + 2].copy_from_slice(&[0x41, 0x59]);
        off += 2;
        buf[off..off + 2].copy_from_slice(&[0x41, 0x58]);
        off += 2;
        buf[off] = 0x5E;
        off += 1;
        buf[off] = 0x5A;
        off += 1;
        buf[off] = 0x59;
        off += 1;
        write_jmp_rax(addr + patch_len, &mut buf[off..off + 12]);
        off += 12;
        log!(&format!("{name}: trampoline built ({off} bytes) at {tramp:#x}, target_fn={target_fn:#x}"));

        TRAMPOLINE_REARM.lock().unwrap().push(tramp);

        let mut patch = [0u8; 15];
        write_jmp_rax(tramp, &mut patch[..12]);
        patch[12] = 0x90;
        patch[13] = 0x90;
        patch[14] = 0x90;
        debug_assert!((12..=15).contains(&patch_len));
        if let Err(e) = patch_via_shared_alias(addr, &patch[..patch_len]) {
            log!(&format!("{name}: patch failed at {addr:#x}: {e}, skipping"));
            return;
        }
        log!(&format!("{name}: hooked at {addr:#x} -> trampoline {tramp:#x}"));
    }
}

pub(crate) static TRAMPOLINE_REARM: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn install_rearm_hooks(img: &Image) {
    match resolve_one(img, &crate::core::roblox::sigs::REARM_SITE_A) {
        Ok(addr) => unsafe { install_rearm_hook("rearm_site_a", addr, REARM_A_MOV_BYTES, 15) },
        Err(_) => log!("rearm_site_a: could not resolve, skipping (CoreGui access may still be re-gated)"),
    }
    match resolve_one(img, &crate::core::roblox::sigs::REARM_SITE_B) {
        Ok(addr) => unsafe { install_rearm_hook("rearm_site_b", addr, REARM_B_MOV_BYTES, 15) },
        Err(_) => log!("rearm_site_b: could not resolve, skipping (CoreGui access may still be re-gated)"),
    }
}
