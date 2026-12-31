// SPDX-License-Identifier: AGPL-3.0-or-later
use super::config::Settings;
use rakione::core::logging::shown;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SUPERVISE: &str = "--run-nightcap";

const LOOK_EVERY: Duration = Duration::from_millis(500);
const TAIL: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nightcap {
    Stopped,
    Running,
    Vanilla,
}

impl Nightcap {
    pub fn label(self) -> &'static str {
        match self {
            Nightcap::Stopped => "Launch Nightcap",
            Nightcap::Running => "Nightcap is running",
            Nightcap::Vanilla => "Running without Rakione",
        }
    }

    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Nightcap::Stopped => None,
            Nightcap::Running => Some("Nightcap is already running"),
            Nightcap::Vanilla => Some("Nightcap is already running without Rakione. Close it, then launch it from here"),
        }
    }
}

struct Watch {
    child: Option<Child>,
    started: bool,
    failed: bool,
    seen: Option<(Instant, Nightcap)>,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { child: None, started: false, failed: false, seen: None });

impl Watch {
    fn look(&mut self) -> Nightcap {
        if let Some((at, state)) = self.seen
            && at.elapsed() < LOOK_EVERY
        {
            return state;
        }
        let starting = match self.child.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => true,
            Some(ended) => {
                self.failed = !matches!(ended, Ok(Some(status)) if status.success());
                self.child = None;
                false
            }
            None => false,
        };
        let state = match running() {
            Some(state) => {
                self.started = true;
                state
            }
            None if starting && !self.started => Nightcap::Running,
            None => Nightcap::Stopped,
        };
        self.seen = Some((Instant::now(), state));
        state
    }
}

fn watch() -> std::sync::MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn state() -> Nightcap {
    watch().look()
}

pub fn take_failure() -> bool {
    let mut w = watch();
    w.look();
    std::mem::take(&mut w.failed)
}

fn running() -> Option<Nightcap> {
    let uid = unsafe { libc::getuid() };
    let locks = std::fs::read_to_string("/proc/locks").ok()?;
    [(format!("/run/user/{uid}"), "mocktail.".to_string()), ("/tmp".into(), format!("mocktail-{uid}."))]
        .into_iter()
        .filter_map(|(dir, prefix)| Some((std::fs::read_dir(dir).ok()?, prefix)))
        .flat_map(|(dir, prefix)| {
            dir.flatten().filter(move |e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                name.starts_with(&prefix) && name.ends_with(".instance.lock")
            })
        })
        .filter_map(|e| e.metadata().ok())
        .find_map(|m| lock_owner(&locks, m.dev(), m.ino()))
        .map(|pid| {
            let environment = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
            if environment.is_empty() || loads_rakione(&environment) { Nightcap::Running } else { Nightcap::Vanilla }
        })
}

fn lock_owner(locks: &str, dev: u64, inode: u64) -> Option<i32> {
    let major = (dev >> 8) & 0xfff | (dev >> 32) & !0xfff;
    let minor = dev & 0xff | (dev >> 12) & 0xffff_ff00;
    let file = format!("{major:02x}:{minor:02x}:{inode}");
    locks.lines().find_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        (f.len() > 5 && f[1] == "FLOCK" && f[3] == "WRITE" && f[5] == file).then(|| f[4].parse().ok())?
    })
}

fn loads_rakione(environment: &[u8]) -> bool {
    environment.split(|b| *b == 0).any(|v| v.strip_prefix(b"RAKIONE_LOAD=").is_some_and(|path| !path.is_empty()))
}

fn installed() -> Result<(PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the Rakione folder: {e}"))?;
    let place = |var: &str, name: &str| match std::env::var_os(var).filter(|v| !v.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => exe.with_file_name(name),
    };
    let find = |path: PathBuf| path.canonicalize().map_err(|e| format!("Rakione is not fully installed: {}: {e}", path.display()));
    Ok((find(place("NIGHTCAP_DIR", "nightcap").join("mocktail"))?, find(place("RAKIONE_LIB", "librakione.so"))?))
}

