// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use regex::bytes::Regex;

use crate::core::luau::addrs::{LUA_CREATETABLE_ADDR, LUA_NEWUSERDATATAGGED_ADDR};
use crate::core::luau::offsets::TT_TABLE;
use crate::core::luau::values::{lua_push_raw, read_value};
use crate::core::luau::vm;
use crate::core::luau::stack::{
    lua_arg_string, lua_arg_u32, lua_index2addr, lua_push_nil, lua_push_number, lua_push_string, lua_rawseti,
};
use crate::core::luau::thunk::lua_raise;
use crate::core::luau::types::CreateTableFn;
use crate::core::workspace::resolve as ws_path;

struct MessageBox {
    child: Child,
    deadline: Option<Instant>,
}

static BOXES: Mutex<Option<HashMap<u32, MessageBox>>> = Mutex::new(None);
static NEXT_BOX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

fn boxes() -> MutexGuard<'static, Option<HashMap<u32, MessageBox>>> {
    BOXES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) extern "C" fn rk_box_open(l: usize) -> i32 {
    let arg = |i| unsafe { lua_arg_string(l, i) }.unwrap_or_default();
    let mut zenity = Command::new("zenity");
    zenity
        .args(["--question", "--switch", "--no-markup", "--width=360"])
        .arg(format!("--title={}", arg(0)))
        .arg(format!("--text={}", arg(1)));
    let mut icon = arg(2);
    if !icon.is_empty() && !icon.starts_with("dialog-") {
        icon = ws_path(&icon).map(|p| p.display().to_string()).unwrap_or_default();
    }
    if !icon.is_empty() {
        zenity.arg(format!("--icon={icon}"));
    }
    let mut i = 4;
    while let Some(button) = unsafe { lua_arg_string(l, i) } {
        zenity.arg(format!("--extra-button={button}"));
        i += 1;
    }
    let spawned = zenity
        .env_remove("LD_PRELOAD")
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(child) = spawned else {
        unsafe { lua_push_nil(l) };
        return 1;
    };
    let seconds: f64 = arg(3).parse().unwrap_or(0.0);
    let deadline = Duration::try_from_secs_f64(seconds)
        .ok()
        .filter(|d| !d.is_zero())
        .and_then(|d| Instant::now().checked_add(d));
    let id = NEXT_BOX.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    boxes().get_or_insert_default().insert(id, MessageBox { child, deadline });
    unsafe { lua_push_number(l, f64::from(id)) };
    1
}

fn end(mut shown: MessageBox) {
    let _ = shown.child.kill();
    let _ = shown.child.wait();
}

