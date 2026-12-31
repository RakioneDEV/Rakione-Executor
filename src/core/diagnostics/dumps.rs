// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{USERDATA_CONTROL, USERDATA_OBJECT};
use crate::core::luau::offsets::{CL_IS_C, CL_P, SEC_CTX_CAPS, SEC_CTX_RESOLVER};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::roblox::state::LuaState;
use crate::core::exec::owned::{is_owned, owned_len};
use crate::core::hooks::rearm::{SEC_CTX_OWNER_L_OFF, capprobe_on};
use crate::core::hooks::resume::INJECTING;
use crate::core::logging::{RateLimit, log};
use crate::core::luau::addrs::IMAGE_BASE;
use crate::core::luau::offsets::X_CAPS;
use crate::core::luau::peek::{sig_is_header, sig_rd};
use crate::core::luau::sec_ctx::current_sec_ctx;
use crate::core::luau::stack::{arg_lclosure_ptr, lua_arg_string, lua_index2addr};
use crate::functions::identity::caps::thread_extra;

pub(crate) extern "C" fn rk_capdump(l: usize) -> i32 {
    if !capprobe_on() {
        return 0;
    }
    unsafe {
        let label = lua_arg_string(l, 0).unwrap_or_default();
        let ctx = current_sec_ctx();
        static RL: RateLimit = RateLimit::new();
        if ctx == 0 {
            RL.log(|| format!("capdump {label}: L={l:#x} ctx=null"));
            return 0;
        }
        let id = *(ctx as *const u32);
        let caps = *((ctx + SEC_CTX_CAPS) as *const usize);
        let res = *((ctx + SEC_CTX_RESOLVER) as *const usize);
        let owner = *((ctx + SEC_CTX_OWNER_L_OFF) as *const usize);
        let owned = is_owned(l);
        let owned_n = owned_len();
        let inj = INJECTING.with(|f| f.get());
        RL.log(|| {
            format!(
                "capdump {label}: L={l:#x} ctx={ctx:#x} owner_L={owner:#x} id={id} caps={caps:#x} resolver={res:#x} owned={owned} injecting={inj} owned_n={owned_n}"
            )
        });
    }
    0
}

pub(crate) extern "C" fn rk_protodump(l: usize) -> i32 {
    unsafe {
        let c = arg_lclosure_ptr(l, 1);
        if c == 0 {
            log!("protodump: arg1 is not a Lua closure");
            return 0;
        }
        let proto = *((c + CL_P) as *const usize);
        if proto == 0 {
            log!("protodump: proto=0");
            return 0;
        }
        let mut qs = String::new();
        for i in 0..22usize {
            qs.push_str(&format!("+{}={:#x}  ", i * 8, *((proto + i * 8) as *const usize)));
        }
        log!(&format!("protodump: proto={proto:#x}\n  qwords: {qs}"));
        let mut ds = String::new();
        for i in 0..44usize {
            ds.push_str(&format!("+{}={} ", i * 4, *((proto + i * 4) as *const u32)));
        }
        log!(&format!("  dwords: {ds}"));
        let heap = |p: usize| p >= 0x7f00_0000_0000 && p < 0x8000_0000_0000;
        for off in (0..176usize).step_by(8) {
            let p = *((proto + off) as *const usize);
            if !heap(p) {
                continue;
            }
            let mut desc = String::new();
            for j in 0..3usize {
                let e = p + j * 16;
                let tag = *((e + 12) as *const u32);
                if tag == 5 {
                    let ts = *(e as *const usize);
                    if heap(ts) {
                        let len = (*((ts + TSTRING_LEN) as *const u32) as usize).min(16);
                        let s = String::from_utf8_lossy(std::slice::from_raw_parts(
                            (ts + TSTRING_DATA) as *const u8,
                            len,
                        ));
                        desc.push_str(&format!("[{j}]str=\"{s}\" "));
                        continue;
                    }
                }
                desc.push_str(&format!("[{j}]tag={tag} "));
            }
            log!(&format!("  scan +{off} -> {p:#x}: {desc}"));
        }
    }
    0
}

