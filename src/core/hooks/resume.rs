// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::state::LuaState;
use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::diagnostics::dumps::dump_state;
use crate::core::exec::blob::exec_blob;
use crate::core::hooks::memory::{
    JMP_R11_LEN, alloc_trampoline, patch_via_shared_alias, write_jmp_r11, write_jmp_rax,
};
use crate::core::logging::log;
use crate::core::logging::session::QUIET;
use crate::core::luau::types::ResumeFn;

const REPLAY_LEN: usize = 13;

const PATCH_LEN: usize = 12;

static CAPPROBE_LEFT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(40);

static DUMPS_LEFT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(8);

static TRAMPOLINE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

extern "C" fn lua_resume_hook(l: usize, from: usize, nargs: i32) -> i32 {
    if DUMPS_LEFT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) > 0 {
        dump_state(l);
    }
    if CAPPROBE_LEFT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) > 0 {
        crate::core::diagnostics::probe::cap_chain("game", l);
    }
    let tramp = TRAMPOLINE.load(std::sync::atomic::Ordering::Relaxed);
    let refused = if INJECTING.with(|f| f.get()) { None } else { unsafe { crate::core::exec::stop::refuse_resume(l, nargs) } };
    let result = if let Some(status) = refused {
        status
    } else if tramp == 0 {
        log!("FATAL: hook ran before trampoline was installed; cannot continue");
        0
    } else {
        unsafe { std::mem::transmute::<usize, ResumeFn>(tramp)(l, from, nargs) }
    };
    if !INJECTING.with(|f| f.get()) {
        crate::core::exec::maybe_queue_print_test();
        let vm = || unsafe { crate::core::roblox::state::global_of(l as *const LuaState) as usize };
        if let Some(script) = crate::core::exec::take_pending(vm) {
            INJECTING.with(|f| f.set(true));
            let mut report = String::new();
            let wrong_vm = unsafe { exec_blob(l, &script.prelude, Some(&script.blob), &mut report) };
            INJECTING.with(|f| f.set(false));
            crate::core::exec::finished(script, wrong_vm, &report);
        } else if let Some(probe) = crate::core::exec::take_probe(vm) {
            INJECTING.with(|f| f.set(true));
            QUIET.with(|q| q.set(true));
            let wrong_vm = unsafe { exec_blob(l, probe, None, &mut String::new()) };
            QUIET.with(|q| q.set(false));
            INJECTING.with(|f| f.set(false));
            crate::core::exec::probe_finished(vm(), wrong_vm);
        }
    }
    result
}

thread_local! {
    pub(crate) static INJECTING: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

pub(crate) fn install_resume_hook(img: &Image) {
    let Ok(addr) = resolve_one(img, &crate::core::roblox::sigs::LUA_RESUME) else {
        log!("lua_resume hook: could not re-resolve address, skipping");
        return;
    };
    unsafe {
        let want = &crate::core::roblox::sigs::LUA_RESUME.pattern[..PATCH_LEN + 1];
        let have = std::slice::from_raw_parts(addr as *const u8, REPLAY_LEN);
        for (i, b) in want.iter().enumerate() {
            if let Some(b) = b {
                if have[i] != *b {
                    log!(&format!(
                        "lua_resume hook: byte mismatch at +{i} (have {:02x} want {b:02x}), aborting",
                        have[i]
                    ));
                    return;
                }
            }
        }
        let Some(tramp) = alloc_trampoline() else {
            log!("lua_resume hook: mmap failed, skipping");
            return;
        };
        const UNCONDITIONAL_LEN: usize = 11;
        let rel8 = have[12] as i8;
        let je_target = (addr + REPLAY_LEN).wrapping_add_signed(rel8 as isize);
        let buf = std::slice::from_raw_parts_mut(tramp as *mut u8, 64);
        buf[..UNCONDITIONAL_LEN].copy_from_slice(&have[..UNCONDITIONAL_LEN]);
        buf[UNCONDITIONAL_LEN] = 0x75;
        buf[UNCONDITIONAL_LEN + 1] = JMP_R11_LEN as u8;
        write_jmp_r11(je_target, &mut buf[UNCONDITIONAL_LEN + 2..UNCONDITIONAL_LEN + 2 + JMP_R11_LEN]);
        let fallthrough_off = UNCONDITIONAL_LEN + 2 + JMP_R11_LEN;
        write_jmp_r11(addr + REPLAY_LEN, &mut buf[fallthrough_off..fallthrough_off + JMP_R11_LEN]);
        TRAMPOLINE.store(tramp, std::sync::atomic::Ordering::SeqCst);
        let mut patch = [0u8; PATCH_LEN];
        write_jmp_rax(lua_resume_hook as *const () as usize, &mut patch);
        if let Err(e) = patch_via_shared_alias(addr, &patch) {
            log!(&format!("lua_resume hook: patch failed at {addr:#x}: {e}, skipping"));
            TRAMPOLINE.store(0, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        log!(&format!("lua_resume hooked at {addr:#x}, trampoline at {tramp:#x}, dumping first 8 resumes"));
    }
}
