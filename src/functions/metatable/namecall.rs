// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, USERDATA_OBJECT};
use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
use crate::core::roblox::state::LuaState;
use crate::core::luau::vm;
use crate::core::logging::log;
use crate::core::luau::addrs::{LUA_GETMETATABLE_ADDR, LUA_PCALL_ADDR, LUA_PUSHCCLOSURE_ADDR};
use crate::core::luau::offsets::{
    CL_NUPS, C_CONT, C_FUNCTION, TT_FUNCTION, TT_USERDATA,
};
use crate::core::luau::peek::sig_rd;
use crate::core::luau::stack::{base_slot, lua_index2addr, lua_push_nil, lua_push_number, table_ptr, top_slot};
use crate::core::luau::types::{GetMetatableFn, PushCClosureFn};
use crate::core::luau::values::{
    RAW_NIL, RawValue, lua_push_raw, raw_field, read_value, thread_barrier, tstring_bytes, write_value,
};
use crate::core::luau::thunk::{lua_raise_top, rakione_thunk_for};
use crate::functions::closures::checks::is_executor_closure;
use crate::functions::metatable::direct::{disable_direct_access, instance_mt_using};
use crate::functions::environment::{registry_get, registry_set};
use crate::functions::identity::caps::is_exec_thread;
use crate::functions::http::api::{YIELDING_HTTPGET, YIELDING_HTTPPOST, rk_httpget, rk_httppost};

extern "C" fn rk_nc_classify(l: usize) -> i32 {
    unsafe {
        let nc = *((l + core::mem::offset_of!(LuaState, namecall)) as *const usize);
        if nc == 0 {
            return 0;
        }
        let len = (*((nc + TSTRING_LEN) as *const u32)) as usize;
        if len > 16 {
            return 0;
        }
        let kind = match std::slice::from_raw_parts((nc + TSTRING_DATA) as *const u8, len) {
            b"HttpGet" | b"HttpGetAsync" => 1,
            b"HttpPost" | b"HttpPostAsync" => 2,
            _ => return 0,
        };
        let base = *base_slot(l);
        let top = *top_slot(l);
        if top < base + 16 {
            return 0;
        }
        let want = want_w0(l);
        let (w, m) = recv_matches(read_value(base), want);
        let n = NC_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n < 12 {
            log!(&format!(
                "namecall_hook: hit vm={:#x} key={} arg1={:#x} word0={w:#x} want={want:#x} match={m}",
                gs_of(l),
                String::from_utf8_lossy(std::slice::from_raw_parts((nc + TSTRING_DATA) as *const u8, len)),
                read_value(base).value
            ));
        }
        if m && caller_is_ours(l) { kind } else { 0 }
    }
}

static GAME_W0: std::sync::RwLock<std::collections::BTreeMap<usize, usize>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

pub(crate) unsafe fn gs_of(l: usize) -> usize {
    unsafe { crate::core::roblox::state::global_of(l as *const LuaState) as usize }
}

unsafe fn want_w0(l: usize) -> usize {
    let g = unsafe { gs_of(l) };
    match GAME_W0.read() {
        Ok(m) => m.get(&g).copied().unwrap_or(0),
        Err(_) => 0,
    }
}

static LOCAL_W0: std::sync::RwLock<std::collections::BTreeMap<usize, usize>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

unsafe fn is_local_player(l: usize, obj: RawValue) -> bool {
    let g = unsafe { gs_of(l) };
    let want = match LOCAL_W0.try_read() {
        Ok(m) => m.get(&g).copied().unwrap_or(0),
        Err(_) => 0,
    };
    if want == 0 || !recv_matches(obj, want).1 {
        return false;
    }
    if crate::functions::http::spoof::still_on() {
        return true;
    }
    if let Ok(mut m) = LOCAL_W0.try_write() {
        m.remove(&g);
    }
    false
}

pub(crate) extern "C" fn rk_spoof_register(l: usize) -> i32 {
    unsafe {
        let g = gs_of(l);
        let on = crate::functions::http::spoof::spoofs(crate::functions::http::spoof::Part::UserId);
        crate::functions::http::spoof::note_enabled(on);
        if !on {
            if let Ok(mut m) = LOCAL_W0.write() {
                m.remove(&g);
            }
            return 0;
        }
        super::direct::disable_index_direct(l);
        crate::functions::http::spoof::refresh_user_id_now();
        let a1 = lua_index2addr(l, 1);
        let ud = if a1 != 0 { read_value(a1) } else { RAW_NIL };
        let w0 = if ud.tt == TT_USERDATA && ud.value != 0 { ud_word0(ud.value) } else { None };
        let Some(w0) = w0 else {
            log!("spoof: register: arg1 is not an Instance userdata");
            return 0;
        };
        let old = match LOCAL_W0.write() {
            Ok(mut m) => m.insert(g, w0),
            Err(_) => return 0,
        };
        if old != Some(w0) {
            log!(&format!("spoof: vm={g:#x} LocalPlayer word0={w0:#x}"));
        }
    }
    0
}

