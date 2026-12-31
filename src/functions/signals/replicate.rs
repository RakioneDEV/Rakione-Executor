// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{DESCRIPTOR_NAME, EVENT_PARAMETERS, EVENT_PARAMETERS_END, EVENT_PARAMETER_SIZE, EVENT_PARAMETER_TYPE, EVENT_VTABLE_IS_REPLICATED, INSTANCE_CONTROL, INSTANCE_LISTENERS, INSTANCE_VTABLE_RAISE, IS_REPLICATED_BYTES, SIGNAL_CONTROL, SIGNAL_INSTANCE, SIGNAL_USERDATA_EVENT, TYPE_ID, TYPE_ID_FLOAT, TYPE_ID_INT, USERDATA_OBJECT};
use crate::core::luau::addrs::{LUA_TO_VALUE_ADDR, RAISE_EVENT_ADDR};
use crate::core::luau::offsets::{TT_STRING, TT_USERDATA};
use crate::core::luau::peek::{read_bytes, sig_rd, std_string};
use crate::core::luau::stack::{base_slot, lua_index2addr, top_slot};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::values::read_value;
use crate::core::luau::vm;

#[repr(C, align(16))]
struct EventValue {
    ty: usize,
    fns: *const [usize; 3],
    payload: [u8; 0x40],
}

impl Drop for EventValue {
    fn drop(&mut self) {
        if !self.fns.is_null() {
            unsafe {
                let destroy: unsafe extern "C" fn(*mut u8) = std::mem::transmute((*self.fns)[2]);
                destroy(self.payload.as_mut_ptr());
            }
        }
    }
}

unsafe extern "C" fn copy_i32(src: *const i32, dst: *mut i32) {
    *dst = *src;
}

unsafe extern "C" fn destroy_i32(_: *mut i32) {}

fn i32_payload_fns() -> *const [usize; 3] {
    static FNS: std::sync::OnceLock<[usize; 3]> = std::sync::OnceLock::new();
    FNS.get_or_init(|| [copy_i32 as *const () as usize, copy_i32 as *const () as usize, destroy_i32 as *const () as usize])
}

pub(super) fn is_replicated(event: usize) -> Option<bool> {
    const IS_REPLICATED: [u8; IS_REPLICATED_BYTES.len()] = IS_REPLICATED_BYTES;
    let code = sig_rd(sig_rd(event)? + EVENT_VTABLE_IS_REPLICATED)?;
    Some(read_bytes(code, IS_REPLICATED.len())? == IS_REPLICATED)
}

pub(super) fn parameters(event: usize) -> Option<(usize, usize)> {
    let (first, end) = (sig_rd(event + EVENT_PARAMETERS)?, sig_rd(event + EVENT_PARAMETERS_END)?);
    let size = end.wrapping_sub(first);
    (size % EVENT_PARAMETER_SIZE == 0 && size / EVENT_PARAMETER_SIZE <= 16).then_some((first, size / EVENT_PARAMETER_SIZE))
}

unsafe fn replicate_event(l: usize) -> Result<(), String> {
    use std::sync::atomic::Ordering::Relaxed;
    const INT: u32 = TYPE_ID_INT;
    const FLOAT: u32 = TYPE_ID_FLOAT;

    let (raise, convert) = (RAISE_EVENT_ADDR.load(Relaxed), LUA_TO_VALUE_ADDR.load(Relaxed));
    if raise == 0 || convert == 0 {
        return Err("engine functions unresolved".into());
    }
    let tv = lua_index2addr(l, 1);
    if tv == 0 || read_value(tv).tt != TT_USERDATA {
        return Err("RBXScriptSignal expected".into());
    }
    let ud = read_value(tv).value;
    let rd = |a: usize| if a < 0x10000 { None } else { sig_rd(a) };
    let find = || {
        let signal = rd(ud + USERDATA_OBJECT)?;
        let (event, inst, ctrl) = (rd(signal)?, rd(signal + SIGNAL_INSTANCE)?, rd(signal + SIGNAL_CONTROL)?);
        let alive = rd(inst + INSTANCE_CONTROL)? == ctrl && rd(ctrl + 8)? as isize >= 0;
        let known = rd(event + DESCRIPTOR_NAME)? == rd(ud + SIGNAL_USERDATA_EVENT)?;
        let replicated = is_replicated(event)?;
        let same_call = rd(rd(inst)? + INSTANCE_VTABLE_RAISE)? == raise;
        (alive && known && replicated && same_call).then_some((event, inst))
    };
    let (event, inst) = find().ok_or("this signal is not replicated to the server")?;
    let (first, count) = parameters(event).ok_or("unreadable parameters")?;
    let given = (*top_slot(l) - *base_slot(l)) / 16 - 1;
    if given != count {
        return Err(format!("this signal takes {count} arguments, got {given}"));
    }

    let mut values: Vec<EventValue> = Vec::with_capacity(count);
    for i in 0..count {
        let ty = rd(first + i * EVENT_PARAMETER_SIZE + EVENT_PARAMETER_TYPE).ok_or("unreadable parameters")?;
        let id = rd(ty + TYPE_ID).ok_or("unreadable parameters")? as u32;
        let arg = i as i32 + 2;
        let wrong = || format!("invalid argument #{arg} for this signal");
        let mut value = EventValue { ty: 0, fns: std::ptr::null(), payload: [0; 0x40] };
        if id == INT {
            let n = vm::arg_f64(l, arg).filter(|n| n.fract() == 0.0 && n.abs() < 9e15).ok_or_else(wrong)?;
            value.ty = ty;
            value.payload[..4].copy_from_slice(&(n as i64 as i32).to_ne_bytes());
            value.fns = i32_payload_fns();
        } else if id == FLOAT {
            let n = vm::arg_f64(l, arg).ok_or_else(wrong)?;
            value.ty = ty;
            value.payload[..4].copy_from_slice(&(n as f32).to_ne_bytes());
            value.fns = i32_payload_fns();
        } else {
            if !matches!(vm::type_tag(l, arg), Some(t) if t == 1 || t == 3 || t == TT_STRING || t == TT_USERDATA) {
                return Err(wrong());
            }
            let convert: unsafe extern "C" fn(usize, i32, *mut EventValue, i32) -> bool = std::mem::transmute(convert);
            if !convert(l, arg, &mut value, 1) || value.ty != ty {
                let name = |ty: usize| {
                    let name = rd(ty + DESCRIPTOR_NAME).and_then(std_string).unwrap_or_default();
                    format!("{} ({})", String::from_utf8_lossy(&name), rd(ty + TYPE_ID).unwrap_or(0) as u32)
                };
                return Err(format!("argument #{arg} must be a {}, got a {}", name(ty), name(value.ty)));
            }
        }
        values.push(value);
    }
    if rd(inst + INSTANCE_LISTENERS).and_then(|listeners| rd(listeners + 8)).unwrap_or(0) == 0 {
        return Err("this Instance does not exist on the server".into());
    }
    let begin = values.as_ptr() as usize;
    let vector = [begin, begin + size_of::<EventValue>() * count, begin + size_of::<EventValue>() * count];
    let target = [0usize; 2];
    let raise: unsafe extern "C" fn(usize, usize, *const usize, *const usize) = std::mem::transmute(raise);
    raise(inst, event, vector.as_ptr(), target.as_ptr());
    Ok(())
}

pub(crate) extern "C" fn rk_replicatesignal(l: usize) -> i32 {
    match unsafe { replicate_event(l) } {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("replicatesignal: {e}")) },
    }
}
