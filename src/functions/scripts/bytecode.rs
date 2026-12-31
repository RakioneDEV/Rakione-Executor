// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{BYTECODE_BODY, BYTECODE_IS_VIEW, BYTECODE_LONG_DATA, BYTECODE_LONG_LENGTH, BYTECODE_SHORT_DATA, BYTECODE_STRING, CL_ENV, MODULE_EMBEDDED_BYTECODE, SCRIPT_EMBEDDED_BYTECODE, SCRIPT_REMOTE_BYTECODE, SCRIPT_REMOTE_KIND, SCRIPT_SOURCE_KIND, SCRIPT_SOURCE_LENGTH, SCRIPT_SOURCE_TEXT, VIEW_DATA, VIEW_LENGTH};
use crate::core::exec::blob::{FULL_PROTO_CAPS, grant_proto_caps};
use crate::core::logging::log;
use crate::core::luau::addrs::{LUAU_LOAD_ADDR, ZSTD_DECOMPRESS_ADDR};
use crate::core::luau::offsets::{TT_FUNCTION, TT_TABLE};
use crate::core::luau::peek::{read_bytes, sig_rd};
use crate::core::luau::stack::{
    lua_arg_bool, lua_arg_string, lua_arg_u32, lua_push_nil, lua_push_string, table_ptr, top_slot,
};
use crate::core::luau::thunk::{lua_raise, lua_raise_top};
use crate::core::luau::types::LuauLoadFn;
use crate::core::luau::values::{RawValue, gc_barrier, lua_push_raw, read_value};
use crate::functions::crypt::api::hash_hex;
use crate::functions::instances::lookup::arg_instance;

fn stored_bytecode(object: usize, is_module: bool) -> Option<Vec<u8>> {
    let embedded = match sig_rd(object + SCRIPT_SOURCE_KIND)? & 0xf {
        2 => true,
        0 => {
            let head = sig_rd(object + SCRIPT_SOURCE_TEXT)? & 0xff;
            if head & 1 != 0 { sig_rd(object + SCRIPT_SOURCE_LENGTH)? == 0 } else { head == 0 }
        }
        _ => false,
    };
    let pair = if embedded {
        object + if is_module { MODULE_EMBEDDED_BYTECODE } else { SCRIPT_EMBEDDED_BYTECODE }
    } else if sig_rd(object + SCRIPT_REMOTE_KIND)? as u32 == 1 {
        object + SCRIPT_REMOTE_BYTECODE
    } else {
        return None;
    };
    let s = sig_rd(pair + BYTECODE_STRING)?;
    let (data, len) = if sig_rd(s + BYTECODE_IS_VIEW)? as u32 != 0 {
        let view = sig_rd(s + BYTECODE_BODY)?;
        (sig_rd(view + VIEW_DATA)?, sig_rd(view + VIEW_LENGTH)?)
    } else {
        let head = sig_rd(s + BYTECODE_BODY)? & 0xff;
        if head & 1 != 0 {
            (sig_rd(s + BYTECODE_LONG_DATA)?, sig_rd(s + BYTECODE_LONG_LENGTH)?)
        } else {
            (s + BYTECODE_SHORT_DATA, head >> 1)
        }
    };
    if len == 0 {
        return None;
    }
    if len > 64 << 20 {
        log!(&format!("script bytecode: implausible length {len:#x}, ignored"));
        return None;
    }
    read_bytes(data, len)
}

fn decode_bytecode(stored: &[u8]) -> Result<Vec<u8>, String> {
    const PLAIN: [u8; 8] = 0xe009_325b_4a10_7a52_u64.to_le_bytes();
    if stored.len() <= 8 {
        return Err("too short".into());
    }
    if stored[..8] == PLAIN {
        return Ok(stored[8..].to_vec());
    }
    let step = |i: usize| (i as u8).wrapping_mul(41);
    let mut key = [0u8; 4];
    for i in 0..4 {
        key[i] = (stored[i] ^ b"RSB1"[i]).wrapping_sub(step(i));
    }
    let data: Vec<u8> = stored
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ key[i & 3].wrapping_add(step(i)))
        .collect();
    let size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let body = &data[8..];
    if size == 0 {
        return Ok(body.to_vec());
    }
    if size > 256 << 20 || !body.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Err("unknown format".into());
    }
    let f = ZSTD_DECOMPRESS_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if f == 0 {
        return Err("ZSTD_decompress unresolved".into());
    }
    let mut out = vec![0u8; size];
    let n = unsafe {
        let f: unsafe extern "C" fn(*mut u8, usize, *const u8, usize) -> usize = std::mem::transmute(f);
        f(out.as_mut_ptr(), size, body.as_ptr(), body.len())
    };
    if n == size { Ok(out) } else { Err(format!("zstd returned {n:#x}, expected {size:#x}")) }
}