static NC_HITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

static IX_HITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn ud_word0(u: usize) -> Option<usize> {
    let hdr = sig_rd(u)?;
    if (hdr >> 24) & 0xff != 0x3b || (hdr >> 32) & 0xffff_ffff != 0x10 {
        return None;
    }
    sig_rd(u + USERDATA_OBJECT)
}

fn recv_matches(v: RawValue, want: usize) -> (usize, bool) {
    if v.tt != TT_USERDATA || v.value == 0 || want == 0 {
        return (0, false);
    }
    match ud_word0(v.value) {
        Some(w) => (w, w == want),
        None => (0, false),
    }
}

const CARRIER: &std::ffi::CStr = c"__rk_nc_carrier";

extern "C" fn rk_nc_carrier(_: usize) -> i32 {
    0
}

extern "C" fn rk_nc_prepare(l: usize, kind: i32) -> i32 {
    use crate::core::roblox::state::CallInfo;
    unsafe {
        let name = if kind == 2 { YIELDING_HTTPPOST } else { YIELDING_HTTPGET };
        let Some(f) = registry_get(l, name).filter(|f| f.tt == TT_FUNCTION) else { return -kind };
        let Some(carrier) = registry_get(l, CARRIER).filter(|f| f.tt == TT_FUNCTION) else { return -kind };
        thread_barrier(l);
        let base = *base_slot(l);
        let top = *top_slot(l);
        if top <= base {
            return -kind;
        }
        std::ptr::copy((base + 16) as *const u8, (base + 32) as *mut u8, top - base - 16);
        write_value(base + 16, f);
        *top_slot(l) = top + 16;
        let ci = (*(l as *const LuaState)).ci as *const CallInfo;
        write_value((*ci).func as usize, carrier);
        ((top - base) / 16 - 1) as i32
    }
}

extern "C" fn rk_nc_cont(l: usize, status: i32) -> i32 {
    unsafe {
        if status != 0 {
            return lua_raise_top();
        }
        ((*top_slot(l)).wrapping_sub(*base_slot(l)) / 16).saturating_sub(1).min(250) as i32
    }
}

unsafe fn caller_is_ours(l: usize) -> bool {
    use crate::core::roblox::state::CallInfo;
    if is_exec_thread(l) {
        return true;
    }
    let st = l as *const LuaState;
    let ci = (*st).ci as *const CallInfo;
    if ci <= (*st).base_ci as *const CallInfo {
        return false;
    }
    let func = (*ci.sub(1)).func as *const usize;
    !func.is_null() && *func != 0 && is_executor_closure(*func)
}

extern "C" fn rk_nc_handle(l: usize, kind: i32) -> i32 {
    unsafe {
        let base = *base_slot(l);
        let top = *top_slot(l);
        if top > base {
            std::ptr::copy((base + 16) as *const u8, base as *mut u8, top - base - 16);
            *top_slot(l) = top - 16;
        }
    }
    if kind == 2 { rk_httppost(l) } else { rk_httpget(l) }
}

unsafe extern "C" {
    fn rakione_namecall_hook_setup(classify: usize, handle: usize, orig: usize, prepare: usize, pcallk: usize) -> usize;
    pub(super) fn rakione_namecall_hook();
}

static NC_ORIG: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

static IX_ORIG: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn claim_orig(slot: &std::sync::atomic::AtomicUsize, f: usize, tramp: usize, tag: &str) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if f == tramp {
        static SEEN_NC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static SEEN_IX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let seen = if std::ptr::eq(slot, &NC_ORIG) { &SEEN_NC } else { &SEEN_IX };
        if !seen.swap(true, Relaxed) {
            log!(&format!("{tag}: nil: already installed in this VM (further repeats not logged)"));
        }
        return false;
    }
    match slot.compare_exchange(0, f, Relaxed, Relaxed) {
        Err(prev) if prev != f => {
            log!(&format!("{tag}: nil: original f={f:#x} differs from the hooked one {prev:#x}"));
            false
        }
        _ => true,
    }
}

