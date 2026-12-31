// SPDX-License-Identifier: AGPL-3.0-or-later
include!(concat!(env!("OUT_DIR"), "/structs.rs"));

#[repr(C)]
pub struct TValue {
    pub raw: [u8; 16],
}

const _: () = assert!(core::mem::size_of::<TValue>() == 16);

pub unsafe fn global_of(ls: *const LuaState) -> *mut GlobalState {
    unsafe { (*ls).global }
}
