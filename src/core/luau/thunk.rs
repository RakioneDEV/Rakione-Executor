// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{TSTRING_LEN};
use crate::core::logging::log;
use crate::core::logging::session::debugging;
use crate::core::luau::addrs::LUA_ERROR_ADDR;
use crate::core::luau::offsets::{TT_FUNCTION, TT_STRING, TT_TABLE, TT_USERDATA, T_SIZEARRAY};
use crate::core::luau::stack::{lua_push_string, top_slot};
use crate::core::luau::values::read_value;
use crate::core::luau::vm;

const RAISE: i32 = i32::MIN;

unsafe extern "C" {
    pub(crate) fn rakione_thunk_for(target: usize) -> usize;
    fn rakione_set_raise_fn(lua_error_fn: usize);
}

pub(crate) fn thunk(f: extern "C" fn(usize) -> i32) -> usize {
    let host = crate::core::logging::trace::Host { describe: describe_results, log: crate::core::logging::write_log };
    let f = if debugging() { crate::core::logging::trace::wrap(f, host) } else { f };
    let t = unsafe { rakione_thunk_for(f as usize) };
    if t == 0 { f as usize } else { t }
}

pub(crate) fn trace_name(library: &str, name: &[u8], f: extern "C" fn(usize) -> i32) {
    if debugging() {
        crate::core::logging::trace::name(f, &format!("{library}{}", String::from_utf8_lossy(name).trim_end_matches('\0')));
    }
}

pub(crate) unsafe fn set_function(l: usize, idx: i32, library: &str, name: &'static [u8], f: vm::CFunction) {
    trace_name(library, name, f);
    let Ok(name) = std::ffi::CStr::from_bytes_with_nul(name) else {
        log!(&format!("exec: {library}{name:?} is not NUL-terminated, skipped"));
        return;
    };
    if vm::push_cclosure(l, f, name) {
        vm::set_field(l, idx, name);
    }
}

fn describe_results(l: usize, n: i32) -> String {
    match n {
        RAISE => return "error".into(),
        i32::MIN..0 => return "yields".into(),
        0 => return "nothing".into(),
        _ => {}
    }
    let describe = |i: usize| -> String { unsafe {
        let value = read_value(*top_slot(l) - 16 * i);
        match value.tt {
            0 => "nil".into(),
            1 => format!("{}", value.value as u32 != 0),
            3 => format!("{}", f64::from_bits(value.value as u64)),
            TT_STRING => format!("string of {} bytes", *((value.value + TSTRING_LEN) as *const u32)),
            TT_TABLE => format!("table with {} array slots", *((value.value + T_SIZEARRAY) as *const i32)),
            TT_FUNCTION => "function".into(),
            TT_USERDATA => "userdata".into(),
            tt => format!("value of type {tt}"),
        }
    } };
    let shown: Vec<String> = (1..=n as usize).rev().take(4).map(describe).collect();
    let more = if n > 4 { format!(" and {} more", n - 4) } else { String::new() };
    shown.join(", ") + &more
}

#[must_use]
pub(crate) unsafe fn lua_raise_top() -> i32 {
    let f = LUA_ERROR_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        return 0;
    }
    rakione_set_raise_fn(f);
    RAISE
}

#[must_use]
pub(crate) unsafe fn lua_raise(l: usize, msg: &str) -> i32 {
    lua_push_string(l, msg.as_bytes());
    lua_raise_top()
}
