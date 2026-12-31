// SPDX-License-Identifier: AGPL-3.0-or-later
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnState {
    Unknown,
    Ready,
    Unsupported,
    Refused,
    Missing,
}

impl ConnState {
    pub fn label(self) -> &'static str {
        match self {
            ConnState::Unknown => "Checking",
            ConnState::Ready => "Connected",
            ConnState::Unsupported => "Unsupported Roblox version",
            ConnState::Refused => "Refused",
            ConnState::Missing => "Not injected",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            ConnState::Unknown => "Waiting for the first check.",
            ConnState::Ready => "The injected library accepts scripts.",
            ConnState::Unsupported => "Rakione does not support this Roblox version yet, so it is off and scripts cannot run. Roblox itself works normally.",
            ConnState::Refused => "The socket file exists but nothing is listening (stale file or crashed game).",
            ConnState::Missing => "Rakione is not running. Launch Nightcap from here.",
        }
    }
}

pub fn check_socket(path: &str) -> ConnState {
    if !Path::new(path).exists() {
        return ConnState::Missing;
    }
    match UnixStream::connect(path) {
        Ok(stream) if rakione::core::ipc::status::is_unsupported(&stream) => ConnState::Unsupported,
        Ok(_) => ConnState::Ready,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ConnState::Missing,
        Err(_) => ConnState::Refused,
    }
}

pub struct Conn {
    pub state: ConnState,
    pub last_check: Option<Instant>,
    rx: Option<Receiver<ConnState>>,
}

impl Conn {
    pub fn new() -> Self {
        Self { state: ConnState::Unknown, last_check: None, rx: None }
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(if matches!(self.state, ConnState::Ready | ConnState::Unsupported) { 3000 } else { 500 })
    }

    pub fn poll(&mut self, ctx: &eframe::egui::Context, sock: &str, force: bool) -> Option<ConnState> {
        let mut changed = None;
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(s) => {
                    self.rx = None;
                    if s != self.state {
                        changed = Some(self.state);
                        self.state = s;
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.rx = None,
            }
        }
        let due = force || self.last_check.map_or(true, |t| t.elapsed() >= self.interval());
        if self.rx.is_none() && due {
            let (tx, rx) = channel();
            let path = sock.to_string();
            let ctx = ctx.clone();
            let spawned = std::thread::Builder::new().name("rakione-conn".into()).spawn(move || {
                let _ = tx.send(check_socket(&path));
                ctx.request_repaint();
            });
            if spawned.is_ok() {
                self.rx = Some(rx);
            }
            self.last_check = Some(Instant::now());
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rakione-conn-{name}-{}", std::process::id()))
    }

    #[test]
    fn missing_ready_and_refused() {
        let p = tmp("a");
        let _ = std::fs::remove_file(&p);
        assert_eq!(check_socket(p.to_str().unwrap()), ConnState::Missing);
        let l = UnixListener::bind(&p).unwrap();
        assert_eq!(check_socket(p.to_str().unwrap()), ConnState::Ready);
        drop(l);
        assert_eq!(check_socket(p.to_str().unwrap()), ConnState::Refused);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn unsupported_version_is_told() {
        use std::io::Write;
        let p = tmp("c");
        let _ = std::fs::remove_file(&p);
        let l = UnixListener::bind(&p).unwrap();
        let library = std::thread::spawn(move || {
            l.accept().unwrap().0.write_all(rakione::core::ipc::status::Status::Unsupported.line().as_bytes()).unwrap();
        });
        assert_eq!(check_socket(p.to_str().unwrap()), ConnState::Unsupported);
        library.join().unwrap();
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn regular_file_is_refused() {
        let p = tmp("b");
        std::fs::write(&p, "x").unwrap();
        assert_eq!(check_socket(p.to_str().unwrap()), ConnState::Refused);
        let _ = std::fs::remove_file(&p);
    }
}
