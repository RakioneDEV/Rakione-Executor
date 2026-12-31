// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::state::{CClosure, LClosure, LuaState, Proto, Table, ThreadExtra};
use std::mem::offset_of;

pub(crate) const LUA_GLOBALSINDEX: i32 = -10002;

pub(super) const MARKED: usize = offset_of!(LuaState, marked);

pub(crate) const L_GLOBAL: usize = offset_of!(LuaState, global);

pub(crate) const L_EXTRA: usize = offset_of!(LuaState, extra);

pub(crate) const X_CAPS: usize = offset_of!(ThreadExtra, caps);

pub(crate) const X_IDENTITY: usize = offset_of!(ThreadExtra, identity);

pub(crate) const X_SCRIPT: usize = offset_of!(ThreadExtra, script);

pub(crate) const CL_STACKSIZE: usize = offset_of!(LClosure, stacksize);

pub(crate) const CL_NUPS: usize = offset_of!(LClosure, nupvalues);

pub(super) const CL_PRELOAD: usize = offset_of!(LClosure, preload);

pub(crate) const C_FUNCTION: usize = offset_of!(CClosure, f);

pub(crate) const C_CONT: usize = offset_of!(CClosure, cont);

pub(crate) const C_DEBUGNAME: usize = offset_of!(CClosure, debugname);

pub(super) const T_LSIZENODE: usize = offset_of!(Table, lsizenode);

pub(crate) const T_FLAGS: usize = offset_of!(Table, flags);

pub(crate) const T_TMCACHE: usize = offset_of!(Table, tmcache);

pub(super) const T_SIZEARRAY: usize = offset_of!(Table, sizearray);

pub(super) const T_NODE: usize = offset_of!(Table, node);

pub(crate) const T_ARRAY: usize = offset_of!(Table, array);

pub(crate) const T_METATABLE: usize = offset_of!(Table, metatable);

pub(crate) const P_NUMPARAMS: usize = offset_of!(Proto, numparams);

pub(crate) const P_IS_VARARG: usize = offset_of!(Proto, is_vararg);

pub(crate) const P_DEBUGNAME: usize = offset_of!(Proto, debugname);

pub(crate) const P_SOURCE: usize = offset_of!(Proto, source);

pub(crate) const P_LINEDEFINED: usize = offset_of!(Proto, linedefined);

pub(crate) const P_K: usize = offset_of!(Proto, k);

pub(crate) const P_CODE: usize = offset_of!(Proto, code);

pub(crate) const P_P: usize = offset_of!(Proto, p);

pub(crate) const P_SIZEP: usize = offset_of!(Proto, sizep);

pub(crate) const P_SIZEK: usize = offset_of!(Proto, sizek);

pub(crate) const P_SIZECODE: usize = offset_of!(Proto, sizecode);

pub(crate) const MAX_GC_RESULTS: usize = 8_000_000;

pub(crate) const TT_TABLE: u32 = 6;

pub(crate) const TT_FUNCTION: u32 = 7;

pub(crate) const TT_STRING: u32 = 5;

pub(crate) const TT_USERDATA: u32 = 8;

pub(crate) const TT_CLASS: u32 = 11;

pub(crate) const TT_LAST_VALUE: u32 = 12;

pub(crate) const TT_PROTO: u32 = 14;

pub(crate) const TT_UPVAL: u32 = 15;

pub(super) const OP_DUPTABLE: u32 = 0xd7;

pub(crate) const LUA_REGISTRYINDEX: i32 = -10000;

pub(crate) const TABLE_SAFEENV: usize = offset_of!(Table, safeenv);
