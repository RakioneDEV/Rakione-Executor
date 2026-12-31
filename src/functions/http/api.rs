// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::stack::{
    arg_closure_ptr, lua_arg_u32, lua_push_bool, lua_push_nil, lua_push_number, lua_pushvalue};
use crate::core::luau::thunk::lua_raise;

use crate::functions::environment::registry_set;
use crate::functions::http::client::{
    HttpCall, HttpReply, httpget_call, httppost_call, push_http_reply, request_call};

const NO_URL: &str = "Argument 1 missing or nil";

pub(crate) extern "C" fn rk_httpget(l: usize) -> i32 {
    unsafe {
        let Some(call) = httpget_call(l) else { return lua_raise(l, NO_URL) };
        push_http_reply(l, call.run());
    }
    1
}

pub(crate) extern "C" fn rk_httppost(l: usize) -> i32 {
    unsafe {
        let Some(call) = httppost_call(l) else { return lua_raise(l, NO_URL) };
        push_http_reply(l, call.run());
    }
    1
}

pub(crate) extern "C" fn rk_request(l: usize) -> i32 {
    unsafe {
        match request_call(l) {
            Ok(call) => push_http_reply(l, call.run()),
            Err(raised) => return raised,
        }
    }
    1
}

struct HttpJob {
    thread: std::thread::JoinHandle<HttpReply>,
    polled: std::time::Instant,
}

const MAX_HTTP_JOBS: usize = 64;

static HTTP_JOBS: std::sync::Mutex<(u32, std::collections::BTreeMap<u32, HttpJob>)> =
    std::sync::Mutex::new((0, std::collections::BTreeMap::new()));

unsafe fn start_http(l: usize, call: HttpCall) -> i32 {
    let id = {
        let mut jobs = HTTP_JOBS.lock().unwrap_or_else(|e| e.into_inner());
        jobs.1.retain(|_, j| !j.thread.is_finished() || j.polled.elapsed().as_secs() < 300);
        if jobs.1.values().filter(|j| !j.thread.is_finished()).count() >= MAX_HTTP_JOBS {
            None
        } else {
            std::thread::Builder::new().name("rk-http".into()).spawn(move || call.run()).ok().map(|thread| {
                jobs.0 = jobs.0.wrapping_add(1);
                let id = jobs.0;
                jobs.1.insert(id, HttpJob { thread, polled: std::time::Instant::now() });
                id
            })
        }
    };
    match id {
        Some(id) => lua_push_number(l, f64::from(id)),
        None => lua_push_nil(l),
    }
    1
}

pub(crate) extern "C" fn rk_httpget_start(l: usize) -> i32 {
    unsafe {
        match httpget_call(l) {
            Some(call) => start_http(l, call),
            None => lua_raise(l, NO_URL),
        }
    }
}

pub(crate) extern "C" fn rk_httppost_start(l: usize) -> i32 {
    unsafe {
        match httppost_call(l) {
            Some(call) => start_http(l, call),
            None => lua_raise(l, NO_URL),
        }
    }
}

pub(crate) extern "C" fn rk_request_start(l: usize) -> i32 {
    unsafe {
        match request_call(l) {
            Ok(call) => start_http(l, call),
            Err(raised) => raised,
        }
    }
}

pub(crate) extern "C" fn rk_http_poll(l: usize) -> i32 {
    unsafe {
        let id = lua_arg_u32(l, 1).unwrap_or(0);
        let done = {
            let mut jobs = HTTP_JOBS.lock().unwrap_or_else(|e| e.into_inner());
            match jobs.1.get_mut(&id) {
                Some(job) if !job.thread.is_finished() => {
                    job.polled = std::time::Instant::now();
                    None
                }
                _ => Some(jobs.1.remove(&id).and_then(|j| j.thread.join().ok())),
            }
        };
        match done {
            None => {
                lua_push_bool(l, false);
                1
            }
            Some(Some(reply)) => {
                lua_push_bool(l, true);
                push_http_reply(l, reply);
                2
            }
            Some(None) => lua_raise(l, "the web request was lost"),
        }
    }
}

pub(crate) const YIELDING_HTTPGET: &std::ffi::CStr = c"rakione_httpget";

pub(crate) const YIELDING_HTTPPOST: &std::ffi::CStr = c"rakione_httppost";

pub(crate) extern "C" fn rk_http_yielding(l: usize) -> i32 {
    unsafe {
        if arg_closure_ptr(l, 1) != 0 && arg_closure_ptr(l, 2) != 0 {
            for (arg, name) in [(1, YIELDING_HTTPGET), (2, YIELDING_HTTPPOST)] {
                lua_pushvalue(l, arg);
                registry_set(l, name);
            }
        }
    }
    0
}
