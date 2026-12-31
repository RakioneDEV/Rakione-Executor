// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::core::boot::image::Image;
use crate::core::boot::resolve::resolve_one;
use crate::core::hooks::memory::detour;
use crate::core::logging::log;

use crate::core::luau::stack::{lua_arg_string, lua_arg_u32, lua_index2addr, lua_push_bool};
use crate::core::luau::thunk::lua_raise;
use crate::functions::sdl::{self, Event};

const KEY_DOWN: u32 = 0x300;
const MOUSE_MOTION: u32 = 0x400;
const MOUSE_DOWN: u32 = 0x401;
const MOUSE_WHEEL: u32 = 0x403;

static MOUSE: Mutex<Option<(f32, f32)>> = Mutex::new(None);

const STAND_IN: u32 = 117;
const STAND_IN_SDL: u32 = 103;
const F13: u32 = 104;
const KEY_CODE_F13: u32 = 294;

static PASS_KEY: AtomicUsize = AtomicUsize::new(0);

fn pending() -> MutexGuard<'static, VecDeque<u32>> {
    static PENDING: Mutex<VecDeque<u32>> = Mutex::new(VecDeque::new());
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn pass_key(service: usize, name: usize, down: usize, scancode: usize, keycode: usize, repeat: usize) -> usize {
    let original: unsafe extern "C" fn(usize, usize, usize, usize, usize, usize) -> usize =
        std::mem::transmute(PASS_KEY.load(Ordering::Acquire));
    let renamed = (scancode as u32 == STAND_IN_SDL).then(|| pending().pop_front()).flatten();
    let (scancode, keycode) = renamed.map_or((scancode, keycode), |k| (k as usize, (KEY_CODE_F13 + k - F13) as usize));
    original(service, name, down, scancode, keycode, repeat)
}

pub(crate) fn install(img: &Image) {
    let result = resolve_one(img, &crate::core::roblox::sigs::PASS_KEY)
        .map_err(|_| "Roblox's key input not found".to_owned())
        .and_then(|addr| unsafe { detour(addr, pass_key as *const () as usize, &PASS_KEY) });
    if let Err(e) = result {
        log!(&format!("F13 to F24: {e}"));
    }
}

fn sdl_key(vk: u32) -> Option<(u32, u32)> {
    const SCANCODE_ONLY: u32 = 1 << 30;
    let named = |scancode: u32| (scancode, SCANCODE_ONLY | scancode);
    Some(match vk {
        0x41..=0x5a => (4 + vk - 0x41, vk + 0x20),
        0x31..=0x39 => (30 + vk - 0x31, vk),
        0x30 => (39, vk),
        0x08 => (42, 8),
        0x09 => (43, 9),
        0x0d => (40, 13),
        0x1b => (41, 27),
        0x20 => (44, 32),
        0x2e => (76, 127),
        0x10 => named(225),
        0x11 => named(224),
        0x12 => named(226),
        0x25 => named(80),
        0x26 => named(82),
        0x27 => named(79),
        0x28 => named(81),
        0x70..=0x7b => named(58 + vk - 0x70),
        0x7c..=0x87 => named(STAND_IN),
        _ => return None,
    })
}

fn send(event: Event) -> Result<(), String> {
    event.push().then_some(()).ok_or_else(|| "SDL did not accept the event".into())
}

fn window() -> Result<(u32, i32, i32), String> {
    sdl::window().ok_or_else(|| "the Roblox window was not found".into())
}

fn get_key(l: usize) -> Result<u32, String> {
    if let Some(vk) = unsafe { lua_arg_u32(l, 1) } {
        return Ok(vk);
    }
    let name = unsafe { lua_arg_string(l, 0) }.ok_or("key code expected")?;
    let normalized = name.trim().to_ascii_uppercase();
    let vk = if normalized.len() == 1 {
        normalized.as_bytes()[0] as u32
    } else {
        match normalized.as_str() {
            "BACKSPACE" => 0x08, "TAB" => 0x09, "ENTER" | "RETURN" => 0x0d,
            "SHIFT" => 0x10, "CTRL" | "CONTROL" => 0x11, "ALT" => 0x12,
            "ESC" | "ESCAPE" => 0x1b, "SPACE" => 0x20,
            "LEFT" => 0x25, "UP" => 0x26, "RIGHT" => 0x27, "DOWN" => 0x28,
            "DELETE" => 0x2e,
            _ if normalized.starts_with('F') => normalized[1..].parse::<u32>().ok()
                .filter(|n| (1..=12).contains(n)).map(|n| 0x6f + n)
                .ok_or_else(|| format!("unsupported key {name}"))?,
            _ => return Err(format!("unsupported key {name}")),
        }
    };
    Ok(vk)
}

fn send_key(vk: u32, down: bool) -> Result<(), String> {
    let (scancode, keycode) = sdl_key(vk).ok_or_else(|| format!("unsupported virtual key code {vk}"))?;
    let mut event = Event::new(KEY_DOWN + u32::from(!down), window()?.0);
    event.put(24, &scancode.to_ne_bytes());
    event.put(28, &keycode.to_ne_bytes());
    event.put(36, &[u8::from(down)]);
    if (0x7c..=0x87).contains(&vk) {
        if PASS_KEY.load(Ordering::Acquire) == 0 {
            return Err("F13 to F24 are unavailable in this Roblox version".into());
        }
        pending().push_back(F13 + vk - 0x7c);
    }
    send(event)
}

