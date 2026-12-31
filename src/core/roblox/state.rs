// SPDX-License-Identifier: AGPL-3.0-or-later
#[repr(C)]
pub struct LuaState {
    pub memcat: u8,
    pub tt: u8,
    pub marked: u8,
    pub status: u8,
    pub _pad0: u8,
    pub isactive: u8,
    pub activememcat: u8,
    pub _pad1: u8,
    pub namecall: *mut (),
    pub gclist: *mut LuaState,
    pub global: *mut GlobalState,
    pub base: *mut TValue,
    pub stack_last: *mut TValue,
    pub ci: *mut CallInfo,
    pub top: *mut TValue,
    pub stack: *mut TValue,
    pub end_ci: *mut CallInfo,
    pub base_ci: *mut CallInfo,
    pub _pad2: [u8; 8],
    pub extra: *mut ThreadExtra,
    pub gt: *mut (),
    pub _pad3: [u8; 8],
    pub n_ccalls: u16,
    pub base_ccalls: u16,
}

#[repr(C)]
pub struct ThreadExtra {
    pub _pad0: [u8; 64],
    pub caps: usize,
    pub _pad1: [u8; 32],
    pub script: [usize; 2],
    pub identity: u32,
}

#[repr(C)]
pub struct GlobalState {
    pub _pad0: [u8; 32],
    pub gray_again: *mut (),
    pub _pad1: [u8; 2],
    pub currentwhite: u8,
    pub _pad2: [u8; 5],
    pub gc_threshold: usize,
    pub totalbytes: usize,
    pub _pad3: [u8; 104],
    pub mainthread: *mut LuaState,
    pub _pad4: [u8; 640],
    pub allgcopages: *mut Page,
    pub tmname: [*mut (); 21],
    pub _pad5: [u8; 552],
    pub gcopages_1544: *mut Page,
    pub _pad6: [u8; 10160],
    pub heaps: [GcHeap; 8],
}

#[repr(C)]
pub struct GcHeap {
    pub freegcopages: [*mut Page; 40],
    pub allgcopages: *mut Page,
    pub _pad: [u8; 8],
}

#[repr(C)]
pub struct Page {
    pub list_prev: *mut Page,
    pub list_next: *mut Page,
    pub _pad0: [u8; 16],
    pub page_size: i32,
    pub block_size: i32,
    pub free_list: *mut (),
    pub free_next: i32,
    pub busy_blocks: i32,
    pub external_data: i32,
    pub _pad1: [u8; 4],
}

#[repr(C)]
pub struct LClosure {
    pub memcat: u8,
    pub tt: u8,
    pub marked: u8,
    pub is_c: u8,
    pub stacksize: u8,
    pub nupvalues: u8,
    pub preload: u8,
    pub _pad0: [u8; 9],
    pub env: *mut (),
    pub p: *mut Proto,
}

#[repr(C)]
pub struct CClosure {
    pub header: [u8; 16],
    pub env: *mut (),
    pub debugname: *mut (),
    pub cont: usize,
    pub f: usize,
}

#[repr(C)]
pub struct Table {
    pub memcat: u8,
    pub tt: u8,
    pub marked: u8,
    pub nodemask8: u8,
    pub lsizenode: u8,
    pub safeenv: u8,
    pub flags: u8,
    pub tmcache: u8,
    pub sizearray: i32,
    pub _pad0: [u8; 4],
    pub node: *mut (),
    pub array: *mut TValue,
    pub gclist: *mut (),
    pub metatable: *mut Table,
}

