// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, Once};
use std::time::{Duration, Instant};

use crate::core::luau::vm::{self, CFunction};
use crate::functions::websocket::ws::{Event, WsClient};

const IDLE_LIMIT: Duration = Duration::from_secs(300);
const SWEEP_EVERY: Duration = Duration::from_secs(30);

struct Entry {
    client: WsClient,
    last_used: Instant,
}

static CLIENTS: LazyLock<Mutex<HashMap<u32, Entry>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static SWEEPER: Once = Once::new();

enum Recv {
    Msg(Vec<u8>, bool),
    Empty,
    Closed,
}

fn clients() -> std::sync::MutexGuard<'static, HashMap<u32, Entry>> {
    CLIENTS.lock().unwrap_or_else(|e| e.into_inner())
}

fn sweep_idle(limit: Duration) -> usize {
    let mut g = clients();
    let before = g.len();
    g.retain(|_, e| e.last_used.elapsed() <= limit);
    before - g.len()
}

fn open(url: &str) -> Result<u32, String> {
    let client = WsClient::connect(url).map_err(|e| crate::functions::security::roblox_hosts::told(&e).to_owned())?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    clients().insert(id, Entry { client, last_used: Instant::now() });
    SWEEPER.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(SWEEP_EVERY);
            sweep_idle(IDLE_LIMIT);
        });
    });
    Ok(id)
}

fn send(id: u32, data: Vec<u8>, binary: bool) -> Result<(), &'static str> {
    let mut g = clients();
    let e = g.get_mut(&id).ok_or("WebSocket is closed")?;
    e.last_used = Instant::now();
    let c = &e.client;
    let sent = match String::from_utf8(data) {
        Ok(t) if !binary => c.send_text(&t),
        Ok(t) => c.send_binary(t.as_bytes()),
        Err(e) => c.send_binary(e.as_bytes()),
    };
    sent.map_err(|_| "WebSocket is closed")
}

fn recv(id: u32) -> Recv {
    let mut g = clients();
    let Some(e) = g.get_mut(&id) else { return Recv::Closed };
    e.last_used = Instant::now();
    match e.client.try_recv() {
        Some(Event::Text(t)) => Recv::Msg(t.into_bytes(), false),
        Some(Event::Binary(b)) => Recv::Msg(b, true),
        Some(Event::Closed) => {
            g.remove(&id);
            Recv::Closed
        }
        None => Recv::Empty,
    }
}

fn close(id: u32) {
    clients().remove(&id);
}

unsafe fn self_id(l: usize) -> Option<u32> {
    if vm::type_tag(l, 1)? != 6 {
        return None;
    }
    vm::get_field(l, 1, c"__id")?;
    let id = vm::arg_u32(l, -1);
    vm::pop(l, 1);
    id
}

fn fail(l: usize, msg: &'static str) -> i32 {
    unsafe { vm::raise(l, msg) }
}

const METHODS: &[(&CStr, CFunction)] = &[
    (c"Send", ws_send as CFunction),
    (c"TryRecv", ws_try_recv as CFunction),
    (c"Close", ws_close as CFunction),
];

extern "C" fn ws_connect(l: usize) -> i32 {
    let Some(url) = (unsafe { vm::arg_string(l, 0) }) else {
        return fail(l, "WebSocket.connect: url string expected");
    };
    let id = match open(&url) {
        Ok(id) => id,
        Err(e) => return unsafe { vm::raise(l, &e) },
    };
    let built = unsafe {
        vm::create_table(l, 0, 4) && {
            vm::push_number(l, id as f64);
            vm::set_field(l, -2, c"__id")
        } && METHODS
            .iter()
            .all(|(name, f)| vm::push_cclosure(l, *f, name) && vm::set_field(l, -2, name))
    };
    if !built {
        close(id);
        return fail(l, "WebSocket.connect: VM primitives unavailable");
    }
    1
}

