// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{PACKET_DATA, PACKET_LENGTH, RAKNET_ADDRESS_LEN, RAKPEER_HANDLER, RAKPEER_VT_DEALLOCATE, RAKPEER_VT_HANDLE, RAKPEER_VT_PUMP, RAKPEER_VT_SEND, RAKPEER_VT_SEND_LOOPBACK, RAKPEER_VT_SEND_SHARED, RAKPEER_VT_SEND_STREAM};
use crate::core::luau::offsets::{RVA_RAKNET_SEND, RVA_RAKNET_TRANSPORT};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::core::luau::addrs::RAKPEER_SEND_ADDR;
use crate::core::luau::peek::{read_bytes, sig_rd};
use crate::core::luau::stack::{lua_arg_bytes, lua_push_nil, lua_push_number, lua_push_string};
use crate::core::luau::thunk::lua_raise;
use crate::functions::drawing::gles_overlay::write_slot;

const SEND: usize = RAKPEER_VT_SEND;
const SEND_LOOPBACK: usize = RAKPEER_VT_SEND_LOOPBACK;
const SEND_STREAM: usize = RAKPEER_VT_SEND_STREAM;
const SEND_SHARED: usize = RAKPEER_VT_SEND_SHARED;
const PUMP: usize = RAKPEER_VT_PUMP;
const DEALLOCATE: usize = RAKPEER_VT_DEALLOCATE;
const HANDLE: usize = RAKPEER_VT_HANDLE;
const PEER_HANDLER: usize = RAKPEER_HANDLER;
const ADDRESS_LEN: usize = RAKNET_ADDRESS_LEN;

type SendFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize, usize) -> u32;
type HandleFn = unsafe extern "C" fn(usize, usize) -> usize;

static ORIGINAL_SEND: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_STREAM: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SHARED: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_PUMP: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_HANDLE: AtomicUsize = AtomicUsize::new(0);
static HANDLER_TABLE: AtomicUsize = AtomicUsize::new(0);
static PEER: AtomicUsize = AtomicUsize::new(0);
static LISTENING: AtomicBool = AtomicBool::new(false);

struct State {
    route: Option<(usize, usize, usize, [u8; ADDRESS_LEN])>,
    packets: VecDeque<(bool, Vec<u8>)>,
    injected: Vec<Vec<u8>>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: Mutex<State> = Mutex::new(State { route: None, packets: VecDeque::new(), injected: Vec::new() });
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    static SENDING: Cell<bool> = const { Cell::new(false) };
}

fn record(incoming: bool, data: Vec<u8>) {
    if LISTENING.load(Ordering::Relaxed) {
        let mut state = state();
        if state.packets.len() < 1024 {
            state.packets.push_back((incoming, data));
        }
    }
}

unsafe fn sent(peer: usize, data: Option<Vec<u8>>, args: [usize; 5]) {
    let [priority, reliability, channel, address, broadcast] = args;
    PEER.store(peer, Ordering::Release);
    hook_handler(peer);
    if broadcast as u8 == 0 {
        if let Some(address) = read_bytes(address, ADDRESS_LEN).and_then(|a| a.try_into().ok()) {
            state().route = Some((priority, reliability, channel, address));
        }
    }
    if let Some(data) = data {
        record(false, data);
    }
}

unsafe extern "C" fn send(this: usize, data: usize, len: usize, priority: usize, reliability: usize, channel: usize, address: usize, broadcast: usize, receipt: usize) -> u32 {
    let original: SendFn = std::mem::transmute(ORIGINAL_SEND.load(Ordering::Acquire));
    if !SENDING.with(Cell::get) {
        sent(this, read_bytes(data, (len as u32).min(1 << 20) as usize), [priority, reliability, channel, address, broadcast]);
    }
    original(this, data, len, priority, reliability, channel, address, broadcast, receipt)
}

unsafe fn stream_data(stream: usize) -> Option<Vec<u8>> {
    let method = |slot: usize| sig_rd(sig_rd(stream)? + slot * 8).filter(|&f| f != 0);
    let data: unsafe extern "C" fn(usize) -> usize = std::mem::transmute(method(2)?);
    let len: unsafe extern "C" fn(usize) -> u32 = std::mem::transmute(method(3)?);
    read_bytes(data(stream), len(stream).min(1 << 20) as usize)
}