#[repr(C)]
pub struct Proto {
    pub memcat: u8,
    pub tt: u8,
    pub marked: u8,
    pub maxstacksize: u8,
    pub numparams: u8,
    pub is_vararg: u8,
    pub nups: u8,
    pub flags: u8,
    pub source: *mut (),
    pub lineinfo: *mut u8,
    pub debuginsn: *mut u8,
    pub _pad0: [u8; 8],
    pub userdata: *const u64,
    pub typeinfo: *mut u8,
    pub _pad1: [u8; 8],
    pub locvars: *mut (),
    pub debugname: *mut (),
    pub _pad2: [u8; 16],
    pub k: *mut TValue,
    pub code: *mut u32,
    pub abslineinfo: *mut i32,
    pub upvalues: *mut *mut (),
    pub codeentry: *const u32,
    pub _pad3: [u8; 8],
    pub p: *mut *mut Proto,
    pub bytecodeid: u32,
    pub sizep: i32,
    pub sizeupvalues: i32,
    pub linegaplog2: i32,
    pub sizek: i32,
    pub sizelineinfo: i32,
    pub linedefined: i32,
    pub sizecode: i32,
    pub sizetypeinfo: i32,
    pub sizelocvars: i32,
    pub _pad4: [u8; 16],
    pub replacement: *mut Proto,
    pub _pad5: [u8; 16],
    pub lazy: *mut (),
}

#[repr(C)]
pub struct CallInfo {
    pub base: *mut TValue,
    pub savedpc: *const u32,
    pub func: *mut TValue,
    pub top: *mut TValue,
    pub _pad0: [u8; 12],
    pub flags: u8,
    pub _pad1: [u8; 3],
}

#[repr(C)]
pub struct TValue {
    pub raw: [u8; 16],
}

