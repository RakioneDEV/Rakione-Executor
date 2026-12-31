// SPDX-License-Identifier: AGPL-3.0-or-later
use std::ffi::{c_void, CStr};

unsafe fn symbol<F: Copy>(name: &CStr) -> Option<F> {
    let sdl = libc::dlopen(c"libSDL3.so.0".as_ptr(), libc::RTLD_NOLOAD | libc::RTLD_LAZY);
    if sdl.is_null() {
        return None;
    }
    let f = libc::dlsym(sdl, name.as_ptr());
    libc::dlclose(sdl);
    (!f.is_null()).then(|| std::mem::transmute_copy(&f))
}

pub(crate) fn focused() -> Option<bool> {
    unsafe {
        let focus: unsafe extern "C" fn() -> *mut c_void = symbol(c"SDL_GetKeyboardFocus")?;
        Some(!focus().is_null())
    }
}

pub(crate) fn window() -> Option<(u32, i32, i32)> {
    unsafe {
        let list: unsafe extern "C" fn(*mut i32) -> *mut *mut c_void = symbol(c"SDL_GetWindows")?;
        let id: unsafe extern "C" fn(*mut c_void) -> u32 = symbol(c"SDL_GetWindowID")?;
        let size: unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> bool = symbol(c"SDL_GetWindowSize")?;
        let free: unsafe extern "C" fn(*mut c_void) = symbol(c"SDL_free")?;
        let mut count = 0;
        let windows = list(&mut count);
        if windows.is_null() {
            return None;
        }
        let first = (count > 0).then(|| *windows);
        free(windows.cast());
        let (mut w, mut h) = (0, 0);
        let window = first?;
        size(window, &mut w, &mut h);
        Some((id(window), w, h))
    }
}

#[repr(C, align(8))]
pub(crate) struct Event(pub [u8; 128]);

impl Event {
    pub(crate) fn new(kind: u32, window: u32) -> Self {
        let mut event = Event([0; 128]);
        event.put(0, &kind.to_ne_bytes());
        event.put(16, &window.to_ne_bytes());
        event
    }

    pub(crate) fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    pub(crate) fn push(mut self) -> bool {
        unsafe {
            let push: Option<unsafe extern "C" fn(*mut Event) -> bool> = symbol(c"SDL_PushEvent");
            push.is_some_and(|push| push(&mut self))
        }
    }
}
