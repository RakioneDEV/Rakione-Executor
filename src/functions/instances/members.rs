// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::vm;
use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, SHARED_STRING_RELEASE_ADDR, STRING_FREE_ADDR};
use crate::core::luau::heap::gc_global;
use crate::core::luau::offsets::LUA_REGISTRYINDEX;
use crate::core::luau::peek::{read_bytes, sig_rd, std_string};
use crate::core::luau::stack::{
    lua_arg_string, lua_index2addr, lua_push_bool, lua_push_nil, lua_push_number, lua_push_string, lua_rawseti, table_ptr,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::exec::owned::TT_THREAD;
use crate::core::luau::values::{RawValue, lua_push_raw, read_value};
use crate::functions::instances::lookup::arg_instance;
use crate::functions::signals::slots::{Handler, live_lua_ref};

const MEMBER_PROPERTY: u32 = 0;

const MEMBER_CALLBACK: u32 = 4;

fn member_map(inst: usize) -> Option<Vec<u8>> {
    let map = sig_rd(inst + 0x18)? + 0x208;
    let count = sig_rd(map)? as u32 as usize;
    if count > 4096 {
        return None;
    }
    read_bytes(sig_rd(map + 0x20)?, count * 16)
}

fn members(raw: &[u8], kind: u32) -> impl Iterator<Item = (usize, Vec<u8>)> + '_ {
    raw.chunks_exact(16).filter(move |e| e[8..12] == kind.to_le_bytes()).filter_map(|e| {
        let descriptor = usize::from_le_bytes(e[..8].try_into().unwrap_or_default());
        let name = (descriptor >= 0x10000).then(|| std_string(sig_rd(descriptor + 8)?)).flatten()?;
        Some((descriptor, name))
    })
}

fn member_descriptor(inst: usize, name: &[u8], kind: u32) -> Option<usize> {
    members(&member_map(inst)?, kind).find(|(_, n)| n == name).map(|(d, _)| d)
}

pub(crate) extern "C" fn rk_properties(l: usize) -> i32 {
    unsafe {
        let Some((inst, _)) = arg_instance(l, 1) else {
            return lua_raise(l, "Instance expected");
        };
        let Some(raw) = member_map(inst) else {
            return lua_raise(l, "unexpected class layout");
        };
        let create = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        if create == 0 {
            return lua_raise(l, "lua_createtable unresolved");
        }
        let create: CreateTableFn = std::mem::transmute(create);
        create(l, 0, 0);
        for (i, (_, name)) in members(&raw, MEMBER_PROPERTY).enumerate() {
            lua_push_string(l, &name);
            lua_rawseti(l, -2, i as i32 + 1);
        }
    }
    1
}

fn property_flags(inst: usize, name: &[u8]) -> Option<usize> {
    Some(member_descriptor(inst, name, MEMBER_PROPERTY)? + 0xb2)
}

pub(crate) extern "C" fn rk_hold_duration(l: usize) -> i32 {
    const PROBE: f32 = 1234.5;
    unsafe {
        let (Some((inst, _)), Some((probe, _))) = (arg_instance(l, 1), arg_instance(l, 2)) else {
            return lua_raise(l, "ProximityPrompt expected");
        };
        let Some(value) = vm::arg_f64(l, 3) else {
            return lua_raise(l, "number expected");
        };
        let float = |a: usize| read_bytes(a, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap_or_default()));
        let mut found = (0..0x600).step_by(4).filter(|&o| float(probe + o) == Some(PROBE));
        let (Some(offset), None) = (found.next(), found.next()) else {
            return lua_raise(l, "unexpected ProximityPrompt layout");
        };
        let Some(old) = float(inst + offset).filter(|v| v.is_finite()) else {
            return lua_raise(l, "unexpected ProximityPrompt layout");
        };
        ((inst + offset) as *mut f32).write(value as f32);
        vm::push_number(l, f64::from(old));
    }
    1
}

pub(crate) extern "C" fn rk_getcallbackvalue(l: usize) -> i32 {
    unsafe {
        let (Some((inst, _)), Some(name)) = (arg_instance(l, 1), lua_arg_string(l, 1)) else {
            return lua_raise(l, "invalid arguments to 'getcallbackvalue' (Instance and string expected)");
        };
        let Some(callback) = member_descriptor(inst, name.as_bytes(), MEMBER_CALLBACK) else {
            return lua_raise(l, &format!("getcallbackvalue: '{name}' is not a callback of this Instance"));
        };
        let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
        let bound = rd(callback + 0x88)
            .filter(|&o| o < 0x4000)
            .zip(rd(inst).and_then(|vtable| rd(vtable - 16)).filter(|&d| (d as isize).unsigned_abs() < 0x4000))
            .and_then(|(o, to_top)| rd(rd(rd(inst.wrapping_add(to_top) + o + 8)?)? + 0x10))
            .zip(gc_global(l))
            .and_then(|(live, global)| live_lua_ref(live, global as usize, table_ptr(l, LUA_REGISTRYINDEX)));
        match bound {
            Some(Handler::Luau(function, _)) => lua_push_raw(l, function),
            _ => lua_push_nil(l),
        }
    }
    1
}

