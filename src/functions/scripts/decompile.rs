// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const MAX_JOBS: usize = 256;
const MAX_OUTPUT: u64 = 32 << 20;
const MAX_MEMORY: u64 = 4 << 30;

type Slot = Arc<(Mutex<Option<String>>, Condvar)>;

static JOBS: Mutex<Option<(u32, HashMap<u32, Slot>)>> = Mutex::new(None);
static RUNNING: Mutex<()> = Mutex::new(());

pub(crate) fn settings_have(line: &str) -> bool {
    settings_text().is_some_and(|t| t.lines().any(|l| l == line))
}

pub(crate) fn settings_value(key: &str) -> Option<String> {
    settings_text()?.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=').map(str::to_owned))
}

pub(crate) fn settings_text() -> Option<String> {
    std::fs::read_to_string(config_file("settings.conf")?).ok()
}

pub(crate) fn config_file(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = base.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
    base.map(|b| b.join("rakione").join(name))
}

fn helper() -> Option<PathBuf> {
    let path = match std::env::var_os("RAKIONE_DECOMPILER").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => crate::core::boot::own_path()?.with_file_name("rakione-decompiler"),
    };
    path.is_file().then_some(path)
}

pub fn start(code: Vec<u8>, name: &str, timeout: Duration) -> Result<u32, &'static str> {
    if settings_have("decompiler=false") {
        return Err("the decompiler is turned off in Rakione's settings");
    }
    let helper = helper().ok_or("the decompiler program is not installed")?;
    let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
    let slot: Slot = Arc::default();
    let id = {
        let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
        let (next, map) = jobs.get_or_insert_with(Default::default);
        if map.len() >= MAX_JOBS {
            return Err("too many scripts are being decompiled");
        }
        *next = next.wrapping_add(1);
        map.insert(*next, slot.clone());
        *next
    };
    let work = move || {
        let text = {
            let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
            run(&helper, &code, &name, timeout)
        };
        *slot.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.unwrap_or_else(|e| comment(&e)));
        slot.1.notify_all();
    };
    if std::thread::Builder::new().name("rk-decompile".into()).spawn(work).is_err() {
        if let Some((_, map)) = JOBS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            map.remove(&id);
        }
        return Err("cannot start a thread");
    }
    Ok(id)
}

pub fn poll(id: u32, wait: Duration) -> Option<String> {
    let lock = || JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(slot) = lock().as_ref().and_then(|(_, m)| m.get(&id).cloned()) else {
        return Some(comment("unknown job"));
    };
    let guard = slot.0.lock().unwrap_or_else(|e| e.into_inner());
    let (mut guard, _) = slot.1.wait_timeout_while(guard, wait, |r| r.is_none()).unwrap_or_else(|e| e.into_inner());
    let text = guard.take()?;
    if let Some((_, map)) = lock().as_mut() {
        map.remove(&id);
    }
    Some(text)
}

pub fn comment(why: &str) -> String {
    let lines: Vec<String> = why.lines().take(20).map(|l| format!("-- {l}")).collect();
    format!("-- decompile failed:\n{}\n", lines.join("\n"))
}

fn memfd() -> std::io::Result<File> {
    let fd = unsafe { libc::memfd_create(c"rakione-decompile".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn read_back(mut f: File) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    f.rewind()?;
    f.take(MAX_OUTPUT).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn run(helper: &std::path::Path, code: &[u8], name: &str, timeout: Duration) -> Result<String, String> {
    let io = |e: std::io::Error| format!("cannot run the decompiler: {e}");
    let (mut input, out, err) = (memfd().map_err(io)?, memfd().map_err(io)?, memfd().map_err(io)?);
    input.write_all(code).and_then(|()| input.rewind()).map_err(io)?;
    let mut child = Command::new(helper)
        .args(["/dev/stdin", "-e", "--threads", "1", "--script-name", name])
        .env_clear()
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(out.try_clone().map_err(io)?))
        .stderr(Stdio::from(err.try_clone().map_err(io)?))
        .spawn()
        .map_err(io)?;
    let limits = [
        (libc::RLIMIT_AS, MAX_MEMORY),
        (libc::RLIMIT_CPU, timeout.as_secs() + 5),
        (libc::RLIMIT_FSIZE, MAX_OUTPUT),
        (libc::RLIMIT_CORE, 0),
    ];
    for (what, max) in limits {
        let limit = libc::rlimit { rlim_cur: max, rlim_max: max };
        unsafe { libc::prlimit(child.id() as libc::pid_t, what, &limit, std::ptr::null_mut()) };
    }
    let begun = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if begun.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("no result after {} seconds", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(3)),
            Err(_) => break err.metadata().is_ok_and(|m| m.len() == 0),
        }
    };
    let text = read_back(out).map_err(io)?;
    if ok && !text.is_empty() {
        return Ok(text);
    }
    let why = read_back(err).unwrap_or_default();
    Err(if why.trim().is_empty() { "the decompiler stopped without a result".into() } else { why })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_output_errors_and_timeout() {
        let dir = std::env::temp_dir().join(format!("rk-decompile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let second = Duration::from_secs(1);
        let cat = script("cat", "while read -r l; do echo \"$l\"; done < \"$1\"");
        assert_eq!(run(&cat, b"code\n", "n", second * 5).unwrap(), "code\n");
        let bad = script("bad", "echo broken >&2; exit 1");
        assert_eq!(run(&bad, b"x", "n", second * 5).unwrap_err().trim(), "broken");
        let hang = script("hang", "while :; do :; done");
        assert!(run(&hang, b"x", "n", second).unwrap_err().contains("no result"));
        assert!(run(&dir.join("missing"), b"x", "n", second).is_err());
        assert_eq!(comment("a\nb"), "-- decompile failed:\n-- a\n-- b\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