fn roblox_installed() -> bool {
    let dir = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let data = dir("XDG_DATA_HOME").or_else(|| Some(dir("HOME")?.join(".local/share")));
    data.is_none_or(|d| d.join("mocktail/current.json").exists())
}

pub fn start(settings: &Settings) -> Result<(), String> {
    let mut w = watch();
    w.seen = None;
    if let Some(refusal) = w.look().refusal() {
        return Err(refusal.into());
    }
    let (nightcap, library) = installed()?;
    let chosen = !settings.log_path.trim().is_empty() || std::env::var_os("RAKIONE_LOG").is_some_and(|v| !v.is_empty());
    let log = if chosen { settings.log().into() } else { rakione::core::logging::logpath::session_path_from_env() };
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut command = Command::new("/proc/self/exe");
    command
        .arg(SUPERVISE)
        .arg(&nightcap)
        .env("RAKIONE_LOAD", library)
        .env("RAKIONE_LOG", log)
        .env("RAKIONE_SOCK", settings.sock())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    if roblox_installed() {
        command.env("MOCKTAIL_SKIP_UPDATE_CHECK", "1");
    }
    let list = nightcap.with_file_name("roblox_compatibility.json");
    if std::env::var_os("MOCKTAIL_COMPATIBILITY_MANIFEST").is_none() && list.exists() {
        command.env("MOCKTAIL_COMPATIBILITY_MANIFEST", list);
    }
    for (name, value) in [("RAKIONE_HTTPGET_HOOK", "1"), ("MOCKTAIL_GRAPHICS_BACKEND", "opengl"), ("MOCKTAIL_OTA_RESTARTED", "1")] {
        if std::env::var_os(name).is_none() {
            command.env(name, value);
        }
    }
    w.child = Some(command.spawn().map_err(|e| format!("cannot start Nightcap: {e}"))?);
    (w.started, w.failed, w.seen) = (false, false, None);
    Ok(())
}

pub fn supervise(nightcap: &OsStr) -> i32 {
    let log = std::env::var_os("RAKIONE_LOG").unwrap_or_default();
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(log) else { return 1 };
    let copy = Arc::new(Mutex::new(LogCopy::new(file)));
    let (status, done) = match run(nightcap, &copy) {
        Ok(ended) => ended,
        Err(e) => {
            copy.lock().unwrap().write(&shown(&format!("[rakione] ERROR cannot start {}: {e}", nightcap.display())));
            return 1;
        }
    };
    let _ = done.recv_timeout(Duration::from_secs(1));
    copy.lock().unwrap().finish(status);
    let _ = done.recv();
    status.code().unwrap_or(1)
}

type Ended = (ExitStatus, std::sync::mpsc::Receiver<()>);

fn run(nightcap: &OsStr, copy: &Arc<Mutex<LogCopy<std::fs::File>>>) -> std::io::Result<Ended> {
    let (output, input) = std::io::pipe()?;
    let mut command = Command::new(nightcap);
    command.arg("--play").stdin(Stdio::null()).stdout(input.try_clone()?).stderr(input);
    let mut child = command.spawn()?;
    drop(command);
    let (tx, done) = channel();
    let copy = Arc::clone(copy);
    std::thread::spawn(move || {
        let mut output = BufReader::new(output);
        let mut line = Vec::new();
        while output.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            copy.lock().unwrap().line(String::from_utf8_lossy(&line).trim_end());
            line.clear();
        }
        let _ = tx.send(());
    });
    Ok((child.wait()?, done))
}

struct LogCopy<W: Write> {
    out: W,
    last: String,
    repeats: usize,
    tail: VecDeque<String>,
}

impl<W: Write> LogCopy<W> {
    const SHOWN: usize = 3;

    fn new(out: W) -> Self {
        Self { out, last: String::new(), repeats: 0, tail: VecDeque::new() }
    }

    fn write(&mut self, line: &str) {
        let _ = self.out.write_all(format!("{line}\n").as_bytes());
    }

