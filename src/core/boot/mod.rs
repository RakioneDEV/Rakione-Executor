// SPDX-License-Identifier: AGPL-3.0-or-later
#[cfg(target_os = "linux")]
pub(crate) mod image;
#[cfg(target_os = "linux")]
pub(crate) mod resolve;
#[cfg(target_os = "linux")]
mod worker;

#[cfg(target_os = "linux")]
pub(crate) use image::own_path;
use std::thread;
use crate::core::boot::worker::worker;
use crate::core::logging::{log, tell};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rakione_init(roblox_handle: *mut core::ffi::c_void, roblox_base: usize) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if roblox_base == 0 {
        tell("ERROR Nightcap did not say where Roblox is, doing nothing");
        return;
    }
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    log!(&format!(
        "rakione_init (roblox_handle {:#x}, roblox_base {roblox_base:#x})",
        roblox_handle as usize
    ));
    let _ = thread::Builder::new().name("rakione".into()).spawn(move || worker(roblox_base));
}
