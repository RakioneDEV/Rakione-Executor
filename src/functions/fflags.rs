// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{FFLAG_REGISTRY_SITE};
use std::sync::atomic::Ordering::Relaxed;

use crate::core::luau::addrs::{FFLAG_GET_ADDR, FFLAG_GET_BOOL_ADDR, FFLAG_SET_ADDR, STRING_FREE_ADDR};
use crate::core::luau::peek::{read_bytes, sig_rd};
use crate::core::luau::stack::{lua_arg_string, lua_push_nil, lua_push_string};
use crate::core::luau::thunk::lua_raise;

#[repr(C)]
struct CppString([usize; 3]);

impl CppString {
    fn borrow(bytes: &[u8]) -> Self {
        CppString([(bytes.len() + 16) | 1, bytes.len(), bytes.as_ptr() as usize])
    }

    fn read(&self) -> Vec<u8> {
        let raw: [u8; 24] = unsafe { std::mem::transmute_copy(&self.0) };
        if raw[0] & 1 == 0 {
            raw[1..1 + usize::from(raw[0] >> 1).min(23)].to_vec()
        } else {
            read_bytes(self.0[2], self.0[1].min(1 << 16)).unwrap_or_default()
        }
    }
}

fn registry() -> Option<usize> {
    let site = FFLAG_GET_BOOL_ADDR.load(Relaxed).checked_add(FFLAG_REGISTRY_SITE)?;
    let code = read_bytes(site, 7).filter(|c| c.starts_with(&[0x48, 0x8b, 0x3d]))?;
    let displacement = i32::from_le_bytes([code[3], code[4], code[5], code[6]]);
    let global = (site + 7).checked_add_signed(displacement as isize)?;
    sig_rd(global).filter(|&r| r != 0)
}

fn bare(name: &str) -> &str {
    ["DFFlag", "DFInt", "DFString", "DFLog", "SFFlag", "FFlag", "FInt", "FString", "FLog"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name)
}

unsafe fn get(name: &str) -> Result<Option<Vec<u8>>, &'static str> {
    let get = FFLAG_GET_ADDR.load(Relaxed);
    let registry = registry().filter(|_| get != 0).ok_or("engine functions unresolved")?;
    let get: unsafe extern "C" fn(usize, *const CppString, *mut CppString, bool) -> bool =
        std::mem::transmute(get);
    let name = CppString::borrow(name.as_bytes());
    let mut out = CppString([0; 3]);
    let found = get(registry, &name, &mut out, true);
    let value = found.then(|| out.read());
    let free = STRING_FREE_ADDR.load(Relaxed);
    if out.0[0] & 1 != 0 && out.0[2] != 0 && free != 0 {
        let free: unsafe extern "C" fn(usize) = std::mem::transmute(free);
        free(out.0[2]);
    }
    Ok(value)
}

pub(crate) extern "C" fn rk_getfflag(l: usize) -> i32 {
    unsafe {
        let Some(name) = lua_arg_string(l, 0) else {
            return lua_raise(l, "getfflag: string expected");
        };
        match get(bare(&name)) {
            Ok(Some(value)) => lua_push_string(l, &value),
            Ok(None) => lua_push_nil(l),
            Err(e) => return lua_raise(l, &format!("getfflag: {e}")),
        }
    }
    1
}

pub(crate) extern "C" fn rk_setfflag(l: usize) -> i32 {
    unsafe {
        let (Some(name), Some(value)) = (lua_arg_string(l, 0), lua_arg_string(l, 1)) else {
            return lua_raise(l, "setfflag: flag name and string value expected");
        };
        let name = bare(&name);
        match get(name) {
            Ok(Some(_)) => {}
            Ok(None) => return lua_raise(l, "setfflag: no such flag"),
            Err(e) => return lua_raise(l, &format!("setfflag: {e}")),
        }
        let set = FFLAG_SET_ADDR.load(Relaxed);
        let Some(registry) = registry().filter(|_| set != 0) else {
            return lua_raise(l, "setfflag: engine functions unresolved");
        };
        let set: unsafe extern "C" fn(usize, *const CppString, *const CppString, u32, u32, bool) =
            std::mem::transmute(set);
        let name = CppString::borrow(name.as_bytes());
        let value = CppString::borrow(value.as_bytes());
        set(registry, &name, &value, 0x7f, 1, false);
    }
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn prefixes_are_stripped() {
        assert_eq!(super::bare("DFIntTaskSchedulerTargetFps"), "TaskSchedulerTargetFps");
        assert_eq!(super::bare("MaxFrameBufferSize"), "MaxFrameBufferSize");
    }
}
