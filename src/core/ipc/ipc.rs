// SPDX-License-Identifier: AGPL-3.0-or-later
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;

const MAX_MSG_LEN: usize = 16 * 1024 * 1024;

pub fn start(supported: bool) {
    let path = crate::core::ipc::sockpath::from_env();
    if let Err(e) = crate::core::ipc::sockpath::prepare(&path) {
        crate::core::logging::tell(&format!("ERROR ipc: {e}"));
        return;
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            crate::core::logging::tell(&format!("ERROR ipc: bind {path} failed: {e}"));
            return;
        }
    };
    crate::core::logging::log!(&format!("ipc: listening on {path}"));
    let spawned = thread::Builder::new()
        .name("rakione-ipc".into())
        .spawn(move || accept_loop(listener, supported));
    if spawned.is_err() {
        crate::core::logging::log!("ipc: failed to spawn accept thread");
    }
}

fn accept_loop(listener: UnixListener, supported: bool) {
    for conn in listener.incoming() {
        match conn {
            Ok(stream) if supported => handle_conn(stream),
            Ok(stream) => reply(&stream, crate::core::ipc::status::Status::Unsupported),
            Err(e) => crate::core::logging::log!(&format!("ipc: accept error: {e}")),
        }
    }
}

fn reply(stream: &UnixStream, status: crate::core::ipc::status::Status) {
    send(stream, status.line());
}

pub(crate) fn send(stream: &UnixStream, text: &str) {
    let flags = libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT;
    unsafe {
        libc::send(stream.as_raw_fd(), text.as_ptr().cast(), text.len(), flags);
    }
}

fn handle_conn(mut stream: UnixStream) {
    let mut len_buf = [0u8; 4];
    if stream.read_exact(&mut len_buf).is_err() {
        return;
    }
    let mut len = u32::from_le_bytes(len_buf) as usize;
    if len == crate::core::ipc::status::STOP as usize {
        crate::core::exec::stop_scripts();
        send(&stream, "stopped\n");
        return;
    }
    let answer = len == crate::core::ipc::status::RUN as usize;
    if answer {
        if stream.read_exact(&mut len_buf).is_err() {
            return;
        }
        len = u32::from_le_bytes(len_buf) as usize;
    }
    if len == crate::core::ipc::status::QUERY as usize {
        reply(&stream, crate::core::exec::status());
        return;
    }
    if len > MAX_MSG_LEN {
        crate::core::logging::log!(&format!("ipc: refusing oversized message ({len} bytes)"));
        return;
    }
    let mut buf = vec![0u8; len];
    if stream.read_exact(&mut buf).is_err() {
        return;
    }
    match String::from_utf8(buf) {
        Ok(src) => crate::core::exec::on_script_received(src, answer.then_some(stream)),
        Err(e) => crate::core::logging::log!(&format!("ipc: dropped non-utf8 message: {e}")),
    }
}
