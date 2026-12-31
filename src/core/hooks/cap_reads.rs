// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::hooks::memory::{alloc_trampoline, patch_via_shared_alias, write_jmp_rax};
use crate::core::hooks::rearm::{TRAMPOLINE_REARM, rearm_fixup};
use crate::core::logging::log;
use crate::core::luau::sec_ctx::current_sec_ctx;

extern "C" fn rearm_fixup_current_thread() {
    unsafe {
        let ctx = current_sec_ctx();
        rearm_fixup(ctx);
    }
}

unsafe fn install_cap_read_hook_a(addr: usize) {
    const PATCH_LEN: usize = 27;
    const ORIG_PROLOGUE: [u8; PATCH_LEN] = [
        0x55, 0x48, 0x89, 0xE5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x53, 0x48, 0x89, 0xCB, 0x49, 0x89, 0xD6, 0x49,
        0x89, 0xF7, 0x49, 0x89, 0xFC, 0x48, 0x8B, 0x7F, 0x28,
    ];
    unsafe {
        let Some(tramp) = alloc_trampoline() else {
            log!("cap_read_site_a: mmap failed, skipping");
            return;
        };
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
        let mut off = 0usize;
        buf[off..off + 5].copy_from_slice(&[0x57, 0x56, 0x52, 0x51, 0x50]);
        off += 5;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(rearm_fixup as usize as u64).to_le_bytes());
        off += 10;
        buf[off..off + 2].copy_from_slice(&[0xFF, 0xD0]);
        off += 2;
        buf[off..off + 5].copy_from_slice(&[0x58, 0x59, 0x5A, 0x5E, 0x5F]);
        off += 5;
        buf[off..off + PATCH_LEN].copy_from_slice(&ORIG_PROLOGUE);
        off += PATCH_LEN;
        write_jmp_rax(addr + PATCH_LEN, &mut buf[off..off + 12]);
        off += 12;
        log!(&format!("cap_read_site_a: trampoline built ({off} bytes) at {tramp:#x}"));

        TRAMPOLINE_REARM.lock().unwrap().push(tramp);

        let mut patch = [0x90u8; PATCH_LEN];
        write_jmp_rax(tramp, &mut patch[..12]);
        if let Err(e) = patch_via_shared_alias(addr, &patch) {
            log!(&format!("cap_read_site_a: patch failed at {addr:#x}: {e}, skipping"));
            return;
        }
        log!(&format!("cap_read_site_a: hooked at {addr:#x} -> trampoline {tramp:#x}"));
    }
}

unsafe fn install_cap_read_hook_b(addr: usize) {
    const PATCH_LEN: usize = 13;
    const ORIG_PROLOGUE: [u8; PATCH_LEN] = [0x55, 0x48, 0x89, 0xE5, 0x41, 0x57, 0x41, 0x56, 0x53, 0x50, 0x49, 0x89, 0xFE];
    unsafe {
        let Some(tramp) = alloc_trampoline() else {
            log!("cap_read_site_b: mmap failed, skipping");
            return;
        };
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
        let mut off = 0usize;
        buf[off] = 0x57;
        off += 1;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(rearm_fixup_current_thread as usize as u64).to_le_bytes());
        off += 10;
        buf[off..off + 2].copy_from_slice(&[0xFF, 0xD0]);
        off += 2;
        buf[off] = 0x5F;
        off += 1;
        buf[off..off + PATCH_LEN].copy_from_slice(&ORIG_PROLOGUE);
        off += PATCH_LEN;
        write_jmp_rax(addr + PATCH_LEN, &mut buf[off..off + 12]);
        off += 12;
        log!(&format!("cap_read_site_b: trampoline built ({off} bytes) at {tramp:#x}"));

        TRAMPOLINE_REARM.lock().unwrap().push(tramp);

        let mut patch = [0x90u8; PATCH_LEN];
        write_jmp_rax(tramp, &mut patch[..12]);
        if let Err(e) = patch_via_shared_alias(addr, &patch) {
            log!(&format!("cap_read_site_b: patch failed at {addr:#x}: {e}, skipping"));
            return;
        }
        log!(&format!("cap_read_site_b: hooked at {addr:#x} -> trampoline {tramp:#x}"));
    }
}

