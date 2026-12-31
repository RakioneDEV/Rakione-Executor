// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C, CL_P};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::core::luau::offsets::TT_FUNCTION;
use crate::core::luau::stack::top_slot;
use crate::core::roblox::state::{CallInfo, LuaState, Proto};

const RUNS: usize = 1024;

static MARKS: [u64; RUNS * 2] = [u64::MAX; RUNS * 2];

static GENERATION: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn script_caps() -> &'static u64 {
    &MARKS[GENERATION.load(Relaxed)]
}

pub(crate) fn loadstring_caps() -> &'static u64 {
    &MARKS[RUNS + GENERATION.load(Relaxed)]
}

fn index(mark: usize) -> Option<usize> {
    let at = mark.checked_sub(MARKS.as_ptr() as usize)? / 8;
    (at < MARKS.len()).then_some(at)
}

pub(crate) fn is_loadstring(mark: usize) -> bool {
    index(mark).is_some_and(|i| i >= RUNS)
}

fn is_stopped(mark: usize) -> bool {
    index(mark).is_some_and(|i| i % RUNS < GENERATION.load(Relaxed))
}

pub(crate) fn stop() {
    let _ = GENERATION.fetch_update(Relaxed, Relaxed, |g| (g + 1 < RUNS).then_some(g + 1));
}

unsafe fn stopped_function(slot: usize) -> bool {
    if *((slot + 12) as *const u32) != TT_FUNCTION {
        return false;
    }
    let closure = *(slot as *const usize);
    if *((closure + CL_IS_C) as *const u8) != 0 {
        return false;
    }
    let proto = *((closure + CL_P) as *const *const Proto);
    !proto.is_null() && is_stopped((*proto).userdata as usize)
}

pub(crate) unsafe fn refuse_resume(l: usize, nargs: i32) -> Option<i32> {
    const OK: i32 = 0;
    const YIELD: i32 = 1;
    if GENERATION.load(Relaxed) == 0 {
        return None;
    }
    let state = l as *const LuaState;
    let (ci, base_ci) = ((*state).ci as usize, (*state).base_ci as usize);
    match *((l + CL_IS_C) as *const u8) as i32 {
        OK if ci == base_ci && nargs >= 0 => {
            let function = (*top_slot(l)).wrapping_sub((nargs as usize + 1) * 16);
            stopped_function(function).then(|| {
                *top_slot(l) = function;
                OK
            })
        }
        YIELD => {
            let frames = (ci - base_ci) / std::mem::size_of::<CallInfo>();
            (1..=frames)
                .any(|i| stopped_function((*(base_ci as *const CallInfo).add(i)).func as usize))
                .then_some(YIELD)
        }
        _ => None,
    }
}