    fn line(&mut self, line: &str) {
        if self.tail.len() == TAIL {
            self.tail.pop_front();
        }
        self.tail.push_back(line.to_string());
        if let Some(message) = script_output(line) {
            if self.repeats == 0 || message != self.last {
                self.count_repeats();
                self.last = message.to_string();
            }
            self.repeats += 1;
            if self.repeats <= Self::SHOWN {
                self.write(&format!("[roblox] {message}"));
            }
        } else if line.trim_start().starts_with("[rakione] ") {
            self.write(&shown(line.trim_start()));
        }
    }

    fn count_repeats(&mut self) {
        if self.repeats > Self::SHOWN {
            self.write(&format!("[roblox] (last line repeated {} more times)", self.repeats - Self::SHOWN));
        }
        self.repeats = 0;
    }

    fn finish(&mut self, status: ExitStatus) {
        self.count_repeats();
        if !status.success() {
            self.write(&format!("[rakione] ERROR Nightcap stopped ({status}). Its last output:"));
            for line in std::mem::take(&mut self.tail) {
                self.write(&shown(&format!("    {line}")));
            }
        }
    }
}

fn script_output(line: &str) -> Option<&str> {
    const TAG: &str = "[FLog::Creator";
    let rest = &line[line.find(TAG)? + TAG.len()..];
    let (kind, message) = rest.split_once("] ")?;
    (!kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphabetic())).then_some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn finds_who_holds_a_lock() {
        let locks = "1: POSIX  ADVISORY  WRITE 11 00:39:127 0 EOF\n\
                     2: FLOCK  ADVISORY  READ 12 00:39:127 0 EOF\n\
                     3: FLOCK  ADVISORY  WRITE 13 00:20:127 0 EOF\n\
                     4: FLOCK  ADVISORY  WRITE 14 00:39:127 0 EOF\n\
                     4: -> FLOCK  ADVISORY  WRITE 15 00:39:128 0 EOF\n";
        assert_eq!(lock_owner(locks, 0x39, 127), Some(14));
        assert_eq!(lock_owner(locks, 0x39, 128), None);
        assert_eq!(lock_owner("8: FLOCK ADVISORY WRITE 9 103:02:5 0 EOF", 0x103 << 8 | 2, 5), Some(9));
    }

    #[test]
    fn vanilla_and_rakione_are_told_apart() {
        assert!(loads_rakione(b"A=1\0RAKIONE_LOAD=/x/librakione.so\0"));
        assert!(!loads_rakione(b"A=1\0RAKIONE_LOAD=\0"));
        assert!(!loads_rakione(b"RAKIONE_LOG=/x\0XRAKIONE_LOAD=/x\0"));
    }

    fn copied(lines: &[&str], status: i32) -> String {
        let mut copy = LogCopy::new(Vec::new());
        lines.iter().for_each(|l| copy.line(l));
        copy.finish(ExitStatus::from_raw(status));
        String::from_utf8(copy.out).unwrap()
    }

    #[test]
    fn copies_script_output_and_loader_lines() {
        let out = copied(
            &["noise", "12 [FLog::CreatorOutput] hi [x] y", "[FLog::Creator] no", "[FLog::Network] no", "  [rakione] ERROR cannot load"],
            0,
        );
        assert_eq!(out, "[roblox] hi [x] y\n[rakione] ERROR cannot load\n");
    }

    #[test]
    fn collapses_repeats() {
        let same = ["[FLog::CreatorWarning] a"; 5];
        let out = copied(&[&same[..], &["[FLog::CreatorOutput] b"]].concat(), 0);
        assert_eq!(out, "[roblox] a\n[roblox] a\n[roblox] a\n[roblox] (last line repeated 2 more times)\n[roblox] b\n");
    }

    #[test]
    fn a_failure_keeps_the_last_output() {
        let lines: Vec<String> = (0..TAIL + 5).map(|i| format!("line {i}")).collect();
        let out = copied(&lines.iter().map(String::as_str).collect::<Vec<_>>(), 1 << 8);
        assert!(out.starts_with("[rakione] ERROR Nightcap stopped (exit status: 1)"), "{out}");
        assert_eq!(out.lines().count(), TAIL + 1);
        assert!(out.ends_with(&format!("    line {}\n", TAIL + 4)));
    }
}
