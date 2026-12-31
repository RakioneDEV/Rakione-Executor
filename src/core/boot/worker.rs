// SPDX-License-Identifier: AGPL-3.0-or-later
use std::{thread, time::{Duration, Instant}};
use crate::core::boot::image::{is_supported, locate_libroblox, log_build_identity};
use crate::core::boot::resolve::{resolve_all, resolve_one};
use crate::core::hooks::cap_reads::install_cap_read_hooks;
use crate::core::hooks::patches::neuter_bytecode_verify;
use crate::core::hooks::rearm::install_rearm_hooks;
use crate::core::hooks::resume::install_resume_hook;
use crate::core::logging::{log, tell};
use crate::core::luau::addrs::{
    IMAGE_BASE, INDEX2ADDR_ADDR, INSTANCE_PUSH_ADDR, LIB_END, LIB_START, LUAC_BARRIERF_ADDR,
    LUAF_CLONEPROTO_ADDR, LUAF_LOADPROTO_ADDR, LUAF_NEWLCLOSURE_ADDR, LUAU_LOAD_ADDR,
    LUA_CREATETABLE_ADDR, LUA_ERROR_ADDR, LUA_GETFIELD_ADDR, LUA_GETMETATABLE_ADDR,
    LUA_NEWTHREAD_ADDR, LUA_NEWUSERDATATAGGED_ADDR, LUA_PCALL_ADDR, LUA_PUSHCCLOSURE_ADDR,
    LUA_PUSHLSTRING_ADDR, LUA_RAWSETFIELD_ADDR, LUA_RAWSETI_ADDR, LUA_RESUME_REAL_ADDR,
    LUA_SETMETATABLE_ADDR, LUA_SETREADONLY_ADDR, LUA_SETTOP_ADDR, LUA_TO_VALUE_ADDR,
    PUSH_INSTANCE_ADDR, RAISE_EVENT_ADDR, SEC_CTX_GET_ADDR, SHARED_STRING_RELEASE_ADDR,
    SIGNAL_DISCONNECT_ADDR, STRING_FREE_ADDR, FFLAG_GET_ADDR, FFLAG_SET_ADDR, FFLAG_GET_BOOL_ADDR, VM_FOR_ACTOR_ADDR, RAKPEER_SEND_ADDR, WAIT_SLOT_EXECUTE_ADDR, GC_STEPMUL_SITE_ADDR, GC_BUDGET_SITE_ADDR, ZSTD_DECOMPRESS_ADDR,
};
use crate::core::luau::sec_ctx::{SEC_CTX_DESCRIPTOR_ADDR, find_sec_ctx_descriptor};
use crate::functions::misc::info::rk_checkcaller;
use crate::functions::security::member_block::install_member_call_block;

