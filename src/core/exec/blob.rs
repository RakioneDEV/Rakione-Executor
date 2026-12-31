// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P};
use crate::core::diagnostics::dumps::tag_name;
use crate::core::exec::owned::own_thread;
use crate::core::exec::stop;
use crate::core::logging::session::debug;
use crate::core::logging::{RateLimit, log, tell};
use crate::core::luau::addrs::{LUAU_LOAD_ADDR, LUA_NEWTHREAD_ADDR, LUA_RESUME_REAL_ADDR};
use crate::core::luau::offsets::{L_GLOBAL, TT_FUNCTION, TT_PROTO, TT_STRING};
use crate::core::luau::sec_ctx::current_sec_ctx;
use crate::core::luau::stack::{base_slot, read_error_string, top_slot};
use crate::core::luau::types::LuauLoadFn;
use crate::core::luau::values::{read_value, tstring_bytes};
use crate::functions::compat::exec_chunk;
use crate::functions::environment::{enter_script_globals, restore_globals, use_prelude_globals};
use crate::functions::identity::api::START_IDENTITY;
use crate::functions::misc::gate::WRONG_DM;

pub(crate) static FULL_PROTO_CAPS: u64 = u64::MAX;

pub(crate) unsafe fn grant_proto_caps(l: usize, caps: &'static u64) {
    let tv = read_value(*top_slot(l) - 16);
    if tv.tt != TT_FUNCTION || *((tv.value + CL_IS_C) as *const u8) != 0 {
        return;
    }
    let mut pending = vec![*((tv.value + CL_P) as *const *mut crate::core::roblox::state::Proto)];
    while let Some(proto) = pending.pop() {
        if proto.is_null() || u32::from((*proto).tt) != TT_PROTO {
            continue;
        }
        (*proto).userdata = caps;
        for i in 0..(*proto).sizep.max(0) as usize {
            pending.push(*(*proto).p.add(i));
        }
    }
}

pub(crate) unsafe fn exec_blob(l: usize, prelude: &[u8], script: Option<&[u8]>, report: &mut String) -> bool {
    exec_on(l, None, prelude, script, &mut |_| 0, report)
}

pub(crate) unsafe fn exec_on(
    l: usize,
    parent: Option<usize>,
    prelude: &[u8],
    script: Option<&[u8]>,
    prepare: &mut dyn FnMut(usize) -> i32,
    report: &mut String,
) -> bool {
    let load_addr = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let newthread_addr = LUA_NEWTHREAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if load_addr == 0 || newthread_addr == 0 {
        log!("exec: primitives not resolved, dropping pending script");
        return false;
    }
    let global_state = *((l + L_GLOBAL) as *const usize);
    let main_l = parent.unwrap_or(global_state - 0x90);
    crate::core::luau::values::thread_barrier(main_l);
    let top_before = *top_slot(main_l);
    let new: usize = std::mem::transmute::<usize, unsafe extern "C" fn(usize) -> usize>(newthread_addr)(main_l);
    own_thread(new);
    crate::core::diagnostics::probe::cap_chain("main_l", main_l);
    crate::core::diagnostics::probe::cap_chain("executor", new);
    debug(|| format!("exec: lua_newthread(main_l={main_l:#x}) = {new:#x}"));
    enter_script_globals(new);
    {
        let fresh_top = *top_slot(new);
        let fresh_base = *base_slot(new);
        let ftv = fresh_top.wrapping_sub(16);
        let (fraw, ftag) = if fresh_top > fresh_base {
            (*(ftv as *const [usize; 2]), *(ftv as *const u32).add(3))
        } else {
            ([0, 0], 0)
        };
        debug(|| format!(
            "exec: fresh-thread top={fresh_top:#x} base={fresh_base:#x} top_tag={ftag} top_raw={:#x} {:#x}",
            fraw[0], fraw[1]
        ));
    }
    WRONG_DM.store(false, std::sync::atomic::Ordering::Relaxed);
    START_IDENTITY.store(u32::MAX, std::sync::atomic::Ordering::Relaxed);
    let own = use_prelude_globals(new);
    let ran = run_chunk(new, load_addr, prelude, own, &FULL_PROTO_CAPS, &mut |_| 0).is_ok();
    if ran && !WRONG_DM.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(script) = script {
            *top_slot(new) = *base_slot(new);
            *report = match run_chunk(new, load_addr, script, None, stop::script_caps(), prepare) {
                Ok(None) => "running\n".into(),
                Ok(Some(values)) => format!("ok\n{values}"),
                Err(e) => format!("error\n{e}"),
            };
        }
    }
    *top_slot(main_l) = top_before;
    let wrong_vm = WRONG_DM.swap(false, std::sync::atomic::Ordering::Relaxed);
    if wrong_vm {
        static RL: RateLimit = RateLimit::new();
        RL.log(|| "exec: not the game DataModel; re-queuing script for the game VM".to_string());
        crate::core::exec::ran(false);
    }
    wrong_vm
}