unsafe fn forward_stream(original: &AtomicUsize, data: Option<Vec<u8>>, args: [usize; 9]) -> u32 {
    let original: SendFn = std::mem::transmute(original.load(Ordering::Acquire));
    let [this, stream, priority, reliability, channel, address, broadcast, receipt, extra] = args;
    if !SENDING.with(Cell::get) {
        sent(this, data, [priority, reliability, channel, address, broadcast]);
    }
    let nested = SENDING.with(|s| s.replace(true));
    let receipt = original(this, stream, priority, reliability, channel, address, broadcast, receipt, extra);
    SENDING.with(|s| s.set(nested));
    receipt
}

unsafe extern "C" fn send_stream(this: usize, stream: usize, priority: usize, reliability: usize, channel: usize, address: usize, broadcast: usize, receipt: usize, extra: usize) -> u32 {
    forward_stream(&ORIGINAL_STREAM, stream_data(stream), [this, stream, priority, reliability, channel, address, broadcast, receipt, extra])
}

unsafe extern "C" fn send_shared(this: usize, stream: usize, priority: usize, reliability: usize, channel: usize, address: usize, broadcast: usize, receipt: usize, extra: usize) -> u32 {
    let data = sig_rd(stream).and_then(|s| stream_data(s));
    forward_stream(&ORIGINAL_SHARED, data, [this, stream, priority, reliability, channel, address, broadcast, receipt, extra])
}

unsafe extern "C" fn pump(peer: usize, flag: usize) -> usize {
    let original: HandleFn = std::mem::transmute(ORIGINAL_PUMP.load(Ordering::Acquire));
    if PEER.swap(peer, Ordering::AcqRel) != peer {
        crate::core::logging::log!(&format!("raknet: peer at {peer:#x}"));
    }
    hook_handler(peer);
    original(peer, flag)
}

unsafe extern "C" fn handle(handler: usize, packet: usize) -> usize {
    let original: HandleFn = std::mem::transmute(ORIGINAL_HANDLE.load(Ordering::Acquire));
    let len = sig_rd(packet + PACKET_LENGTH).unwrap_or(0) as u32;
    let data = sig_rd(packet + PACKET_DATA).and_then(|d| read_bytes(d, len.min(1 << 20) as usize));
    if let Some(data) = data {
        record(true, data.clone());
        let ours = {
            let mut state = state();
            state.injected.iter().position(|i| *i == data).map(|at| state.injected.remove(at))
        };
        let peer = PEER.load(Ordering::Acquire);
        if let Some(deallocate) = ours.and_then(|_| sig_rd(sig_rd(peer)? + DEALLOCATE * 8)) {
            let deallocate: unsafe extern "C" fn(usize, usize) = std::mem::transmute(deallocate);
            deallocate(peer, packet);
            return 2;
        }
    }
    original(handler, packet)
}

unsafe fn swap(table: usize, slot: usize, hook: usize, original: &AtomicUsize) -> Result<(), String> {
    let at = table + slot * 8;
    let current = sig_rd(at).ok_or("vtable unreadable")?;
    if current != hook {
        original.store(current, Ordering::Release);
        write_slot(at, hook)?;
    }
    Ok(())
}

unsafe fn hook_handler(peer: usize) {
    let Some(table) = sig_rd(peer + PEER_HANDLER).filter(|&h| h != 0).and_then(sig_rd) else { return };
    if HANDLER_TABLE.swap(table, Ordering::AcqRel) != table {
        if let Err(e) = swap(table, HANDLE, handle as *const () as usize, &ORIGINAL_HANDLE) {
            crate::core::logging::log!(&format!("raknet: incoming hook failed: {e}"));
        }
    }
}

static RANGES: std::sync::OnceLock<Vec<(usize, usize)>> = std::sync::OnceLock::new();

pub(crate) fn set_ranges(ranges: Vec<(usize, usize)>) {
    let _ = RANGES.set(ranges);
}

fn is_rakpeer(table: usize) -> bool {
    const NAME: &[u8] = b"N6RakNet7RakPeerE\0";
    let name = sig_rd(table - 8).and_then(|info| sig_rd(info + 8));
    name.and_then(|name| read_bytes(name, NAME.len())).is_some_and(|n| n == NAME)
}