pub(crate) extern "C" fn rk_box_poll(l: usize) -> i32 {
    let id = unsafe { lua_arg_u32(l, 1) }.unwrap_or(0);
    let mut slot = boxes();
    let boxes = slot.get_or_insert_default();
    let choice = match boxes.get_mut(&id) {
        None => Some("ForceClosed".into()),
        Some(shown) => match shown.child.try_wait() {
            Ok(None) if shown.deadline.is_some_and(|d| Instant::now() >= d) => Some("TimedOut".into()),
            Ok(None) => None,
            _ => {
                let mut out = String::new();
                if let Some(mut pipe) = shown.child.stdout.take() {
                    let _ = pipe.read_to_string(&mut out);
                }
                let out = out.trim_end_matches('\n');
                Some(if out.is_empty() { "Closed".into() } else { out.to_owned() })
            }
        },
    };
    let Some(choice) = choice else {
        unsafe { lua_push_nil(l) };
        return 1;
    };
    if let Some(shown) = boxes.remove(&id) {
        end(shown);
    }
    unsafe { lua_push_string(l, choice.as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_box_close(l: usize) -> i32 {
    let id = unsafe { lua_arg_u32(l, 1) }.unwrap_or(0);
    if let Some(shown) = boxes().get_or_insert_default().remove(&id) {
        end(shown);
    }
    0
}

pub(crate) extern "C" fn rk_standin(l: usize) -> i32 {
    let new = LUA_NEWUSERDATATAGGED_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        if new == 0 || vm::type_tag(l, 1) != Some(TT_TABLE) {
            return lua_raise(l, "stand-in: unavailable");
        }
        let new: unsafe extern "C" fn(usize, usize, i32) -> *mut u8 = std::mem::transmute(new);
        new(l, 1, 0);
        let metatable = read_value(lua_index2addr(l, 1));
        lua_push_raw(l, metatable);
        if !vm::set_metatable(l, -2) {
            return lua_raise(l, "stand-in: cannot set the metatable");
        }
    }
    1
}

fn regex(pattern: &str) -> Result<Regex, String> {
    static CACHE: Mutex<Option<HashMap<String, Regex>>> = Mutex::new(None);
    let mut slot = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = slot.get_or_insert_default();
    if let Some(found) = cache.get(pattern) {
        return Ok(found.clone());
    }
    let compiled = Regex::new(pattern).map_err(|e| format!("Regex: {e}"))?;
    if cache.len() >= 256 {
        cache.clear();
    }
    cache.insert(pattern.to_owned(), compiled.clone());
    Ok(compiled)
}

pub(crate) extern "C" fn rk_regex_match(l: usize) -> i32 {
    let (Some(pattern), Some(text)) = (unsafe { (lua_arg_string(l, 0), lua_arg_string(l, 1)) }) else {
        return unsafe { lua_raise(l, "Regex: pattern and text expected") };
    };
    let regex = match regex(&pattern) {
        Ok(r) => r,
        Err(e) => return unsafe { lua_raise(l, &e) },
    };
    let create = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let Some(found) = regex.captures(text.as_bytes()).filter(|_| create != 0) else {
        unsafe { lua_push_nil(l) };
        return 1;
    };
    unsafe {
        let create: CreateTableFn = std::mem::transmute(create);
        create(l, found.len() as u32, 0);
        for (i, group) in found.iter().enumerate() {
            lua_push_string(l, group.map_or(b"", |g| g.as_bytes()));
            lua_rawseti(l, -2, (i + 1) as i32);
        }
    }
    1
}

pub(crate) extern "C" fn rk_regex_replace(l: usize) -> i32 {
    let arg = |i| unsafe { lua_arg_string(l, i) };
    let (Some(pattern), Some(text), Some(with)) = (arg(0), arg(1), arg(2)) else {
        return unsafe { lua_raise(l, "Regex: pattern, text and replacement expected") };
    };
    match regex(&pattern) {
        Ok(r) => unsafe { lua_push_string(l, &r.replace_all(text.as_bytes(), with.as_bytes())) },
        Err(e) => return unsafe { lua_raise(l, &e) },
    }
    1
}

pub(crate) extern "C" fn rk_regex_escape(l: usize) -> i32 {
    let Some(text) = (unsafe { lua_arg_string(l, 0) }) else {
        return unsafe { lua_raise(l, "Regex.Escape: string expected") };
    };
    unsafe { lua_push_string(l, regex::escape(&text).as_bytes()) };
    1
}

static WATCHERS: Mutex<Option<HashMap<u32, std::fs::File>>> = Mutex::new(None);

fn watchers() -> MutexGuard<'static, Option<HashMap<u32, std::fs::File>>> {
    WATCHERS.lock().unwrap_or_else(|e| e.into_inner())
}

fn watch(folder: &std::path::Path) -> std::io::Result<std::fs::File> {
    let path = std::ffi::CString::new(folder.as_os_str().as_encoded_bytes())?;
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let mask = libc::IN_CLOSE_WRITE | libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO;
    if unsafe { libc::inotify_add_watch(fd, path.as_ptr(), mask) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(file)
}

pub(crate) extern "C" fn rk_watch_open(l: usize) -> i32 {
    let folder = unsafe { lua_arg_string(l, 0) };
    let Some(folder) = folder.and_then(|f| ws_path(&f)).filter(|p| p.is_dir()) else {
        return unsafe { lua_raise(l, "DirectoryWatcher: folder does not exist") };
    };
    match watch(&folder) {
        Ok(file) => {
            let id = NEXT_BOX.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            watchers().get_or_insert_default().insert(id, file);
            unsafe { lua_push_number(l, f64::from(id)) };
            1
        }
        Err(e) => unsafe { lua_raise(l, &format!("DirectoryWatcher: {e}")) },
    }
}

fn event_names(mut events: &[u8], names: &mut Vec<Vec<u8>>) {
    while events.len() >= 16 {
        let len = u32::from_ne_bytes([events[12], events[13], events[14], events[15]]) as usize;
        let Some(name) = events.get(16..16 + len) else { return };
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_vec());
        }
        events = &events[16 + len..];
    }
}

pub(crate) extern "C" fn rk_watch_read(l: usize) -> i32 {
    let id = unsafe { lua_arg_u32(l, 1) }.unwrap_or(0);
    let mut slot = watchers();
    let Some(file) = slot.get_or_insert_default().get_mut(&id) else {
        unsafe { lua_push_nil(l) };
        return 1;
    };
    let mut names = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(read @ 1..) = file.read(&mut buffer) {
        event_names(&buffer[..read], &mut names);
    }
    unsafe { lua_push_string(l, &names.join(&b'\n')) };
    1
}

pub(crate) extern "C" fn rk_watch_close(l: usize) -> i32 {
    let id = unsafe { lua_arg_u32(l, 1) }.unwrap_or(0);
    watchers().get_or_insert_default().remove(&id);
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn inotify_names_are_read_once_each() {
        let mut events = Vec::new();
        for name in [&b"a.txt\0\0\0"[..], b"a.txt\0\0\0"] {
            events.extend_from_slice(&[0; 12]);
            events.extend_from_slice(&(name.len() as u32).to_ne_bytes());
            events.extend_from_slice(name);
        }
        let mut names = Vec::new();
        super::event_names(&events, &mut names);
        assert_eq!(names, [b"a.txt".to_vec()]);
    }
}
