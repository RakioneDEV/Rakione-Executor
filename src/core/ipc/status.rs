// SPDX-License-Identifier: AGPL-3.0-or-later
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

pub const QUERY: u32 = u32::MAX;
pub const RUN: u32 = u32::MAX - 1;
pub const STOP: u32 = u32::MAX - 2;

const PROBE_BUDGET: u32 = 20;
const FRESH_MS: u64 = 2_000;
const EXPIRY_MS: u64 = 5_000;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Outcome {
    Returned(String),
    Running,
    Failed(String),
    NoAnswer,
}

impl Outcome {
    fn parse(reply: &str) -> Self {
        match reply.split_once('\n') {
            Some(("ok", values)) => Outcome::Returned(values.into()),
            Some(("running", _)) => Outcome::Running,
            Some(("error", e)) => Outcome::Failed(e.into()),
            _ => Outcome::Failed("the script was dropped before it ran".into()),
        }
    }
}

pub fn run(sock: &str, src: &str, wait: std::time::Duration) -> std::io::Result<Outcome> {
    let mut stream = UnixStream::connect(sock)?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
    stream.set_read_timeout(Some(wait.max(std::time::Duration::from_millis(1))))?;
    stream.write_all(&RUN.to_le_bytes())?;
    stream.write_all(&(src.len() as u32).to_le_bytes())?;
    stream.write_all(src.as_bytes())?;
    let mut reply = Vec::new();
    match stream.read_to_end(&mut reply) {
        Ok(_) => Ok(Outcome::parse(&String::from_utf8_lossy(&reply))),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(Outcome::NoAnswer),
        Err(e) => Err(e),
    }
}

pub fn stop(sock: &str) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(sock)?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
    stream.write_all(&STOP.to_le_bytes())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Waiting,
    Menu,
    Ready,
    Unsupported,
}

impl Status {
    pub fn line(self) -> &'static str {
        match self {
            Status::Waiting => "rakione-status waiting\n",
            Status::Menu => "rakione-status menu\n",
            Status::Ready => "rakione-status ready\n",
            Status::Unsupported => "rakione-status unsupported\n",
        }
    }

    pub fn parse(reply: &str) -> Option<Self> {
        [Status::Waiting, Status::Menu, Status::Ready, Status::Unsupported].into_iter().find(|s| reply == s.line())
    }
}

pub fn is_unsupported(stream: &UnixStream) -> bool {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
    let _ = stream.shutdown(Shutdown::Write);
    let mut reply = String::new();
    let _ = stream.take(64).read_to_string(&mut reply);
    Status::parse(&reply) == Some(Status::Unsupported)
}

pub struct Tracker {
    ok_at: AtomicU64,
    wrong_at: AtomicU64,
    budget: AtomicU32,
}

impl Tracker {
    pub const fn new() -> Self {
        Self { ok_at: AtomicU64::new(0), wrong_at: AtomicU64::new(0), budget: AtomicU32::new(0) }
    }

    pub fn query(&self, now: u64) -> Status {
        let age = |at: &AtomicU64| match at.load(Relaxed) {
            0 => u64::MAX,
            t => now.saturating_sub(t),
        };
        let ok = age(&self.ok_at);
        if ok >= FRESH_MS {
            self.budget.store(PROBE_BUDGET, Relaxed);
        }
        if ok < EXPIRY_MS {
            Status::Ready
        } else if age(&self.wrong_at) < EXPIRY_MS {
            Status::Menu
        } else {
            Status::Waiting
        }
    }

    pub fn armed(&self) -> bool {
        self.budget.load(Relaxed) > 0
    }

    pub fn take_probe(&self) -> bool {
        let n = self.budget.load(Relaxed);
        n > 0 && self.budget.compare_exchange(n, n - 1, Relaxed, Relaxed).is_ok()
    }

    pub fn ran_in_game(&self, now: u64) {
        self.ok_at.store(now, Relaxed);
        self.budget.store(0, Relaxed);
    }

    pub fn ran_elsewhere(&self, now: u64) {
        self.wrong_at.store(now, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_are_read() {
        assert_eq!(Outcome::parse("ok\n1\ta"), Outcome::Returned("1\ta".into()));
        assert_eq!(Outcome::parse("running\n"), Outcome::Running);
        assert_eq!(Outcome::parse("error\nboom"), Outcome::Failed("boom".into()));
        assert!(matches!(Outcome::parse(""), Outcome::Failed(_)));
    }

    #[test]
    fn lines_round_trip() {
        for s in [Status::Waiting, Status::Menu, Status::Ready, Status::Unsupported] {
            assert_eq!(Status::parse(s.line()), Some(s));
        }
        assert_eq!(Status::parse(""), None);
    }

    #[test]
    fn unsupported_is_told_without_asking() {
        use std::io::Write;
        let (mut library, client) = UnixStream::pair().unwrap();
        library.write_all(Status::Unsupported.line().as_bytes()).unwrap();
        drop(library);
        assert!(is_unsupported(&client));
        let (library, client) = UnixStream::pair().unwrap();
        drop(library);
        assert!(!is_unsupported(&client));
    }

    #[test]
    fn ready_needs_a_recent_success() {
        let t = Tracker::new();
        assert!(!t.take_probe());
        assert_eq!(t.query(10), Status::Waiting);
        assert!(t.take_probe());
        t.ran_elsewhere(20);
        assert_eq!(t.query(30), Status::Menu);
        t.ran_in_game(40);
        assert!(!t.take_probe());
        assert_eq!(t.query(50), Status::Ready);
        assert!(!t.take_probe());
        assert_eq!(t.query(40 + FRESH_MS), Status::Ready);
        assert!(t.take_probe());
        assert_eq!(t.query(40 + EXPIRY_MS), Status::Waiting);
    }
}