pub(super) fn worker(base: usize) {
    log_build_identity();
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if Instant::now() >= deadline {
            tell("ERROR Roblox was not found in this process, giving up");
            return;
        }
        let Some(mut img) = locate_libroblox(base) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        if !is_supported(&img) {
            crate::core::ipc::ipc::start(false);
            return;
        }
        resolve_all(&mut img);
        if resolve_one(&img, &crate::core::roblox::sigs::LUA_RESUME).is_ok() {
            if let Ok(a) = resolve_one(&img, &crate::core::roblox::sigs::LUAU_LOAD) {
                LUAU_LOAD_ADDR.store(a, std::sync::atomic::Ordering::Relaxed);
            } else {
                log!("worker: luau_load failed to resolve, script execution disabled");
            }
            if let Ok(a) = resolve_one(&img, &crate::core::roblox::sigs::LUA_NEWTHREAD) {
                LUA_NEWTHREAD_ADDR.store(a, std::sync::atomic::Ordering::Relaxed);
            } else {
                log!("worker: lua_newthread failed to resolve, script execution disabled");
            }
            if let Ok(a) = resolve_one(&img, &crate::core::roblox::sigs::LUA_RESUME_REAL) {
                LUA_RESUME_REAL_ADDR.store(a, std::sync::atomic::Ordering::Relaxed);
            } else {
                log!("worker: lua_resume_real failed to resolve, script execution disabled");
            }
            for (sig, slot) in [
                (&crate::core::roblox::sigs::LUA_PUSHCCLOSURE, &LUA_PUSHCCLOSURE_ADDR),
                (&crate::core::roblox::sigs::LUA_PUSHLSTRING, &LUA_PUSHLSTRING_ADDR),
                (&crate::core::roblox::sigs::LUA_RAWSETFIELD, &LUA_RAWSETFIELD_ADDR),
                (&crate::core::roblox::sigs::LUA_CREATETABLE, &LUA_CREATETABLE_ADDR),
                (&crate::core::roblox::sigs::INDEX2ADDR, &INDEX2ADDR_ADDR),
                (&crate::core::roblox::sigs::LUA_GETFIELD, &LUA_GETFIELD_ADDR),
                (&crate::core::roblox::sigs::LUA_GETMETATABLE, &LUA_GETMETATABLE_ADDR),
                (&crate::core::roblox::sigs::LUA_SETREADONLY, &LUA_SETREADONLY_ADDR),
                (&crate::core::roblox::sigs::SEC_CTX_GET, &SEC_CTX_GET_ADDR),
                (&crate::core::roblox::sigs::LUA_ERROR, &LUA_ERROR_ADDR),
                (&crate::core::roblox::sigs::LUA_RAWSETI, &LUA_RAWSETI_ADDR),
                (&crate::core::roblox::sigs::LUAC_BARRIERF, &LUAC_BARRIERF_ADDR),
                (&crate::core::roblox::sigs::LUAF_NEWLCLOSURE, &LUAF_NEWLCLOSURE_ADDR),
                (&crate::core::roblox::sigs::LUAF_CLONEPROTO, &LUAF_CLONEPROTO_ADDR),
                (&crate::core::roblox::sigs::LUAF_LOADPROTO, &LUAF_LOADPROTO_ADDR),
                (&crate::core::roblox::sigs::LUA_SETTOP, &LUA_SETTOP_ADDR),
                (&crate::core::roblox::sigs::LUA_SETMETATABLE, &LUA_SETMETATABLE_ADDR),
                (&crate::core::roblox::sigs::LUA_PCALL, &LUA_PCALL_ADDR),
                (&crate::core::roblox::sigs::LUA_NEWUSERDATATAGGED, &LUA_NEWUSERDATATAGGED_ADDR),
                (&crate::core::roblox::sigs::INSTANCE_PUSH, &INSTANCE_PUSH_ADDR),
                (&crate::core::roblox::sigs::SIGNAL_DISCONNECT, &SIGNAL_DISCONNECT_ADDR),
                (&crate::core::roblox::sigs::STRING_FREE, &STRING_FREE_ADDR),
                (&crate::core::roblox::sigs::RAKPEER_SEND, &RAKPEER_SEND_ADDR),
                (&crate::core::roblox::sigs::VM_FOR_ACTOR, &VM_FOR_ACTOR_ADDR),
                (&crate::core::roblox::sigs::FFLAG_GET, &FFLAG_GET_ADDR),
                (&crate::core::roblox::sigs::FFLAG_SET, &FFLAG_SET_ADDR),
                (&crate::core::roblox::sigs::FFLAG_GET_BOOL, &FFLAG_GET_BOOL_ADDR),
                (&crate::core::roblox::sigs::GC_STEPMUL_SITE, &GC_STEPMUL_SITE_ADDR),
                (&crate::core::roblox::sigs::GC_BUDGET_SITE, &GC_BUDGET_SITE_ADDR),
                (&crate::core::roblox::sigs::RAISE_EVENT, &RAISE_EVENT_ADDR),
                (&crate::core::roblox::sigs::WAIT_SLOT_EXECUTE, &WAIT_SLOT_EXECUTE_ADDR),
                (&crate::core::roblox::sigs::LUA_TO_VALUE, &LUA_TO_VALUE_ADDR),
                (&crate::core::roblox::sigs::SHARED_STRING_RELEASE, &SHARED_STRING_RELEASE_ADDR),
                (&crate::core::roblox::sigs::ZSTD_DECOMPRESS, &ZSTD_DECOMPRESS_ADDR),
                (&crate::core::roblox::sigs::PUSH_INSTANCE, &PUSH_INSTANCE_ADDR),
            ] {
                match resolve_one(&img, sig) {
                    Ok(a) => slot.store(a, std::sync::atomic::Ordering::Relaxed),
                    Err(_) => log!(&format!("worker: {} failed to resolve, executor API degraded", sig.name)),
                }
            }
            let get = SEC_CTX_GET_ADDR.load(std::sync::atomic::Ordering::Relaxed);
            let descriptor = resolve_one(&img, &crate::core::roblox::sigs::INSTANCE_ACCESS_CHECK).ok().and_then(|a| {
                let code = unsafe { std::slice::from_raw_parts(a as *const u8, 64) };
                find_sec_ctx_descriptor(code, a, get)
            });
            match descriptor {
                Some(a) => SEC_CTX_DESCRIPTOR_ADDR.store(a, std::sync::atomic::Ordering::Relaxed),
                None => log!("worker: security-context descriptor not found, identity/capability API degraded"),
            }
            IMAGE_BASE.store(img.base, std::sync::atomic::Ordering::Relaxed);
            crate::functions::raknet::set_ranges(img.ranges.clone());
            crate::core::diagnostics::probe::spawn(img.base);
            detect_lib_range();
            neuter_bytecode_verify(&img);
            install_resume_hook(&img);
            crate::functions::debug::hidden::install(&img);
            crate::functions::input::install(&img);
            crate::functions::raknet::force_transport();
            install_rearm_hooks(&img);
            install_cap_read_hooks(&img);
            unsafe { install_member_call_block(&img) };
            crate::functions::drawing::gles_overlay::install(img.base);
            crate::core::ipc::ipc::start(true);
            return;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn detect_lib_range() {
    let probe = rk_checkcaller as usize;
    if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
        for line in maps.lines() {
            let mut parts = line.split_whitespace();
            let range = match parts.next() {
                Some(r) => r,
                None => continue,
            };
            let perms = parts.next().unwrap_or("");
            if !perms.contains('x') {
                continue;
            }
            if let Some((s, e)) = range.split_once('-') {
                if let (Ok(start), Ok(end)) =
                    (usize::from_str_radix(s, 16), usize::from_str_radix(e, 16))
                {
                    if start <= probe && probe < end {
                        LIB_START.store(start, std::sync::atomic::Ordering::Relaxed);
                        LIB_END.store(end, std::sync::atomic::Ordering::Relaxed);
                        log!(&format!("lib range: {start:#x}..{end:#x} (probe {probe:#x})"));
                        return;
                    }
                }
            }
        }
    }
}
