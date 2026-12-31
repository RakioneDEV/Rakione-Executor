// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::addrs::LUA_CREATETABLE_ADDR;
use crate::core::luau::offsets::TT_USERDATA;
use crate::core::luau::peek::{sig_rd, std_string};
use crate::core::luau::stack::{lua_index2addr, lua_push_bool, lua_push_string, lua_rawseti};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::read_value;
use crate::functions::signals::replicate::{is_replicated, parameters};

unsafe fn descriptor(l: usize) -> Option<usize> {
    let tv = lua_index2addr(l, 1);
    if tv == 0 || read_value(tv).tt != TT_USERDATA {
        return None;
    }
    let ud = read_value(tv).value;
    let event = sig_rd(sig_rd(ud + 0x10)?)?;
    (sig_rd(event + 8)? == sig_rd(ud + 0x18)?).then_some(event)
}

fn name_at(address: usize) -> Option<Vec<u8>> {
    std_string(sig_rd(address)?)
}

pub(crate) extern "C" fn rk_signal_parameters(l: usize) -> i32 {
    unsafe {
        let create = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
        let Some(params) = descriptor(l).and_then(parameters).filter(|_| create != 0) else {
            return lua_raise(l, "getsignalarguments: cannot read this signal");
        };
        let (first, count) = params;
        let mut types = Vec::with_capacity(count);
        let mut names = Vec::with_capacity(count);
        for i in 0..count {
            let entry = first + i * 0x70;
            let (Some(kind), Some(name)) = (sig_rd(entry + 8).and_then(|ty| name_at(ty + 8)), name_at(entry)) else {
                return lua_raise(l, "getsignalarguments: unreadable parameters");
            };
            types.push(kind);
            names.push(name);
        }
        let create: CreateTableFn = std::mem::transmute(create);
        for list in [types, names] {
            create(l, list.len() as u32, 0);
            for (i, text) in list.iter().enumerate() {
                lua_push_string(l, text);
                lua_rawseti(l, -2, i as i32 + 1);
            }
        }
    }
    2
}

pub(crate) extern "C" fn rk_signal_replicates(l: usize) -> i32 {
    unsafe {
        let Some(replicated) = descriptor(l).and_then(is_replicated) else {
            return lua_raise(l, "cansignalreplicate: cannot read this signal");
        };
        lua_push_bool(l, replicated);
    }
    1
}
