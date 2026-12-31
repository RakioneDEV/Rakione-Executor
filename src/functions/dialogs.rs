// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread::JoinHandle;

use crate::core::luau::addrs::LUA_CREATETABLE_ADDR;
use crate::core::luau::stack::{
    lua_arg_string, lua_arg_u32, lua_push_bool, lua_push_nil, lua_push_number, lua_push_string,
    lua_rawseti,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;

enum Picked {
    One(Option<PathBuf>),
    Many(Option<Vec<PathBuf>>),
    Button(u32),
}

static DIALOG: Mutex<(u32, Option<JoinHandle<Picked>>)> = Mutex::new((0, None));

pub(crate) extern "C" fn rk_dialog_start(l: usize) -> i32 {
    let arg = |i| unsafe { lua_arg_string(l, i) };
    let kind = arg(0).unwrap_or_default();
    if !matches!(kind.as_str(), "open" | "openmany" | "folder" | "save" | "message") {
        return unsafe { lua_raise(l, "file dialog: unknown kind") };
    }
    let mut slot = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
    if slot.1.as_ref().is_some_and(|t| !t.is_finished()) {
        unsafe { lua_push_nil(l) };
        return 1;
    }
    if kind == "message" {
        let message = arg(2).unwrap_or_default();
        let title = arg(1).unwrap_or_default();
        let flags = unsafe { lua_arg_u32(l, 4) }.unwrap_or(0);
        return unsafe { start(l, &mut slot, move || Picked::Button(crate::functions::external::message_box(message, title, flags))) };
    }
    let mut dialog = rfd::FileDialog::new();
    if let Some(title) = arg(1).filter(|s| !s.is_empty()) {
        dialog = dialog.set_title(title);
    }
    if let Some(name) = arg(2).filter(|s| !s.is_empty()) {
        dialog = dialog.set_file_name(name);
    }
    let mut i = 3;
    while let (Some(name), Some(extensions)) = (arg(i), arg(i + 1)) {
        dialog = dialog.add_filter(name, &extensions.split(';').collect::<Vec<_>>());
        i += 2;
    }
    unsafe { start(l, &mut slot, move || match kind.as_str() {
        "open" => Picked::One(dialog.pick_file()),
        "openmany" => Picked::Many(dialog.pick_files()),
        "folder" => Picked::One(dialog.pick_folder()),
        _ => Picked::One(dialog.save_file()),
    }) }
}

unsafe fn start(l: usize, slot: &mut (u32, Option<JoinHandle<Picked>>), open: impl FnOnce() -> Picked + Send + 'static) -> i32 {
    let Ok(thread) = std::thread::Builder::new().name("rk-dialog".into()).spawn(open) else {
        return unsafe { lua_raise(l, "file dialog: cannot start a thread") };
    };
    slot.0 = slot.0.wrapping_add(1);
    slot.1 = Some(thread);
    unsafe { lua_push_number(l, f64::from(slot.0)) };
    1
}

pub(crate) extern "C" fn rk_dialog_poll(l: usize) -> i32 {
    let id = unsafe { lua_arg_u32(l, 1) }.unwrap_or(0);
    let done = {
        let mut slot = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
        match &slot.1 {
            Some(t) if slot.0 == id && !t.is_finished() => None,
            Some(_) if slot.0 == id => Some(slot.1.take().and_then(|t| t.join().ok())),
            _ => Some(None),
        }
    };
    let Some(picked) = done else {
        unsafe { lua_push_bool(l, false) };
        return 1;
    };
    let Some(picked) = picked else {
        return unsafe { lua_raise(l, "file dialog: the result was lost") };
    };
    unsafe {
        lua_push_bool(l, true);
        push_picked(l, picked);
    }
    2
}

unsafe fn push_picked(l: usize, picked: Picked) {
    let push_path = |p: &PathBuf| unsafe { lua_push_string(l, p.as_os_str().as_encoded_bytes()) };
    let create = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    match picked {
        Picked::Button(code) => unsafe { lua_push_number(l, f64::from(code)) },
        Picked::One(Some(path)) => push_path(&path),
        Picked::Many(Some(paths)) if create != 0 => unsafe {
            let create: CreateTableFn = std::mem::transmute(create);
            create(l, paths.len() as u32, 0);
            for (i, path) in paths.iter().enumerate() {
                push_path(path);
                lua_rawseti(l, -2, (i + 1) as i32);
            }
        },
        _ => unsafe { lua_push_nil(l) },
    }
}
