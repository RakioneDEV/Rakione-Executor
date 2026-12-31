// SPDX-License-Identifier: AGPL-3.0-or-later
use std::sync::Mutex;

use crate::core::logging::tell;
use crate::core::luau::stack::lua_arg_string;
use crate::core::luau::thunk::lua_raise;

static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn queue() -> std::sync::MutexGuard<'static, Vec<String>> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) extern "C" fn rk_queueonteleport(l: usize) -> i32 {
    let Some(source) = (unsafe { lua_arg_string(l, 0) }) else {
        return unsafe { lua_raise(l, "invalid argument #1 to 'queueonteleport' (string expected)") };
    };
    queue().push(source);
    0
}

pub(crate) extern "C" fn rk_clearteleportqueue(_l: usize) -> i32 {
    queue().clear();
    0
}

pub(crate) extern "C" fn rk_teleporting(l: usize) -> i32 {
    let Some(job) = (unsafe { lua_arg_string(l, 0) }) else { return 0 };
    if !job.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
        return 0;
    }
    let sources = std::mem::take(&mut *queue());
    for source in sources {
        if let Err(e) = crate::core::exec::queue_script_leaving(source.as_bytes(), &job) {
            tell(&format!("ERROR queueonteleport: {e}"));
        }
    }
    0
}