unsafe fn install_cap_read_hook_c(addr: usize) {
    const PATCH_LEN: usize = 33;
    const ORIG_PROLOGUE: [u8; PATCH_LEN] = [
        0x55, 0x48, 0x89, 0xE5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x53, 0x48, 0x81, 0xEC, 0x58, 0x02,
        0x00, 0x00, 0x49, 0x89, 0xD6, 0x48, 0x89, 0xB5, 0x80, 0xFD, 0xFF, 0xFF, 0x48, 0x89, 0xFB,
    ];
    unsafe {
        let Some(tramp) = alloc_trampoline() else {
            log!("cap_read_site_c: mmap failed, skipping");
            return;
        };
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
        let mut off = 0usize;
        buf[off..off + 5].copy_from_slice(&[0x57, 0x56, 0x52, 0x51, 0x50]);
        off += 5;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(rearm_fixup_current_thread as usize as u64).to_le_bytes());
        off += 10;
        buf[off..off + 2].copy_from_slice(&[0xFF, 0xD0]);
        off += 2;
        buf[off..off + 5].copy_from_slice(&[0x58, 0x59, 0x5A, 0x5E, 0x5F]);
        off += 5;
        buf[off..off + PATCH_LEN].copy_from_slice(&ORIG_PROLOGUE);
        off += PATCH_LEN;
        write_jmp_rax(addr + PATCH_LEN, &mut buf[off..off + 12]);
        off += 12;
        log!(&format!("cap_read_site_c: trampoline built ({off} bytes) at {tramp:#x}"));

        TRAMPOLINE_REARM.lock().unwrap().push(tramp);

        let mut patch = [0x90u8; PATCH_LEN];
        write_jmp_rax(tramp, &mut patch[..12]);
        if let Err(e) = patch_via_shared_alias(addr, &patch) {
            log!(&format!("cap_read_site_c: patch failed at {addr:#x}: {e}, skipping"));
            return;
        }
        log!(&format!("cap_read_site_c: hooked at {addr:#x} -> trampoline {tramp:#x}"));
    }
}

unsafe fn install_cap_read_hook_d(addr: usize) {
    const PATCH_LEN: usize = 13;
    const ORIG_PROLOGUE: [u8; PATCH_LEN] = [0x55, 0x48, 0x89, 0xE5, 0x41, 0x56, 0x53, 0x49, 0x89, 0xF6, 0x48, 0x89, 0xFB];
    unsafe {
        let Some(tramp) = alloc_trampoline() else {
            log!("cap_read_site_d: mmap failed, skipping");
            return;
        };
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 4096);
        let mut off = 0usize;
        buf[off..off + 5].copy_from_slice(&[0x57, 0x56, 0x52, 0x51, 0x50]);
        off += 5;
        buf[off..off + 3].copy_from_slice(&[0x48, 0x89, 0xF7]);
        off += 3;
        buf[off] = 0x48;
        buf[off + 1] = 0xB8;
        buf[off + 2..off + 10].copy_from_slice(&(rearm_fixup as usize as u64).to_le_bytes());
        off += 10;
        buf[off..off + 2].copy_from_slice(&[0xFF, 0xD0]);
        off += 2;
        buf[off..off + 5].copy_from_slice(&[0x58, 0x59, 0x5A, 0x5E, 0x5F]);
        off += 5;
        buf[off..off + PATCH_LEN].copy_from_slice(&ORIG_PROLOGUE);
        off += PATCH_LEN;
        write_jmp_rax(addr + PATCH_LEN, &mut buf[off..off + 12]);
        off += 12;
        log!(&format!("cap_read_site_d: trampoline built ({off} bytes) at {tramp:#x}"));

        TRAMPOLINE_REARM.lock().unwrap().push(tramp);

        let mut patch = [0x90u8; PATCH_LEN];
        write_jmp_rax(tramp, &mut patch[..12]);
        if let Err(e) = patch_via_shared_alias(addr, &patch) {
            log!(&format!("cap_read_site_d: patch failed at {addr:#x}: {e}, skipping"));
            return;
        }
        log!(&format!("cap_read_site_d: hooked at {addr:#x} (rva {:#x}) -> trampoline {tramp:#x}", crate::core::roblox::sigs::CAP_READ_SITE_D.rva));
    }
}

pub(crate) fn install_cap_read_hooks(img: &Image) {
    match resolve_one(img, &crate::core::roblox::sigs::CAP_READ_SITE_A) {
        Ok(addr) => unsafe { install_cap_read_hook_a(addr) },
        Err(_) => log!("cap_read_site_a: could not resolve, skipping (Plugin capability gate may still fire)"),
    }
    match resolve_one(img, &crate::core::roblox::sigs::INSTANCE_ACCESS_CHECK) {
        Ok(addr) => unsafe { install_cap_read_hook_b(addr) },
        Err(_) => log!("cap_read_site_b: could not resolve, skipping (Plugin capability gate may still fire)"),
    }
    match resolve_one(img, &crate::core::roblox::sigs::CAP_READ_SITE_C) {
        Ok(addr) => unsafe { install_cap_read_hook_c(addr) },
        Err(_) => log!("cap_read_site_c: could not resolve, skipping (GetService(CoreGui) may still return nil)"),
    }
    match resolve_one(img, &crate::core::roblox::sigs::CAP_READ_SITE_D) {
        Ok(addr) => unsafe { install_cap_read_hook_d(addr) },
        Err(_) => log!("cap_read_site_d: could not resolve, skipping (Instance access may still fail with lacking capability Plugin)"),
    }
}