pub(crate) extern "C" fn rk_decompile_start(l: usize) -> i32 {
    unsafe {
        let code = match arg_script_bytecode(l, "decompile") {
            Ok(Some(code)) => code,
            Ok(None) => {
                lua_push_nil(l);
                return 1;
            }
            Err(e) => return e,
        };
        let name = lua_arg_string(l, 2).unwrap_or_default();
        let timeout = std::time::Duration::from_secs(lua_arg_u32(l, 4).unwrap_or(15).clamp(1, 60).into());
        match crate::functions::scripts::decompile::start(code, &name, timeout) {
            Ok(id) => {
                lua_push_raw(l, RawValue { value: f64::from(id).to_bits() as usize, extra: 0, tt: 3 });
                1
            }
            Err(why) => {
                lua_push_nil(l);
                lua_push_string(l, why.as_bytes());
                2
            }
        }
    }
}

pub(crate) extern "C" fn rk_decompile_poll(l: usize) -> i32 {
    unsafe {
        let id = lua_arg_u32(l, 1).unwrap_or(0);
        let wait = std::time::Duration::from_secs(lua_arg_u32(l, 2).unwrap_or(0).min(65).into());
        match crate::functions::scripts::decompile::poll(id, wait) {
            Some(text) => lua_push_string(l, text.as_bytes()),
            None => lua_push_nil(l),
        }
    }
    1
}

unsafe fn arg_script_bytecode(l: usize, what: &str) -> Result<Option<Vec<u8>>, i32> {
    let Some((object, _)) = arg_instance(l, 1) else {
        return Err(lua_raise(l, &format!("{what}: script expected")));
    };
    let Some(stored) = stored_bytecode(object, lua_arg_bool(l, 1)) else {
        return Ok(None);
    };
    match decode_bytecode(&stored) {
        Ok(code) => Ok(Some(code)),
        Err(e) => {
            log!(&format!("{what}: cannot decode {} stored bytes: {e}", stored.len()));
            Err(lua_raise(l, &format!("{what}: cannot decode bytecode: {e}")))
        }
    }
}

pub(crate) extern "C" fn rk_scriptbytecode(l: usize) -> i32 {
    unsafe {
        match arg_script_bytecode(l, "getscriptbytecode") {
            Ok(Some(code)) => lua_push_string(l, &code),
            Ok(None) => lua_push_nil(l),
            Err(r) => return r,
        }
    }
    1
}

pub(crate) extern "C" fn rk_scripthash(l: usize) -> i32 {
    unsafe {
        match arg_script_bytecode(l, "getscripthash") {
            Ok(Some(code)) => match hash_hex(&code, "sha384") {
                Some(h) => lua_push_string(l, h.as_bytes()),
                None => lua_push_nil(l),
            },
            Ok(None) => lua_push_nil(l),
            Err(r) => return r,
        }
    }
    1
}

pub(crate) extern "C" fn rk_scriptclosure(l: usize) -> i32 {
    unsafe {
        let env = table_ptr(l, 4);
        let load = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if env == 0 || load == 0 {
            return lua_raise(l, "getscriptclosure: luau_load unresolved or environment missing");
        }
        let code = match arg_script_bytecode(l, "getscriptclosure") {
            Ok(Some(code)) => code,
            Ok(None) => {
                lua_push_nil(l);
                return 1;
            }
            Err(r) => return r,
        };
        let mut name = lua_arg_string(l, 2).unwrap_or_else(|| "=script".into()).replace('\0', "");
        name.push('\0');
        let load: LuauLoadFn = std::mem::transmute(load);
        let status = load(l, name.as_ptr(), code.as_ptr(), code.len(), 0);
        if status != 0 {
            log!(&format!("getscriptclosure: luau_load returned {status}"));
            return lua_raise_top();
        }
        grant_proto_caps(l, &FULL_PROTO_CAPS);
        let closure = read_value(*top_slot(l) - 16);
        if closure.tt == TT_FUNCTION {
            *((closure.value + CL_ENV) as *mut usize) = env;
            gc_barrier(l, closure.value, RawValue { value: env, extra: 0, tt: TT_TABLE });
        }
    }
    1
}
