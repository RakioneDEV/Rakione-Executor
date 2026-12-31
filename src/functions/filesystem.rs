// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::exec::blob::{FULL_PROTO_CAPS, grant_proto_caps};
use crate::core::logging::tell;
use crate::core::luau::addrs::{LUAU_LOAD_ADDR, LUA_CREATETABLE_ADDR};
use crate::core::luau::stack::{
    lua_arg_bool, lua_arg_bytes, lua_arg_string, lua_push_bool, lua_push_nil, lua_push_string,
    lua_rawseti, read_error_string, top_slot,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::{CreateTableFn, LuauLoadFn};
use crate::functions::crypt::api::hash_hex;

use crate::core::workspace::{resolve as ws_path, root as workspace_root};

pub(super) extern "C" fn rk_readfile(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    match ws_path(&path).and_then(|p| std::fs::read(p).ok()) {
        Some(data) => unsafe { lua_push_string(l, &data) },
        None => return unsafe { lua_raise(l, &format!("readfile: file does not exist: {path}")) },
    }
    1
}

pub(crate) use crate::core::workspace::write_path as ws_write_path;

pub(super) extern "C" fn rk_writefile(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let target = match ws_write_path(&path) {
        Ok(p) => p,
        Err(reason) => {
            tell(&format!("writefile: refused {reason}"));
            return unsafe { lua_raise(l, &format!("writefile: {reason}")) };
        }
    };
    let content = unsafe { lua_arg_bytes(l, 1) }.unwrap_or_default();
    if let Some(parent) = target.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return unsafe { lua_raise(l, &format!("writefile: cannot create parent: {e}")) };
        }
    }
    std::fs::write(target, content).map_or_else(
        |e| unsafe { lua_raise(l, &format!("writefile: {e}")) },
        |_| 0,
    )
}

pub(super) extern "C" fn rk_appendfile(l: usize) -> i32 {
    use std::io::Write;
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let target = match ws_write_path(&path) {
        Ok(p) => p,
        Err(reason) => {
            tell(&format!("appendfile: refused {reason}"));
            return unsafe { lua_raise(l, &format!("appendfile: {reason}")) };
        }
    };
    let content = unsafe { lua_arg_bytes(l, 1) }.unwrap_or_default();
    if let Some(parent) = target.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return unsafe { lua_raise(l, &format!("appendfile: cannot create parent: {e}")) };
        }
    }
    match std::fs::OpenOptions::new().create(true).append(true).open(target).and_then(|mut f| f.write_all(&content)) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("appendfile: {e}")) },
    }
}

pub(super) extern "C" fn rk_isfile(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let ok = ws_path(&path).map(|p| p.is_file()).unwrap_or(false);
    unsafe { lua_push_bool(l, ok) };
    1
}

pub(super) extern "C" fn rk_isfolder(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let ok = ws_path(&path).map(|p| p.is_dir()).unwrap_or(false);
    unsafe { lua_push_bool(l, ok) };
    1
}

pub(super) extern "C" fn rk_makefolder(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let Some(p) = ws_path(&path) else {
        return unsafe { lua_raise(l, &format!("makefolder: invalid workspace path '{path}'")) };
    };
    if let Err(e) = std::fs::create_dir_all(p) {
        return unsafe { lua_raise(l, &format!("makefolder: {e}")) };
    }
    0
}

pub(super) extern "C" fn rk_delfolder(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let Some(p) = ws_path(&path) else {
        return unsafe { lua_raise(l, &format!("delfolder: invalid workspace path '{path}'")) };
    };
    if p == workspace_root() {
        return unsafe { lua_raise(l, "delfolder: refusing to delete the workspace root") };
    }
    if let Err(e) = std::fs::remove_dir_all(p) {
        return unsafe { lua_raise(l, &format!("delfolder: {e}")) };
    }
    0
}

pub(super) extern "C" fn rk_delfile(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let Some(p) = ws_path(&path) else {
        return unsafe { lua_raise(l, &format!("delfile: invalid workspace path '{path}'")) };
    };
    if let Err(e) = std::fs::remove_file(p) {
        return unsafe { lua_raise(l, &format!("delfile: {e}")) };
    }
    0
}

pub(super) extern "C" fn rk_loadfile(l: usize) -> i32 {
    let path = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let src = match ws_path(&path).and_then(|p| std::fs::read(p).ok()) {
        Some(s) => s,
        None => {
            unsafe {
                lua_push_nil(l);
                lua_push_string(l, format!("loadfile: cannot read '{path}'").as_bytes());
            }
            return 2;
        }
    };
    match crate::core::luau::compiler::compile_bytes(&src) {
        Ok(blob) => {
            let load = LUAU_LOAD_ADDR.load(std::sync::atomic::Ordering::Relaxed);
            if load == 0 {
                unsafe {
                    lua_push_nil(l);
                    lua_push_string(l, b"loadfile: luau_load unavailable");
                }
                return 2;
            }
            let f: LuauLoadFn = unsafe { std::mem::transmute(load) };
            const CN: &[u8] = b"=loadfile\0";
            let r = unsafe { f(l, CN.as_ptr(), blob.as_ptr(), blob.len(), 0) };
            if r == 0 {
                unsafe { grant_proto_caps(l, &FULL_PROTO_CAPS) };
                1
            } else {
                let msg = unsafe { read_error_string(l) }.unwrap_or_else(|| "loadfile error".into());
                unsafe {
                    let top = *top_slot(l);
                    *top_slot(l) = top - 16;
                    lua_push_nil(l);
                    lua_push_string(l, msg.as_bytes());
                }
                2
            }
        }
        Err(e) => {
            unsafe {
                lua_push_nil(l);
                lua_push_string(l, format!("loadfile: {e}").as_bytes());
            }
            2
        }
    }
}