fn key_event(l: usize, down: bool) -> i32 {
    match get_key(l).and_then(|vk| send_key(vk, down)) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("input: {e}")) },
    }
}

pub(crate) extern "C" fn rk_keypress(l: usize) -> i32 { key_event(l, true) }
pub(crate) extern "C" fn rk_keyrelease(l: usize) -> i32 { key_event(l, false) }
pub(crate) extern "C" fn rk_keyclick(l: usize) -> i32 {
    match get_key(l).and_then(|vk| send_key(vk, true).and_then(|()| send_key(vk, false))) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("keyclick: {e}")) },
    }
}
pub(crate) extern "C" fn rk_keytap(l: usize) -> i32 { rk_keyclick(l) }

fn mouse_position(width: i32, height: i32) -> (f32, f32) {
    MOUSE.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or((width as f32 / 2.0, height as f32 / 2.0))
}

fn send_button(button: u8, down: bool) -> Result<(), String> {
    let (id, width, height) = window()?;
    let (x, y) = mouse_position(width, height);
    let mut event = Event::new(MOUSE_DOWN + u32::from(!down), id);
    event.put(24, &[button, u8::from(down), 1]);
    event.put(28, &x.to_ne_bytes());
    event.put(32, &y.to_ne_bytes());
    send(event)
}

fn mouse_button(l: usize, button: u8, down: Option<bool>) -> i32 {
    let sent = match down {
        Some(down) => send_button(button, down),
        None => send_button(button, true).and_then(|()| send_button(button, false)),
    };
    match sent {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("mouse input: {e}")) },
    }
}
pub(crate) extern "C" fn rk_mouse1click(l: usize) -> i32 { mouse_button(l, 1, None) }
pub(crate) extern "C" fn rk_mouse1press(l: usize) -> i32 { mouse_button(l, 1, Some(true)) }
pub(crate) extern "C" fn rk_mouse1release(l: usize) -> i32 { mouse_button(l, 1, Some(false)) }
pub(crate) extern "C" fn rk_mouse2click(l: usize) -> i32 { mouse_button(l, 3, None) }
pub(crate) extern "C" fn rk_mouse2press(l: usize) -> i32 { mouse_button(l, 3, Some(true)) }
pub(crate) extern "C" fn rk_mouse2release(l: usize) -> i32 { mouse_button(l, 3, Some(false)) }

unsafe fn integer_arg(l: usize, idx: i32) -> Option<i32> {
    let tv = lua_index2addr(l, idx);
    if tv == 0 { return None; }
    match *((tv + 12) as *const u32) {
        3 => Some((*(tv as *const f64)) as i32),
        4 => Some(*(tv as *const i32)),
        _ => None,
    }
}

fn send_motion(x: i32, y: i32, absolute: bool) -> Result<(), String> {
    let (id, width, height) = window()?;
    let (from_x, from_y) = mouse_position(width, height);
    let (x, y) = if absolute { (x as f32, y as f32) } else { (from_x + x as f32, from_y + y as f32) };
    *MOUSE.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y));
    let mut event = Event::new(MOUSE_MOTION, id);
    for (at, value) in [(28, x), (32, y), (36, x - from_x), (40, y - from_y)] {
        event.put(at, &value.to_ne_bytes());
    }
    send(event)
}

fn move_mouse(l: usize, absolute: bool) -> i32 {
    let Some(x) = (unsafe { integer_arg(l, 1) }) else { return unsafe { lua_raise(l, "mousemove: numeric x expected") } };
    let Some(y) = (unsafe { integer_arg(l, 2) }) else { return unsafe { lua_raise(l, "mousemove: numeric y expected") } };
    if absolute && (x < 0 || y < 0) { return unsafe { lua_raise(l, "mousemoveabs: coordinates must be non-negative") }; }
    match send_motion(x, y, absolute) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("mousemove: {e}")) },
    }
}
pub(crate) extern "C" fn rk_mousemoverel(l: usize) -> i32 { move_mouse(l, false) }
pub(crate) extern "C" fn rk_mousemoveabs(l: usize) -> i32 { move_mouse(l, true) }

fn send_wheel(x: i32, y: i32) -> Result<(), String> {
    let (id, width, height) = window()?;
    let (mouse_x, mouse_y) = mouse_position(width, height);
    let mut event = Event::new(MOUSE_WHEEL, id);
    let (notches_x, notches_y) = (x as f32 / 120.0, y as f32 / 120.0);
    for (at, value) in [(24, notches_x), (28, notches_y), (36, mouse_x), (40, mouse_y)] {
        event.put(at, &value.to_ne_bytes());
    }
    event.put(44, &(notches_x as i32).to_ne_bytes());
    event.put(48, &(notches_y as i32).to_ne_bytes());
    send(event)
}

pub(crate) extern "C" fn rk_mousescroll(l: usize) -> i32 {
    let Some(y) = (unsafe { integer_arg(l, 1) }) else {
        return unsafe { lua_raise(l, "mousescroll: numeric amount expected") };
    };
    let x = unsafe { integer_arg(l, 2) }.unwrap_or(0);
    match send_wheel(x, y) {
        Ok(()) => 0,
        Err(e) => unsafe { lua_raise(l, &format!("mousescroll: {e}")) },
    }
}

pub(crate) extern "C" fn rk_isrbxactive(l: usize) -> i32 {
    unsafe { lua_push_bool(l, sdl::focused().unwrap_or(true)) };
    1
}