unsafe fn run_chunk(
    new: usize,
    load_addr: usize,
    blob: &[u8],
    own: Option<usize>,
    caps: &'static u64,
    prepare: &mut dyn FnMut(usize) -> i32,
) -> Result<Option<String>, String> {
    let ret: i32 = std::mem::transmute::<usize, LuauLoadFn>(load_addr)(new, exec_chunk().as_ptr().cast(), blob.as_ptr(), blob.len(), 0);
    if let Some(own) = own {
        restore_globals(new, own);
    }
    debug(|| format!("exec: luau_load returned {ret}"));
    if ret == 0 {
        grant_proto_caps(new, caps);
    }
    {
        let pre_top = *top_slot(new);
        let pre_base = *base_slot(new);
        let ptv = pre_top.wrapping_sub(16);
        let (praw, ptag) = if pre_top > pre_base {
            (*(ptv as *const [usize; 2]), *(ptv as *const u32).add(3))
        } else {
            ([0, 0], 0)
        };
        debug(|| format!(
            "exec: pre-resume new_top={pre_top:#x} new_base={pre_base:#x} top_tag={ptag} top_raw={:#x} {:#x}",
            praw[0], praw[1]
        ));
    }
    if ret != 0 {
        let msg = read_error_string(new).unwrap_or_else(|| "<could not read error string>".into());
        tell(&format!("exec: load failed: {msg}"));
        return Err(msg);
    }
    let resume_real = LUA_RESUME_REAL_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if resume_real == 0 {
        log!("exec: lua_resume_real not resolved, cannot resume");
        return Err("lua_resume_real not resolved".into());
    }
    let nargs = prepare(new);
    let ctx = current_sec_ctx() as *mut usize;
    let saved_ctx = (!ctx.is_null()).then(|| [0, 1, 2, 3, 5, 6].map(|i| (i, *ctx.add(i))));
    let status: i32 = std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize, i32) -> i32>(resume_real)(new, 0, nargs);
    for (i, word) in saved_ctx.into_iter().flatten() {
        *ctx.add(i) = word;
    }
    let new_top = *top_slot(new);
    let new_base = *base_slot(new);
    let tv = new_top.wrapping_sub(16);
    let (raw, tag) = if new_top > new_base { (*(tv as *const [usize; 2]), *(tv as *const u32).add(3)) } else { ([0, 0], 0) };
    debug(|| format!(
        "exec: post-resume new_top={new_top:#x} new_base={new_base:#x} top_tag={tag} top_raw={:#x} {:#x}",
        raw[0], raw[1]
    ));
    let new_status_byte = *(new as *const u8).add(3);
    let error_msg = if status != 0 {
        read_error_string(new)
    } else {
        None
    };
    debug(|| format!("exec: lua_resume status {status} new_status_byte={new_status_byte}"));
    if let Some(msg) = &error_msg {
        tell(&format!("ERROR exec: resume error: {msg}"));
    }
    match status {
        0 => Ok(Some(returned(new))),
        1 => Ok(None),
        _ => Err(error_msg.unwrap_or_else(|| format!("status {status}"))),
    }
}

unsafe fn returned(l: usize) -> String {
    let (base, top) = (*base_slot(l), *top_slot(l));
    let mut values: Vec<String> = (base..top)
        .step_by(16)
        .take(20)
        .map(|slot| {
            let v = read_value(slot);
            match v.tt {
                TT_STRING => String::from_utf8_lossy(tstring_bytes(v.value)).chars().take(2000).collect(),
                1 => (*(slot as *const u32) != 0).to_string(),
                3 => f64::from_bits(v.value as u64).to_string(),
                tt => tag_name(tt).to_string(),
            }
        })
        .collect();
    if (top - base) / 16 > values.len() {
        values.push("...".into());
    }
    values.join("\t")
}