extern "C" fn ws_send(l: usize) -> i32 {
    let Some(id) = (unsafe { self_id(l) }) else {
        return fail(l, "WebSocket:Send: invalid object");
    };
    let Some(data) = (unsafe { vm::arg_bytes(l, 1) }) else {
        return fail(l, "WebSocket:Send: string expected");
    };
    let binary = unsafe { vm::truthy(l, 3) };
    match send(id, data, binary) {
        Ok(()) => 0,
        Err(m) => fail(l, m),
    }
}

extern "C" fn ws_try_recv(l: usize) -> i32 {
    let Some(id) = (unsafe { self_id(l) }) else {
        return fail(l, "WebSocket:TryRecv: invalid object");
    };
    match recv(id) {
        Recv::Msg(data, binary) => unsafe {
            vm::push_string(l, &data);
            vm::push_bool(l, binary);
            2
        },
        Recv::Empty => 0,
        Recv::Closed => unsafe {
            vm::push_nil(l);
            vm::push_string(l, b"closed");
            2
        },
    }
}

extern "C" fn ws_close(l: usize) -> i32 {
    match unsafe { self_id(l) } {
        Some(id) => {
            close(id);
            0
        }
        None => fail(l, "WebSocket:Close: invalid object"),
    }
}

pub(crate) unsafe fn install(l: usize) {
    let ok = vm::create_table(l, 0, 1)
        && vm::push_cclosure(l, ws_connect, c"connect")
        && vm::set_field(l, -2, c"connect")
        && vm::set_field(l, vm::GLOBALS, c"WebSocket");
    if ok {
        static RL: crate::core::logging::RateLimit = crate::core::logging::RateLimit::new();
        RL.log(|| "exec: injected WebSocket library".to_string());
    } else {
        crate::core::logging::log!("exec: WebSocket library skipped (VM primitives unresolved)");
    }
}

#[cfg(test)]
mod tests {
    use crate::core::luau::offsets::{TSTRING_DATA, TSTRING_LEN};
    use super::*;
    use std::ffi::{c_char, CStr};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    type Tv = [u64; 2];
    type Table = Mutex<HashMap<String, Tv>>;
    const NIL: u32 = 0;
    const BOOL: u32 = 1;
    const NUMBER: u32 = 3;
    const TABLE: u32 = 6;
    const STRING: u32 = 5;
    const FUNCTION: u32 = 7;

    const TOP: usize = std::mem::offset_of!(crate::core::roblox::state::LuaState, top) / 8;
    const BASE: usize = std::mem::offset_of!(crate::core::roblox::state::LuaState, base) / 8;

    static GLOBALS_TBL: AtomicUsize = AtomicUsize::new(0);