pub(crate) extern "C" fn rk_raw_property(l: usize) -> i32 {
    const BINARY_STRING: u32 = 30;
    const SHARED_STRING: u32 = 63;
    unsafe {
        let (Some((inst, _)), Some(name)) = (arg_instance(l, 1), lua_arg_string(l, 1)) else {
            return lua_raise(l, "Instance and property name expected");
        };
        let free = STRING_FREE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let release = SHARED_STRING_RELEASE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let getter = member_descriptor(inst, name.as_bytes(), MEMBER_PROPERTY).and_then(|d| {
            let kind = sig_rd(sig_rd(d + 0x70)? + 0x30)? as u32;
            let accessor = sig_rd(d + 0xb8).filter(|&a| a >= 0x10000)?;
            let readable = sig_rd(accessor + 8)? != 0;
            Some((kind, accessor, sig_rd(sig_rd(accessor)? + 0x20)?)).filter(|_| readable)
        });
        let bytes = match getter {
            Some((kind @ (BINARY_STRING | SHARED_STRING), accessor, get)) if free != 0 && release != 0 => {
                let get: unsafe extern "C" fn(*mut [usize; 4], usize, usize) = std::mem::transmute(get);
                let mut result = [0usize; 4];
                get(&mut result, accessor, inst);
                if kind == BINARY_STRING {
                    let bytes = std_string(result.as_ptr() as usize);
                    if result[0] & 1 != 0 {
                        let free: unsafe extern "C" fn(usize) = std::mem::transmute(free);
                        free(result[2]);
                    }
                    bytes
                } else if result[0] == 0 {
                    Some(Vec::new())
                } else {
                    let bytes = std_string(result[0] + 0x18);
                    let release: unsafe extern "C" fn(*const usize) = std::mem::transmute(release);
                    release(result.as_ptr());
                    bytes
                }
            }
            _ => None,
        };
        lua_push_bool(l, bytes.is_some());
        lua_push_string(l, &bytes.unwrap_or_default());
    }
    2
}

pub(crate) extern "C" fn rk_render_bindings(l: usize) -> i32 {
    const MAP: usize = 0x110;
    const BINDING: usize = 72;
    unsafe {
        let Some((inst, _)) = arg_instance(l, 1) else {
            return lua_raise(l, "RunService expected");
        };
        let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
        let (Some(root), Some(size)) = (sig_rd(inst + MAP + 8), sig_rd(inst + MAP + 16).filter(|&n| n <= 4096)) else {
            return lua_raise(l, "getrendersteppedlist: unexpected RunService layout");
        };
        let (mut stack, mut node, mut seen, mut lives) = (Vec::new(), root, 0, Vec::new());
        while (node != 0 || !stack.is_empty()) && seen <= size {
            while node != 0 && stack.len() < 64 {
                stack.push(node);
                node = rd(node).unwrap_or(0);
            }
            let Some(current) = stack.pop() else { break };
            seen += 1;
            let priority = sig_rd(current + 0x20).unwrap_or(0) as u32 as i32;
            if let (Some(mut entry), Some(end)) = (rd(current + 0x28), rd(current + 0x30)) {
                while entry < end && lives.len() < 4096 {
                    lives.extend(rd(entry + 40).map(|live| (std_string(entry).unwrap_or_default(), priority, live)));
                    entry += BINDING;
                }
            }
            node = rd(current + 8).unwrap_or(0);
        }
        if seen != size {
            return lua_raise(l, "getrendersteppedlist: unexpected RunService layout");
        }
        let create = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let Some(global) = gc_global(l).filter(|_| create != 0) else {
            return lua_raise(l, "getrendersteppedlist: VM not resolved");
        };
        let registry = table_ptr(l, LUA_REGISTRYINDEX);
        let create: CreateTableFn = std::mem::transmute(create);
        create(l, 0, 0);
        let mut index = 0;
        for (name, priority, live) in lives {
            if let Some(Handler::Luau(function, thread)) = live_lua_ref(live, global as usize, registry) {
                lua_push_string(l, &name);
                lua_rawseti(l, -2, index + 1);
                lua_push_number(l, f64::from(priority));
                lua_rawseti(l, -2, index + 2);
                lua_push_raw(l, function);
                lua_rawseti(l, -2, index + 3);
                lua_push_raw(l, RawValue { value: thread, extra: 0, tt: u32::from(TT_THREAD) });
                lua_rawseti(l, -2, index + 4);
                index += 4;
            }
        }
    }
    1
}

const PROP_SCRIPTABLE: u8 = 0x10;

pub(crate) extern "C" fn rk_scriptable(l: usize) -> i32 {
    unsafe {
        let (Some((inst, _)), Some(name)) = (arg_instance(l, 1), lua_arg_string(l, 1)) else {
            return lua_raise(l, "Instance and property name expected");
        };
        let Some(flags) = property_flags(inst, name.as_bytes()) else {
            lua_push_nil(l);
            return 1;
        };
        let flags = flags as *mut u8;
        let old = *flags & PROP_SCRIPTABLE != 0;
        match vm::type_tag(l, 3) {
            None | Some(0) => {}
            _ => {
                let state = read_value(lua_index2addr(l, 3));
                if state.value as u32 != 0 {
                    *flags |= PROP_SCRIPTABLE;
                } else {
                    *flags &= !PROP_SCRIPTABLE;
                }
            }
        }
        lua_push_bool(l, old);
    }
    1
}
