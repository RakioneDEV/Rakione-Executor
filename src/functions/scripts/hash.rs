// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_P};
use crate::core::luau::offsets::{SLOT_CACHE_OPS};
use crate::core::luau::offsets::{
    P_CODE, P_K, P_P, P_SIZECODE, P_SIZEK, P_SIZEP, TT_PROTO, TT_STRING,
};
use crate::core::luau::stack::{arg_lclosure_ptr, lua_push_nil, lua_push_string};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::values::{read_value, tstring_bytes};
use crate::functions::crypt::api::hash_hex;


pub(crate) unsafe fn proto_digest_input(proto: usize, out: &mut Vec<u8>) {
    let mut pending = vec![proto];
    while let Some(proto) = pending.pop() {
        if proto == 0 || u32::from(*((proto + 1) as *const u8)) != TT_PROTO {
            continue;
        }
        let code = *((proto + P_CODE) as *const usize);
        let sizecode = if code == 0 { 0 } else { (*((proto + P_SIZECODE) as *const i32)).max(0) as usize };
        out.extend_from_slice(&(sizecode as u32).to_le_bytes());
        for pc in 0..sizecode {
            let mut insn = *((code + 4 * pc) as *const u32);
            if SLOT_CACHE_OPS.contains(&(insn & 0xff)) {
                insn &= 0x00ff_ffff;
            }
            out.extend_from_slice(&insn.to_le_bytes());
        }
        let k = *((proto + P_K) as *const usize);
        let sizek = if k == 0 { 0 } else { (*((proto + P_SIZEK) as *const i32)).max(0) as usize };
        out.extend_from_slice(&(sizek as u32).to_le_bytes());
        for i in 0..sizek {
            let v = read_value(k + 16 * i);
            match v.tt {
                1 => out.extend_from_slice(&[1, (v.value as u32 != 0) as u8]),
                3 => {
                    out.push(3);
                    out.extend_from_slice(&v.value.to_le_bytes());
                }
                4 => {
                    out.push(4);
                    out.extend_from_slice(&v.value.to_le_bytes());
                    out.extend_from_slice(&v.extra.to_le_bytes());
                }
                TT_STRING => {
                    let s = tstring_bytes(v.value);
                    out.push(5);
                    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
                    out.extend_from_slice(s);
                }
                _ => out.push(0),
            }
        }
        let p = *((proto + P_P) as *const usize);
        let sizep = if p == 0 { 0 } else { (*((proto + P_SIZEP) as *const i32)).max(0) as usize };
        out.extend_from_slice(&(sizep as u32).to_le_bytes());
        for i in 0..sizep {
            pending.push(*((p + 8 * i) as *const usize));
        }
    }
}

pub(crate) extern "C" fn rk_getfunctionhash(l: usize) -> i32 {
    unsafe {
        let c = arg_lclosure_ptr(l, 1);
        if c == 0 {
            return lua_raise(l, "invalid argument #1 to 'getfunctionhash' (lua function expected)");
        }
        let mut input = Vec::new();
        proto_digest_input(*((c + CL_P) as *const usize), &mut input);
        match hash_hex(&input, "sha384") {
            Some(h) => lua_push_string(l, h.as_bytes()),
            None => lua_push_nil(l),
        }
    }
    1
}

pub(crate) extern "C" fn rk_getfunctionbytecode(l: usize) -> i32 {
    unsafe {
        let c = arg_lclosure_ptr(l, 1);
        if c == 0 {
            return lua_raise(l, "invalid argument #1 to 'getfunctionbytecode' (lua function expected)");
        }
        let mut bytecode = Vec::new();
        proto_digest_input(*((c + CL_P) as *const usize), &mut bytecode);
        lua_push_string(l, &bytecode);
    }
    1
}