pub(super) extern "C" fn rk_listfiles(l: usize) -> i32 {
    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    if ct == 0 {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    let Some(path) = (unsafe { lua_arg_string(l, 0) }) else {
        return unsafe { lua_raise(l, "listfiles: path must be a string") };
    };
    let root = workspace_root();
    let recursive = unsafe { lua_arg_bool(l, 1) };
    let Some(dir) = ws_path(&path).filter(|d| d.is_dir()) else {
        return unsafe { lua_raise(l, &format!("listfiles: not a folder: {path}")) };
    };
    fn walk(dir: &std::path::Path, root: &std::path::Path, recursive: bool, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            out.push(
                p.strip_prefix(root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| e.file_name().to_string_lossy().into_owned()),
            );
            if recursive && e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                walk(&p, root, recursive, out);
            }
        }
    }
    let mut names: Vec<String> = Vec::new();
    walk(&dir, &root, recursive, &mut names);
    let create: CreateTableFn = unsafe { std::mem::transmute(ct) };
    unsafe {
        create(l, names.len() as u32, 0);
        for (i, name) in names.iter().enumerate() {
            lua_push_string(l, name.as_bytes());
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}

pub(super) extern "C" fn rk_getcustomasset(l: usize) -> i32 {
    match unsafe { lua_arg_string(l, 0) }.ok_or("path expected".to_string()).and_then(|p| publish_asset(&p)) {
        Ok(id) => unsafe {
            lua_push_string(l, id.as_bytes());
            1
        },
        Err(e) => unsafe { lua_raise(l, &format!("getcustomasset: {e}")) },
    }
}

fn publish_asset(path: &str) -> Result<String, String> {
    if std::env::var("MOCKTAIL_ASSET_OVERLAY").is_ok_and(|v| v == "0") {
        return Err("the launcher's asset overlay is turned off".into());
    }
    let overlay = std::env::var("MOCKTAIL_ASSET_OVERLAY_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .ok_or("the launcher did not report its asset overlay folder")?;
    let src = ws_path(path).ok_or("invalid path")?;
    let data = std::fs::read(&src).map_err(|e| format!("cannot read '{path}': {e}"))?;
    let hash = hash_hex(&data, "sha1").ok_or("hashing failed")?;
    let name = match src.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.bytes().all(|b| b.is_ascii_alphanumeric()) => format!("{hash}.{}", ext.to_ascii_lowercase()),
        _ => hash,
    };
    let dir = std::path::Path::new(&overlay).join("content").join("rakione");
    let dst = dir.join(&name);
    if !dst.is_file() {
        let tmp = dir.join(format!("{name}.tmp"));
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&tmp, &data))
            .and_then(|()| std::fs::rename(&tmp, &dst))
            .map_err(|e| format!("cannot write the asset: {e}"))?;
    }
    Ok(format!("rbxasset://rakione/{name}"))
}

unsafe fn move_within(l: usize, name: &str, from: &str, to: &str) -> i32 {
    let Some(source) = ws_path(from).filter(|p| p.is_file()) else {
        return lua_raise(l, &format!("{name}: file does not exist: {from}"));
    };
    let target = match ws_write_path(to) {
        Ok(p) => p,
        Err(reason) => {
            tell(&format!("{name}: refused {reason}"));
            return lua_raise(l, &format!("{name}: {reason}"));
        }
    };
    let parent = target.parent().map_or(Ok(()), std::fs::create_dir_all);
    match parent.and_then(|()| std::fs::rename(source, target)) {
        Ok(()) => 0,
        Err(e) => lua_raise(l, &format!("{name}: {e}")),
    }
}

pub(super) extern "C" fn rk_movefile(l: usize) -> i32 {
    unsafe {
        let (Some(from), Some(to)) = (lua_arg_string(l, 0), lua_arg_string(l, 1)) else {
            return lua_raise(l, "movefile: path and new path expected");
        };
        move_within(l, "movefile", &from, &to)
    }
}

pub(super) extern "C" fn rk_renamefile(l: usize) -> i32 {
    unsafe {
        let (Some(from), Some(new_name)) = (lua_arg_string(l, 0), lua_arg_string(l, 1)) else {
            return lua_raise(l, "renamefile: path and new name expected");
        };
        if new_name.contains(['/', '\\']) || matches!(new_name.as_str(), "" | "." | "..") {
            return lua_raise(l, "renamefile: the new name cannot be a path");
        }
        let to = match from.rfind(['/', '\\']) {
            Some(end) => format!("{}{new_name}", &from[..=end]),
            None => new_name,
        };
        move_within(l, "renamefile", &from, &to)
    }
}