    fn tv(value: u64, tag: u32) -> Tv {
        [value, (tag as u64) << 32]
    }
    fn tag_of(v: &Tv) -> u32 {
        (v[1] >> 32) as u32
    }
    unsafe fn top(l: usize) -> usize {
        (*(l as *const crate::core::roblox::state::LuaState)).top as usize
    }
    unsafe fn set_top(l: usize, t: usize) {
        (*(l as *mut crate::core::roblox::state::LuaState)).top = t as *mut _;
    }
    unsafe fn base(l: usize) -> usize {
        (*(l as *const crate::core::roblox::state::LuaState)).base as usize
    }
    unsafe fn push_raw(l: usize, v: Tv) {
        let t = top(l);
        *(t as *mut Tv) = v;
        set_top(l, t + 16);
    }
    unsafe fn read(addr: usize) -> Tv {
        *(addr as *const Tv)
    }
    unsafe fn push_str(l: usize, s: &[u8]) {
        let buf = vec![0u64; (TSTRING_DATA + s.len()).div_ceil(8) + 1].leak();
        let p = buf.as_mut_ptr() as usize;
        *((p + TSTRING_LEN) as *mut u32) = s.len() as u32;
        std::ptr::copy_nonoverlapping(s.as_ptr(), (p + TSTRING_DATA) as *mut u8, s.len());
        push_raw(l, tv(p as u64, STRING));
    }
    unsafe fn str_of(v: &Tv) -> Vec<u8> {
        let p = v[0] as usize;
        let n = *((p + TSTRING_LEN) as *const u32) as usize;
        std::slice::from_raw_parts((p + TSTRING_DATA) as *const u8, n).to_vec()
    }
    unsafe fn table_at(l: usize, idx: i32) -> &'static Table {
        if idx == vm::GLOBALS {
            return &*(GLOBALS_TBL.load(Ordering::Relaxed) as *const Table);
        }
        let addr = if idx > 0 {
            base(l) + 16 * (idx as usize - 1)
        } else {
            (top(l) as isize + 16 * idx as isize) as usize
        };
        &*(read(addr)[0] as usize as *const Table)
    }
    fn new_table() -> usize {
        Box::into_raw(Box::new(Table::default())) as usize
    }
    fn name(p: *const c_char) -> String {
        unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned()
    }

    extern "C" fn m_pushlstring(l: usize, p: *const u8, n: usize) {
        unsafe { push_str(l, std::slice::from_raw_parts(p, n)) }
    }
    extern "C" fn m_createtable(l: usize, _a: u32, _r: u32) -> usize {
        unsafe { push_raw(l, tv(new_table() as u64, TABLE)) };
        0
    }
    extern "C" fn m_setfield(l: usize, idx: i32, n: *const c_char) {
        unsafe {
            let t = table_at(l, idx);
            let v = read(top(l) - 16);
            set_top(l, top(l) - 16);
            t.lock().unwrap().insert(name(n), v);
        }
    }
    extern "C" fn m_getfield(l: usize, idx: i32, n: *const c_char) -> i32 {
        unsafe {
            let v = table_at(l, idx).lock().unwrap().get(&name(n)).copied().unwrap_or(tv(0, NIL));
            push_raw(l, v);
            tag_of(&v) as i32
        }
    }
    extern "C" fn m_pushcclosure(l: usize, f: usize, _n: *const c_char, _nup: i32, _c: usize) {
        unsafe { push_raw(l, tv(f as u64, FUNCTION)) }
    }
    extern "C" fn m_settop(l: usize, idx: i32) {
        unsafe { set_top(l, (top(l) as isize + 16 * (idx as isize + 1)) as usize) }
    }

    thread_local! {
        static RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    extern "C" fn m_error(_l: usize) -> i32 {
        RAISED.with(|c| c.set(true));
        0
    }

    unsafe fn call(l: usize, f: Tv, args: &[Tv]) -> Vec<Tv> {
        assert_eq!(tag_of(&f), FUNCTION);
        set_top(l, base(l));
        for a in args {
            push_raw(l, *a);
        }
        let func: CFunction = std::mem::transmute(f[0] as usize);
        let n = func(l) as usize;
        (0..n).map(|i| read(top(l) - 16 * (n - i))).collect()
    }
    unsafe fn field(t: &Tv, k: &str) -> Tv {
        let tbl = &*(t[0] as usize as *const Table);
        tbl.lock().unwrap().get(k).copied().unwrap_or(tv(0, NIL))
    }

    #[test]
    fn websocket_connect_is_callable_through_registered_closures() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            while let Ok(m) = ws.read() {
                if m.is_close() {
                    break;
                }
                if m.is_text() || m.is_binary() {
                    ws.send(m).unwrap();
                }
            }
        });

        vm::set_test_primitives(
            m_pushlstring as usize,
            m_createtable as usize,
            m_setfield as usize,
            m_getfield as usize,
            m_pushcclosure as usize,
            m_settop as usize,
            m_error as usize,
        );
        GLOBALS_TBL.store(new_table(), Ordering::Relaxed);
        let stack = vec![0u64; 2 * 64].leak();
        let mut state = [0usize; 16];
        state[TOP] = stack.as_ptr() as usize;
        state[BASE] = stack.as_ptr() as usize;
        let l = state.as_mut_ptr() as usize;

        unsafe {
            install(l);
            assert_eq!(top(l), base(l), "install leaves the stack balanced");

            let globals = tv(GLOBALS_TBL.load(Ordering::Relaxed) as u64, TABLE);
            let lib = field(&globals, "WebSocket");
            assert_eq!(tag_of(&lib), TABLE, "global WebSocket registered");
            let connect = field(&lib, "connect");

            set_top(l, base(l));
            push_str(l, format!("ws://127.0.0.1:{port}").as_bytes());
            let url = read(top(l) - 16);
            let res = call(l, connect, &[url]);
            assert_eq!(res.len(), 1);
            let obj = res[0];
            assert_eq!(tag_of(&obj), TABLE);
            assert_eq!(tag_of(&field(&obj, "__id")), NUMBER);
            let (send, try_recv, close) =
                (field(&obj, "Send"), field(&obj, "TryRecv"), field(&obj, "Close"));

            push_str(l, b"hello");
            let msg = read(top(l) - 16);
            assert!(call(l, send, &[obj, msg]).is_empty());
            let deadline = Instant::now() + Duration::from_secs(5);
            let got = loop {
                let r = call(l, try_recv, &[obj]);
                if !r.is_empty() {
                    break r;
                }
                assert!(Instant::now() < deadline, "no echo within 5s");
                std::thread::sleep(Duration::from_millis(10));
            };
            assert_eq!(str_of(&got[0]), b"hello");
            assert_eq!(tag_of(&got[1]), BOOL);
            assert_eq!(got[1][0] as u32, 0, "text frame -> isBinary=false");

            assert!(call(l, close, &[obj]).is_empty());
            let r = call(l, try_recv, &[obj]);
            assert_eq!(tag_of(&r[0]), NIL);
            assert_eq!(str_of(&r[1]), b"closed");
        }
        server.join().unwrap();
    }
    fn fresh_state() -> usize {
        vm::set_test_primitives(
            m_pushlstring as usize,
            m_createtable as usize,
            m_setfield as usize,
            m_getfield as usize,
            m_pushcclosure as usize,
            m_settop as usize,
            m_error as usize,
        );
        let stack = vec![0u64; 2 * 64].leak();
        let state = Box::leak(Box::new([0usize; 16]));
        state[TOP] = stack.as_ptr() as usize;
        state[BASE] = stack.as_ptr() as usize;
        state.as_mut_ptr() as usize
    }

    #[test]
    fn failed_connect_pushes_message_then_raises() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let l = fresh_state();
        RAISED.with(|c| c.set(false));
        unsafe {
            set_top(l, base(l));
            push_str(l, format!("ws://127.0.0.1:{port}").as_bytes());
            let url = read(top(l) - 16);
            assert!(vm::push_cclosure(l, ws_connect, c"connect"));
            let f = read(top(l) - 16);
            let res = call(l, f, &[url]);
            assert!(res.is_empty());
            assert!(RAISED.with(|c| c.get()), "lua_error reached");
            let msg = read(top(l) - 16);
            assert_eq!(tag_of(&msg), STRING);
            assert!(String::from_utf8(str_of(&msg)).unwrap().contains("connect"));
        }
    }

    #[test]
    fn abandoned_connection_is_swept() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(s).unwrap();
            while ws.read().is_ok() {}
        });
        let id = open(&format!("ws://127.0.0.1:{port}")).unwrap();

        sweep_idle(IDLE_LIMIT);
        assert!(clients().contains_key(&id));

        clients().get_mut(&id).unwrap().last_used =
            Instant::now() - IDLE_LIMIT - Duration::from_secs(1);
        assert!(sweep_idle(IDLE_LIMIT) >= 1);
        assert!(!clients().contains_key(&id));
        server.join().unwrap();
    }
}