pub(crate) extern "C" fn rk_udump(l: usize) -> i32 {
    unsafe {
        let a = lua_index2addr(l, 1);
        if a == 0 {
            log!("udump: no arg");
            return 0;
        }
        let tt = *((a + 12) as *const u32);
        let u = *(a as *const usize);
        log!(&format!("udump: tv={a:#x} tt={tt} ({}) val={u:#x}", tag_name(tt)));
        if u > 0x10000 && tt == 8 {
            let mut s = String::new();
            for i in 0..12usize {
                s.push_str(&format!("{:#018x} ", *((u + i * 8) as *const usize)));
            }
            log!(&format!("udump: udata[0..0x60]= {s}"));
            log!(&format!("udump: assumed hdr tag={} len={} mt={:#x}", *((u + CL_IS_C) as *const u8), *((u + 4) as *const i32), *((u + 8) as *const usize)));
            let inst = *((u + USERDATA_OBJECT) as *const usize);
            if inst > 0x10000 {
                let mut s2 = String::new();
                for i in 0..4usize {
                    s2.push_str(&format!("{:#018x} ", *((inst + i * 8) as *const usize)));
                }
                log!(&format!("udump: *(u+0x10)={inst:#x} -> {s2}"));
            }
            if let Some(ctrl) = sig_rd(u + USERDATA_CONTROL).filter(|&c| c > 0x10000) {
                let mut s3 = String::new();
                for i in 0..4usize {
                    match sig_rd(ctrl + i * 8) {
                        Some(w) => s3.push_str(&format!("{w:#018x} ")),
                        None => s3.push_str("<unreadable> "),
                    }
                }
                log!(&format!("udump: ctrl={ctrl:#x} [0..0x20]= {s3}"));
                if let Some(vt) = sig_rd(ctrl) {
                    log!(&format!("udump: ctrl vtable={vt:#x} (count candidates: ctrl+8 as u64/u32 pair)"));
                }
            }
        }
    }
    0
}

pub(crate) extern "C" fn rk_sigdump(l: usize) -> i32 {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| crate::core::logging::dev_var("RAKIONE_SIGPROBE").as_deref() == Some("1")) {
        return 0;
    }
    unsafe {
        let a = lua_index2addr(l, 1);
        let base = IMAGE_BASE.load(std::sync::atomic::Ordering::Relaxed);
        if a == 0 || base == 0 {
            log!("sigdump: no arg or image base unresolved");
            return 0;
        }
        let tt = *((a + 12) as *const u32);
        let u = *(a as *const usize);
        log!(&format!("sigdump: tv={a:#x} tt={tt} ({}) val={u:#x}", tag_name(tt)));
        if tt != 8 || u < 0x10000 {
            return 0;
        }
        let mut hits = 0;
        for i in 0..14usize {
            let Some(p1) = sig_rd(u + i * 8) else { continue };
            log!(&format!("sigdump: u[{:#x}]={p1:#x}", i * 8));
            if sig_is_header(p1, base) {
                log!(&format!("sigdump: HEADER at u+{:#x}", i * 8));
                hits += 1;
            }
            if p1 < 0x10000 {
                continue;
            }
            for j in 0..16usize {
                let Some(p2) = sig_rd(p1 + j * 8) else { continue };
                if sig_is_header(p2, base) {
                    log!(&format!("sigdump: HEADER at *(u+{:#x})+{:#x} = {p2:#x}", i * 8, j * 8));
                    hits += 1;
                }
            }
        }
        log!(&format!("sigdump: {hits} header hit(s)"));
    }
    0
}

pub(crate) extern "C" fn rk_iddump(l: usize) -> i32 {
    unsafe {
        let ctx = current_sec_ctx();
        if ctx != 0 {
            let identity = *(ctx as *const u32);
            let caps = *((ctx + SEC_CTX_CAPS) as *const usize);
            let resolver = *((ctx + SEC_CTX_RESOLVER) as *const usize);
            log!(&format!(
                "iddump: ctx={ctx:#x} identity={identity} caps={caps:#x} resolver={resolver:#x}"
            ));
        } else {
            log!("iddump: no security context");
        }
        let tc = thread_extra(l).unwrap_or(0);
        let tc_caps = if tc != 0 { *((tc + X_CAPS) as *const usize) } else { 0 };
        log!(&format!("iddump: L={l:#x} TC={tc:#x} TC_caps={tc_caps:#x}"));
    }
    0
}

pub(crate) fn tag_name(tt: u32) -> &'static str {
    const NAMES: [&str; 13] = [
        "nil", "boolean", "lightuserdata", "number", "vector", "string", "table",
        "function", "userdata", "thread", "buffer", "class", "object",
    ];
    NAMES.get(tt as usize).copied().unwrap_or("?")
}

pub(crate) fn dump_state(l: usize) {
    let st = unsafe { &*(l as *const LuaState) };
    let (marked, status, next) = (st.marked, st.status, st.gclist as usize);
    let (global, base, top) = (st.global as usize, st.base as usize, st.top as usize);
    let (ci, base_ci) = (st.ci as usize, st.base_ci as usize);
    log!(&format!("lua_resume: L={l:#x} marked={marked:x} status={status:x} gclist={next:#x}"));
    log!(&format!("  global={global:#x} base={base:#x} ci={ci:#x} base_ci={base_ci:#x} top={top:#x}"));
    if global == 0 || top == 0 || base == 0 || top < base || (top - base) % 16 != 0 {
        log!("  layout check FAILED: implausible pointers, state.rs offsets need revision");
        return;
    }
    log!("  layout check ok");
    for i in 1..=8usize.min((top - base) / 16) {
        let tv = top.wrapping_sub(16 * i);
        let (raw, tt) = unsafe { (*(tv as *const [usize; 2]), *(tv as *const u32).add(3)) };
        log!(&format!(
            "  stack[-{i}] tag={tt} ({}) raw={:#x} {:#x}",
            tag_name(tt),
            raw[0],
            raw[1]
        ));
    }
}
