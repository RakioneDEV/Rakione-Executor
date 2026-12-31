// SPDX-License-Identifier: AGPL-3.0-or-later
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[test]
fn round_trip_through_ipc_to_exec_stub() {
    let sock = "/tmp/rakione_test_ipc.sock";
    let log = "/tmp/rakione_test_ipc.log";
    let _ = std::fs::remove_file(sock);
    let _ = std::fs::remove_file(log);
    unsafe {
        std::env::set_var("RAKIONE_SOCK", sock);
        std::env::set_var("RAKIONE_LOG", log);
    }

    rakione::core::ipc::ipc::start(true);
    for _ in 0..50 {
        if std::path::Path::new(sock).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(std::path::Path::new(sock).exists(), "listener never bound the socket");

    let msg = "print(\"hi\")";
    let mut stream = UnixStream::connect(sock).expect("connect");
    stream.write_all(&(msg.len() as u32).to_le_bytes()).unwrap();
    stream.write_all(msg.as_bytes()).unwrap();
    drop(stream);

    let mut seen = false;
    for _ in 0..50 {
        if let Ok(contents) = std::fs::read_to_string(log) {
            if contents.contains("exec: compiled script")
            {
                seen = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(seen, "exec never logged a compiled script");
}
