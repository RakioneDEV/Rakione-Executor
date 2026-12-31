// SPDX-License-Identifier: AGPL-3.0-or-later
pub(crate) type ResumeFn = unsafe extern "C" fn(usize, usize, i32) -> i32;

pub(crate) type LuauLoadFn = unsafe extern "C" fn(usize, *const u8, *const u8, usize, i32) -> i32;

pub(crate) type PushCClosureFn = unsafe extern "C" fn(usize, usize, *const core::ffi::c_char, i32, usize);

pub(crate) type SetFieldFn = unsafe extern "C" fn(usize, i32, *const core::ffi::c_char);

pub(super) type PushLStringFn = unsafe extern "C" fn(usize, *const u8, usize);

pub(crate) type CreateTableFn = unsafe extern "C" fn(usize, u32, u32) -> usize;

pub(super) type Index2AddrFn = unsafe extern "C" fn(usize, i32) -> usize;

pub(crate) type GetFieldFn = unsafe extern "C" fn(usize, i32, *const core::ffi::c_char) -> i32;

pub(crate) type GetMetatableFn = unsafe extern "C" fn(usize, i32) -> bool;

pub(super) type SecCtxGetFn = unsafe extern "C" fn(usize, i32) -> usize;
