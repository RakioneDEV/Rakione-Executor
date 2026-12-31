// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P};
use crate::core::diagnostics::dumps::tag_name;
use crate::core::luau::addrs::LUA_GETMETATABLE_ADDR;
use crate::core::luau::offsets::{C_DEBUGNAME, C_FUNCTION, P_DEBUGNAME, TT_STRING, TT_TABLE};
use crate::core::luau::stack::{table_ptr, top_slot};
use crate::core::luau::types::GetMetatableFn;
use crate::core::luau::values::{raw_field, tstring_bytes};
use crate::core::luau::vm;
use crate::functions::closures::forward::forward_entry;

pub(crate) fn strict() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::core::logging::dev_var("RAKIONE_STRICT").is_none_or(|v| v != "0"))
}

pub(crate) unsafe fn bad_argument(l: usize, function: &str, expected: &str) -> String {
    match vm::type_tag(l, 1) {
        None => format!("missing argument #1 to '{function}' ({expected} expected)"),
        Some(tt) => format!("invalid argument #1 to '{function}' ({expected} expected, got {})", type_label(l, tt)),
    }
}

pub(crate) unsafe fn type_label(l: usize, tt: u32) -> String {
    let gm = LUA_GETMETATABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if gm != 0 && tt != TT_TABLE {
        let gm: GetMetatableFn = std::mem::transmute(gm);
        if gm(l, 1) {
            let name = raw_field(table_ptr(l, -1), b"__type").filter(|v| v.tt == TT_STRING);
            *top_slot(l) -= 16;
            if let Some(name) = name {
                return String::from_utf8_lossy(tstring_bytes(name.value)).into_owned();
            }
        }
    }
    tag_name(tt).into()
}

pub(crate) unsafe fn number_arg(l: usize) -> Option<f64> {
    vm::arg_f64(l, 1).filter(|_| vm::type_tag(l, 1) == Some(3))
}

pub(crate) fn chunk_id(name: &str) -> String {
    match name.strip_prefix(['=', '@']) {
        Some(rest) => rest.to_string(),
        None => format!("[string \"{}\"]", name.lines().next().unwrap_or_default()),
    }
}

pub(crate) fn random_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let letters = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let random = || std::collections::hash_map::RandomState::new().build_hasher().finish() as usize;
    (0..20).map(|_| char::from(letters[random() % letters.len()])).collect()
}

pub(crate) fn exec_chunk() -> &'static std::ffi::CStr {
    static NAME: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
    NAME.get_or_init(|| std::ffi::CString::new(format!("={}", random_name())).unwrap_or_default())
}

pub(crate) fn hook_chunk() -> &'static std::ffi::CStr {
    static NAME: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
    NAME.get_or_init(|| std::ffi::CString::new(format!("={}", random_name())).unwrap_or_default())
}

pub(crate) fn elevate_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(random_name)
}

pub(crate) unsafe fn debugname_field(c: usize) -> usize {
    if *((c + CL_IS_C) as *const u8) != 0 { c + C_DEBUGNAME } else { *((c + CL_P) as *const usize) + P_DEBUGNAME }
}

pub(crate) unsafe fn is_wrapper(c: usize) -> bool {
    *((c + CL_IS_C) as *const u8) != 0
        && forward_entry(false).is_some_and(|(f, _)| f == *((c + C_FUNCTION) as *const usize))
}
