// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::hooks::memory::patch_via_shared_alias;
use crate::core::logging::log;

pub(crate) fn neuter_bytecode_verify(img: &Image) {
    let Ok(addr) = resolve_one(img, &crate::core::roblox::sigs::BYTECODE_VERIFY) else {
        log!("bytecode-verify neuter: could not resolve; scripts >= 280 bytes will fail to load");
        return;
    };
    const PATCH: [u8; 3] = [0x31, 0xC0, 0xC3];
    let have = unsafe { std::slice::from_raw_parts(addr as *const u8, 4) };
    if !(have[0] == 0x55 && have[1] == 0x48 && have[2] == 0x89 && have[3] == 0xE5) {
        log!(&format!("bytecode-verify neuter: unexpected prologue at {addr:#x} ({have:02x?}), skipping"));
        return;
    }
    match unsafe { patch_via_shared_alias(addr, &PATCH) } {
        Ok(()) => log!(&format!("bytecode-verify neutered at {addr:#x} (xor eax,eax; ret)")),
        Err(e) => log!(&format!("bytecode-verify neuter: patch failed at {addr:#x}: {e}")),
    }
}

fn neuter_instance_access_check(img: &Image) {
    let Ok(addr) = resolve_one(img, &crate::core::roblox::sigs::INSTANCE_ACCESS_CHECK) else {
        log!("instance-access neuter: could not resolve; CoreGui/gethui stay gated");
        return;
    };
    const PATCH: [u8; 6] = [0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3];
    let have = unsafe { std::slice::from_raw_parts(addr as *const u8, 4) };
    if !(have[0] == 0x55 && have[1] == 0x48 && have[2] == 0x89 && have[3] == 0xE5) {
        log!(&format!("instance-access neuter: unexpected prologue at {addr:#x} ({have:02x?}), skipping"));
        return;
    }
    match unsafe { patch_via_shared_alias(addr, &PATCH) } {
        Ok(()) => log!(&format!("instance-access check neutered at {addr:#x} (mov eax,1; ret)")),
        Err(e) => log!(&format!("instance-access neuter: patch failed at {addr:#x}: {e}")),
    }
}