unsafe fn refresh_game_w0(l: usize, w0: usize, tag: &str) {
    let g = unsafe { gs_of(l) };
    if let Ok(m) = GAME_W0.read() {
        if m.get(&g) == Some(&w0) {
            return;
        }
    }
    let old = match GAME_W0.write() {
        Ok(mut m) => m.insert(g, w0),
        Err(_) => return,
    };
    match old {
        None => log!(&format!("{tag}: vm={g:#x} game word0={w0:#x} (new)")),
        Some(o) if o != w0 => log!(&format!("{tag}: vm={g:#x} game word0={w0:#x} (changed from {o:#x})")),
        _ => {}
    }
}

unsafe fn mm_closure_fields(l: usize, field: &[u8], tag: &str) -> Option<(usize, usize, usize)> {
    let gmf = LUA_GETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if gmf == 0 {
        log!(&format!("{tag}: nil: lua_getmetatable not resolved"));
        return None;
    }
    let gm: GetMetatableFn = std::mem::transmute(gmf);
    let a1 = lua_index2addr(l, 1);
    if a1 == 0 {
        log!(&format!("{tag}: nil: no argument 1"));
        return None;
    }
    let a1v = read_value(a1);
    if !gm(l, 1) {
        log!(&format!("{tag}: nil: lua_getmetatable(arg1) false (arg1 tt={})", a1v.tt));
        return None;
    }
    let mt = table_ptr(l, -1);
    let mut out = None;
    if mt == 0 {
        log!(&format!("{tag}: nil: metatable value is not a table"));
    } else if let Some(v) = raw_field(mt, field) {
        let c = v.value;
        if v.tt != TT_FUNCTION {
            log!(&format!("{tag}: nil: mt.{} tt={} (want {TT_FUNCTION})", String::from_utf8_lossy(field), v.tt));
        } else if c == 0 {
            log!(&format!("{tag}: nil: mt.{} closure ptr null", String::from_utf8_lossy(field)));
        } else if *((c + CL_IS_C) as *const u8) == 0 {
            log!(&format!("{tag}: nil: mt.{} is a Lua closure, not C", String::from_utf8_lossy(field)));
        } else {
            let f = *((c + C_FUNCTION) as *const usize);
            let cont = *((c + C_CONT) as *const usize);
            if f == 0 {
                log!(&format!("{tag}: nil: C closure function is null (cont={cont:#x}, nup={})", *((c + CL_NUPS) as *const u8)));
            } else {
                out = Some((f, cont, c));
            }
        }
    } else {
        log!(&format!("{tag}: nil: metatable has no raw {} field", String::from_utf8_lossy(field)));
    }
    vm::pop(l, 1);
    out
}

unsafe fn log_closure_ok(c: usize, f: usize, cont: usize, tag: &str) {
    let mut hex = String::new();
    for i in 0..7usize {
        hex.push_str(&format!(" {:#018x}", unsafe { *((c + 8 * i) as *const u64) }));
    }
    log!(&format!("{tag}: closure@{c:#x} [0..0x38]={hex}"));
    log!(&format!("{tag}: ok f={f:#x} cont={cont:#x} nup={}", unsafe { *((c + CL_NUPS) as *const u8) }));
}

pub(crate) extern "C" fn rk_namecall_hook(l: usize) -> i32 {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        if pcc == 0 {
            log!("namecall_hook: nil: lua_pushcclosurek not resolved");
            lua_push_nil(l);
            return 1;
        }
        let a1 = lua_index2addr(l, 1);
        let ud = if a1 != 0 { read_value(a1) } else { RAW_NIL };
        let w0 = if ud.tt == TT_USERDATA && ud.value != 0 { ud_word0(ud.value) } else { None };
        let Some(w0) = w0 else {
            log!("namecall_hook: nil: could not capture game word0 (arg1 not an Instance userdata)");
            lua_push_nil(l);
            return 1;
        };
        refresh_game_w0(l, w0, "namecall_hook");
        let Some((orig, cont, c)) = mm_closure_fields(l, b"__namecall", "namecall_hook") else {
            lua_push_nil(l);
            return 1;
        };
        if !claim_orig(&NC_ORIG, orig, rakione_namecall_hook as *const () as usize, "namecall_hook") {
            lua_push_nil(l);
            return 1;
        }
        log_closure_ok(c, orig, cont, "namecall_hook");
        let pcallk = LUA_PCALL_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let cont_thunk = rakione_thunk_for(rk_nc_cont as usize);
        let ready = pcallk != 0 && cont_thunk != 0;
        if ready {
            let push: PushCClosureFn = std::mem::transmute(pcc);
            push(l, rk_nc_carrier as *const () as usize, c"HttpGet".as_ptr(), 0, cont_thunk);
            registry_set(l, CARRIER);
        }
        let tramp = rakione_namecall_hook_setup(
            rk_nc_classify as usize,
            rakione_thunk_for(rk_nc_handle as usize),
            orig,
            rk_nc_prepare as usize,
            if ready { pcallk } else { 0 },
        );
        *((c + C_FUNCTION) as *mut usize) = tramp;
        if let Some((mt, event)) = instance_mt_using(l, c) {
            disable_direct_access(l, mt, event);
        }
        lua_push_nil(l);
    }
    1
}