const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(size_of::<TValue>() == 16);
    assert!(size_of::<CallInfo>() == 48);
    assert!(offset_of!(CallInfo, base) == 0);
    assert!(offset_of!(CallInfo, savedpc) == 8);
    assert!(offset_of!(CallInfo, func) == 16);
    assert!(offset_of!(CallInfo, top) == 24);
    assert!(offset_of!(CallInfo, flags) == 44);
    assert!(offset_of!(LuaState, marked) == 2);
    assert!(offset_of!(LuaState, status) == 3);
    assert!(offset_of!(LuaState, isactive) == 5);
    assert!(offset_of!(LuaState, activememcat) == 6);
    assert!(offset_of!(LuaState, namecall) == 8);
    assert!(offset_of!(LuaState, gclist) == 16);
    assert!(offset_of!(LuaState, global) == 24);
    assert!(offset_of!(LuaState, base) == 32);
    assert!(offset_of!(LuaState, stack_last) == 40);
    assert!(offset_of!(LuaState, ci) == 48);
    assert!(offset_of!(LuaState, top) == 56);
    assert!(offset_of!(LuaState, stack) == 64);
    assert!(offset_of!(LuaState, end_ci) == 72);
    assert!(offset_of!(LuaState, base_ci) == 80);
    assert!(offset_of!(LuaState, extra) == 96);
    assert!(offset_of!(LuaState, gt) == 104);
    assert!(offset_of!(LuaState, n_ccalls) == 120);
    assert!(offset_of!(LuaState, base_ccalls) == 122);
    assert!(offset_of!(ThreadExtra, caps) == 64);
    assert!(offset_of!(ThreadExtra, script) == 104);
    assert!(offset_of!(ThreadExtra, identity) == 120);
    assert!(offset_of!(GlobalState, gray_again) == 32);
    assert!(offset_of!(GlobalState, currentwhite) == 42);
    assert!(offset_of!(GlobalState, gc_threshold) == 48);
    assert!(offset_of!(GlobalState, totalbytes) == 56);
    assert!(offset_of!(GlobalState, mainthread) == 168);
    assert!(offset_of!(GlobalState, allgcopages) == 816);
    assert!(offset_of!(GlobalState, tmname) == 824);
    assert!(offset_of!(GlobalState, gcopages_1544) == 1544);
    assert!(offset_of!(GlobalState, heaps) == 11712);
    assert!(size_of::<GcHeap>() == 336);
    assert!(offset_of!(GcHeap, allgcopages) == 320);
    assert!(size_of::<Page>() == 64);
    assert!(offset_of!(Page, list_next) == 8);
    assert!(offset_of!(Page, page_size) == 32);
    assert!(offset_of!(Page, block_size) == 36);
    assert!(offset_of!(Page, free_next) == 48);
    assert!(offset_of!(Page, busy_blocks) == 52);
    assert!(offset_of!(Page, external_data) == 56);
    assert!(size_of::<LClosure>() == 32);
    assert!(offset_of!(LClosure, is_c) == 3);
    assert!(offset_of!(LClosure, stacksize) == 4);
    assert!(offset_of!(LClosure, nupvalues) == 5);
    assert!(offset_of!(LClosure, preload) == 6);
    assert!(offset_of!(LClosure, env) == 16);
    assert!(offset_of!(LClosure, p) == 24);
    assert!(size_of::<CClosure>() == 48);
    assert!(offset_of!(CClosure, env) == 16);
    assert!(offset_of!(CClosure, debugname) == 24);
    assert!(offset_of!(CClosure, cont) == 32);
    assert!(offset_of!(CClosure, f) == 40);
    assert!(offset_of!(Table, marked) == 2);
    assert!(offset_of!(Table, nodemask8) == 3);
    assert!(offset_of!(Table, lsizenode) == 4);
    assert!(offset_of!(Table, safeenv) == 5);
    assert!(offset_of!(Table, flags) == 6);
    assert!(offset_of!(Table, tmcache) == 7);
    assert!(offset_of!(Table, sizearray) == 8);
    assert!(offset_of!(Table, node) == 16);
    assert!(offset_of!(Table, array) == 24);
    assert!(offset_of!(Table, gclist) == 32);
    assert!(offset_of!(Table, metatable) == 40);
    assert!(size_of::<Proto>() == 240);
    assert!(offset_of!(Proto, maxstacksize) == 3);
    assert!(offset_of!(Proto, numparams) == 4);
    assert!(offset_of!(Proto, is_vararg) == 5);
    assert!(offset_of!(Proto, nups) == 6);
    assert!(offset_of!(Proto, flags) == 7);
    assert!(offset_of!(Proto, source) == 8);
    assert!(offset_of!(Proto, lineinfo) == 16);
    assert!(offset_of!(Proto, debuginsn) == 24);
    assert!(offset_of!(Proto, userdata) == 40);
    assert!(offset_of!(Proto, typeinfo) == 48);
    assert!(offset_of!(Proto, locvars) == 64);
    assert!(offset_of!(Proto, debugname) == 72);
    assert!(offset_of!(Proto, k) == 96);
    assert!(offset_of!(Proto, code) == 104);
    assert!(offset_of!(Proto, abslineinfo) == 112);
    assert!(offset_of!(Proto, upvalues) == 120);
    assert!(offset_of!(Proto, codeentry) == 128);
    assert!(offset_of!(Proto, p) == 144);
    assert!(offset_of!(Proto, bytecodeid) == 152);
    assert!(offset_of!(Proto, sizep) == 156);
    assert!(offset_of!(Proto, sizeupvalues) == 160);
    assert!(offset_of!(Proto, linegaplog2) == 164);
    assert!(offset_of!(Proto, sizek) == 168);
    assert!(offset_of!(Proto, sizelineinfo) == 172);
    assert!(offset_of!(Proto, linedefined) == 176);
    assert!(offset_of!(Proto, sizecode) == 180);
    assert!(offset_of!(Proto, sizetypeinfo) == 184);
    assert!(offset_of!(Proto, sizelocvars) == 188);
    assert!(offset_of!(Proto, replacement) == 208);
    assert!(offset_of!(Proto, lazy) == 232);
};

pub unsafe fn global_of(ls: *const LuaState) -> *mut GlobalState {
    unsafe { (*ls).global }
}
