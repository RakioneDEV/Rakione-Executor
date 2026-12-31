// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{INSTANCE_CONTROL, INSTANCE_USERDATA_SIZE, USERDATA_CONTROL, USERDATA_LEN, USERDATA_OBJECT};
use crate::core::luau::offsets::TT_USERDATA;
use crate::core::luau::peek::sig_rd;
use crate::core::luau::stack::{lua_index2addr, lua_push_bool};
use crate::core::luau::values::{RawValue, read_value};
use crate::core::luau::thunk::lua_raise;

pub(crate) unsafe fn instance_of(v: RawValue) -> Option<(usize, usize)> {
    if v.tt != TT_USERDATA || v.value < 0x10000 || *((v.value + USERDATA_LEN) as *const i32) != INSTANCE_USERDATA_SIZE as i32 {
        return None;
    }
    let (object, ctrl) = (sig_rd(v.value + USERDATA_OBJECT)?, sig_rd(v.value + USERDATA_CONTROL)?);
    (ctrl >= 0x10000 && sig_rd(object + INSTANCE_CONTROL)? == ctrl).then_some((object, ctrl))
}

pub(crate) unsafe fn arg_instance(l: usize, n1: i32) -> Option<(usize, usize)> {
    let tv = lua_index2addr(l, n1);
    if tv == 0 { None } else { instance_of(read_value(tv)) }
}

pub(crate) extern "C" fn rk_compareinstances(l: usize) -> i32 {
    unsafe {
        let (Some((a, _)), Some((b, _))) = (arg_instance(l, 1), arg_instance(l, 2)) else {
            return lua_raise(l, "invalid argument to 'compareinstances' (Instance expected)");
        };
        lua_push_bool(l, a == b);
    }
    1
}