fn find_vtable(send: usize) -> Option<usize> {
    for &(start, end) in RANGES.get()? {
        let words = unsafe { std::slice::from_raw_parts(start as *const usize, (end - start) / 8) };
        let table = words.iter().enumerate().filter(|&(_, &w)| w == send).find_map(|(at, _)| {
            (start + at * 8).checked_sub(SEND * 8).filter(|&t| is_rakpeer(t))
        });
        if table.is_some() {
            return table;
        }
    }
    None
}

fn install() -> Result<(), String> {
    static INSTALLED: Mutex<bool> = Mutex::new(false);
    if !crate::functions::scripts::decompile::settings_have("raknet=true") {
        return Err("raknet is not enabled (turn it on in Settings)".into());
    }
    let mut installed = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    if *installed {
        return Ok(());
    }
    let address = RAKPEER_SEND_ADDR.load(Ordering::Relaxed);
    let table = Some(address).filter(|&a| a != 0).and_then(find_vtable).ok_or("raknet: RakPeer not found in this Roblox version")?;
    unsafe {
        swap(table, SEND, send as *const () as usize, &ORIGINAL_SEND)?;
        swap(table, SEND_STREAM, send_stream as *const () as usize, &ORIGINAL_STREAM)?;
        swap(table, SEND_SHARED, send_shared as *const () as usize, &ORIGINAL_SHARED)?;
        swap(table, PUMP, pump as *const () as usize, &ORIGINAL_PUMP)?;
    }
    crate::core::logging::log!(&format!("raknet: hooked the vtable at {table:#x}"));
    *installed = true;
    Ok(())
}

pub(crate) fn force_transport() {
    let base = crate::core::luau::addrs::IMAGE_BASE.load(Ordering::Relaxed);
    if !crate::functions::scripts::decompile::settings_have("raknet=true")
        || RAKPEER_SEND_ADDR.load(Ordering::Relaxed) != base + RVA_RAKNET_SEND
    {
        return;
    }
    std::thread::spawn(move || loop {
        let flag = (base + RVA_RAKNET_TRANSPORT) as *const std::sync::atomic::AtomicU8;
        unsafe { (*flag).store(0, Ordering::Relaxed) };
        std::thread::sleep(std::time::Duration::from_millis(50));
    });
}

pub(crate) extern "C" fn rk_listen(l: usize) -> i32 {
    if let Err(e) = install() {
        return unsafe { lua_raise(l, &e) };
    }
    let on = unsafe { crate::core::luau::stack::lua_arg_bool(l, 0) };
    LISTENING.store(on, Ordering::Relaxed);
    if !on {
        state().packets.clear();
    }
    0
}

pub(crate) extern "C" fn rk_poll(l: usize) -> i32 {
    let packet = state().packets.pop_front();
    unsafe {
        let Some((incoming, data)) = packet else {
            lua_push_nil(l);
            return 1;
        };
        lua_push_number(l, f64::from(u8::from(incoming)));
        lua_push_string(l, &data);
    }
    2
}

pub(crate) extern "C" fn rk_send(l: usize) -> i32 {
    if let Err(e) = install() {
        return unsafe { lua_raise(l, &e) };
    }
    let Some(data) = (unsafe { lua_arg_bytes(l, 0) }).filter(|d| !d.is_empty()) else {
        return unsafe { lua_raise(l, "raknet: data expected") };
    };
    let incoming = unsafe { crate::core::luau::stack::lua_arg_bool(l, 1) };
    let peer = PEER.load(Ordering::Acquire);
    let Some(table) = sig_rd(peer).filter(|_| peer != 0) else {
        return unsafe { lua_raise(l, "raknet: not connected yet") };
    };
    unsafe {
        if incoming {
            let Some(loopback) = sig_rd(table + SEND_LOOPBACK * 8) else {
                return lua_raise(l, "raknet: vtable unreadable");
            };
            let loopback: unsafe extern "C" fn(usize, *const u8, i32) = std::mem::transmute(loopback);
            state().injected.push(data.clone());
            loopback(peer, data.as_ptr(), data.len() as i32);
        } else {
            let Some((priority, reliability, channel, address)) = state().route else {
                return lua_raise(l, "raknet: no packet has been sent to the server yet");
            };
            send(peer, data.as_ptr() as usize, data.len(), priority, reliability, channel, address.as_ptr() as usize, 0, 0);
        }
    }
    0
}
