// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::exec::blob::grant_proto_caps;
use crate::core::exec::stop::loadstring_caps;
use crate::core::logging::log;
use crate::core::luau::addrs::LUAU_LOAD_ADDR;
use crate::core::luau::stack::{
    lua_arg_bytes, lua_arg_string, lua_push_nil, lua_push_string, read_error_string, top_slot,
};
use crate::core::luau::offsets::TT_STRING;
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::LuauLoadFn;
use crate::core::luau::vm;
use crate::functions::compat::{bad_argument, chunk_id, hook_chunk, number_arg, strict};

pub(crate) extern "C" fn rk_loadstring(l: usize) -> i32 {
    let number = unsafe { number_arg(l) };
    if number.is_none() && unsafe { vm::type_tag(l, 1) } != Some(TT_STRING) {
        return unsafe { lua_raise(l, &bad_argument(l, "loadstring", "string")) };
    }
    let mut src = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    if let Some(n) = number.filter(|_| strict()) {
        src = n.to_string().into_bytes();
    }
    let chunk_name = unsafe { lua_arg_string(l, 1) }
        .map(|n| n.trim_start_matches(['=', '@']).to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "loadstring".to_string());
    let chunk_name = if strict() {
        chunk_id(&unsafe { lua_arg_string(l, 1) }.filter(|n| !n.is_empty()).unwrap_or_else(|| "=loadstring".to_string()))
    } else {
        chunk_name
    };
    log!(&format!("loadstring: {} bytes source", src.len()));
    match crate::core::luau::compiler::compile_bytes(&src) {
        Ok(blob) => {
            log!(&format!("loadstring: compiled -> {} bytes (version byte {})", blob.len(), blob.first().copied().unwrap_or(0)));
            let load = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
            if load == 0 {
                unsafe {
                    lua_push_nil(l);
                    lua_push_string(l, b"loadstring: luau_load unavailable");
                }
                return 2;
            }
            let f: LuauLoadFn = unsafe { std::mem::transmute(load) };
            let name = unsafe { lua_arg_bytes(l, 1) }
                .filter(|n| !n.is_empty() && n != hook_chunk().to_bytes())
                .and_then(|n| std::ffi::CString::new(n).ok());
            let name = name.unwrap_or_else(|| c"=loadstring".into());
            let r = unsafe { f(l, name.as_ptr().cast(), blob.as_ptr(), blob.len(), 0) };
            log!(&format!("loadstring: luau_load returned {r}"));
            if r == 0 {
                unsafe { grant_proto_caps(l, loadstring_caps()) };
                1
            } else {
                let msg = unsafe { read_error_string(l) }.unwrap_or_else(|| "loadstring error".into());
                log!(&format!("loadstring: load error: {msg}"));
                unsafe {
                    let top = *top_slot(l);
                    *top_slot(l) = top - 16;
                    lua_push_nil(l);
                    lua_push_string(l, msg.as_bytes());
                }
                2
            }
        }
        Err(e) => {
            log!(&format!("loadstring: compile error: {e}"));
            let msg = match e.strip_prefix(':') {
                Some(rest) => format!("{chunk_name}:{rest}"),
                None => format!("{chunk_name}: {e}"),
            };
            unsafe {
                lua_push_nil(l);
                lua_push_string(l, msg.as_bytes());
            }
            2
        }
    }
}