extern "C" fn rk_ix_classify(l: usize) -> i32 {
    unsafe {
        let base = *base_slot(l);
        let top = *top_slot(l);
        if top < base + 32 {
            return 0;
        }
        let key = read_value(base + 16);
        if key.tt != 5 || key.value == 0 {
            return 0;
        }
        let kind = match tstring_bytes(key.value) {
            b"HttpGet" | b"HttpGetAsync" => 1,
            b"HttpPost" | b"HttpPostAsync" => 2,
            b"UserId" => {
                static UID_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                let local = is_local_player(l, read_value(base));
                if local && !UID_SEEN.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    log!("spoof: LocalPlayer.UserId read answered with the fake id");
                }
                return if local { 3 } else { 0 };
            }
            _ => return 0,
        };
        let obj = read_value(base);
        let want = want_w0(l);
        let (w, m) = recv_matches(obj, want);
        if IX_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 12 {
            log!(&format!(
                "index_hook: hit vm={:#x} key={} arg1={:#x} word0={w:#x} want={want:#x} match={m}",
                gs_of(l),
                String::from_utf8_lossy(tstring_bytes(key.value)),
                obj.value
            ));
        }
        if m && caller_is_ours(l) { kind } else { 0 }
    }
}

extern "C" fn rk_ix_handle(l: usize, kind: i32) -> i32 {
    if kind == 3 {
        unsafe { lua_push_number(l, crate::functions::http::spoof::current_user_id() as f64) };
        return 1;
    }
    unsafe {
        let name = if kind == 2 { YIELDING_HTTPPOST } else { YIELDING_HTTPGET };
        if let Some(f) = registry_get(l, name) {
            lua_push_raw(l, f);
            return 1;
        }
        let f: extern "C" fn(usize) -> i32 = if kind == 2 { rk_httppost } else { rk_httpget };
        vm::push_cclosure(l, f, if kind == 2 { c"HttpPost" } else { c"HttpGet" });
    }
    1
}

unsafe extern "C" {
    fn rakione_index_hook_setup(classify: usize, handle: usize, orig: usize) -> usize;
    pub(super) fn rakione_index_hook();
}

pub(crate) extern "C" fn rk_index_hook(l: usize) -> i32 {
    let pcc = LUA_PUSHCCLOSURE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        if pcc == 0 {
            log!("index_hook: nil: lua_pushcclosurek not resolved");
            lua_push_nil(l);
            return 1;
        }
        let a1 = lua_index2addr(l, 1);
        let ud = if a1 != 0 { read_value(a1) } else { RAW_NIL };
        if ud.tt != TT_USERDATA || ud.value == 0 {
            log!(&format!("index_hook: nil: arg1 is not userdata (tt={})", ud.tt));
            lua_push_nil(l);
            return 1;
        }
        let Some(w0) = ud_word0(ud.value) else {
            log!("index_hook: nil: could not capture game word0 (tag/len check failed or unreadable)");
            lua_push_nil(l);
            return 1;
        };
        refresh_game_w0(l, w0, "index_hook");
        let Some((orig, cont, c)) = mm_closure_fields(l, b"__index", "index_hook") else {
            lua_push_nil(l);
            return 1;
        };
        if !claim_orig(&IX_ORIG, orig, rakione_index_hook as *const () as usize, "index_hook") {
            lua_push_nil(l);
            return 1;
        }
        log_closure_ok(c, orig, cont, "index_hook");
        let tramp = rakione_index_hook_setup(rk_ix_classify as usize, rk_ix_handle as usize, orig);
        *((c + C_FUNCTION) as *mut usize) = tramp;
        lua_push_nil(l);
    }
    1
}
