// SPDX-License-Identifier: AGPL-3.0-or-later
use std::{fs, io::Write};

fn utc_stamp() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let day = d.as_secs() % 86_400;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        day / 3600,
        day % 3600 / 60,
        day % 60,
        d.subsec_millis()
    )
}

fn session_log() -> &'static Option<std::sync::Mutex<fs::File>> {
    static LOG: std::sync::OnceLock<Option<std::sync::Mutex<fs::File>>> = std::sync::OnceLock::new();
    LOG.get_or_init(|| {
        let path = match std::env::var("RAKIONE_LOG") {
            Ok(p) if !p.is_empty() => std::path::PathBuf::from(p),
            _ => crate::core::logging::logpath::session_path_from_env(),
        };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let f = fs::OpenOptions::new().create(true).append(true).open(&path).ok();
        if !crate::core::logging::PUBLIC {
            eprintln!("[rakione {}] log file: {}{}", std::process::id(), path.display(),
                if f.is_some() { "" } else { " (open failed; logging to stderr)" });
        }
        f.map(|mut f| {
            let _ = if crate::core::logging::PUBLIC {
                writeln!(f, "[rakione {} {}] Rakione {}", std::process::id(), utc_stamp(), env!("CARGO_PKG_VERSION"))
            } else {
                writeln!(f, "[rakione {} {}] log file: {}", std::process::id(), utc_stamp(), path.display())
            };
            std::sync::Mutex::new(f)
        })
    })
}

pub(crate) struct RateLimit {
    pub(crate) seen: std::sync::atomic::AtomicU32,
    pub(crate) suppressed: std::sync::atomic::AtomicU32,
    pub(crate) last_ms: std::sync::atomic::AtomicU64,
}

impl RateLimit {
    pub(crate) const fn new() -> Self {
        Self {
            seen: std::sync::atomic::AtomicU32::new(0),
            suppressed: std::sync::atomic::AtomicU32::new(0),
            last_ms: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub(crate) fn log(&self, msg: impl FnOnce() -> String) {
        use std::sync::atomic::Ordering::Relaxed;
        if crate::core::logging::PUBLIC || quiet() {
            return;
        }
        if self.seen.fetch_add(1, Relaxed) < 20 {
            write_log(&msg());
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let last = self.last_ms.load(Relaxed);
        if now.saturating_sub(last) >= 5000
            && self.last_ms.compare_exchange(last, now, Relaxed, Relaxed).is_ok()
        {
            let n = self.suppressed.swap(0, Relaxed);
            write_log(&format!("{} (+{n} similar suppressed)", msg()));
        } else {
            self.suppressed.fetch_add(1, Relaxed);
        }
    }
}

thread_local! {
    pub(crate) static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn quiet() -> bool {
    QUIET.with(|q| q.get())
}

pub(crate) fn debugging() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !crate::core::logging::PUBLIC && *ON.get_or_init(|| dev_var("RAKIONE_DEBUG").is_some_and(|v| v == "1"))
}

pub(crate) fn debug(msg: impl FnOnce() -> String) {
    if debugging() {
        write_log(&msg());
    }
}

pub(crate) fn log_script(line: &str) {
    match session_log() {
        Some(m) => {
            if let Ok(mut f) = m.lock() {
                let _ = writeln!(f, "{line}");
            }
        }
        None => eprintln!("{line}"),
    }
}

#[inline(always)]
pub(crate) fn dev_var(name: &str) -> Option<String> {
    if crate::core::logging::PUBLIC { None } else { std::env::var(name).ok() }
}

pub(crate) fn tell(msg: &str) {
    write_log(&crate::core::logging::shown(msg));
}

pub(crate) fn write_log(msg: &str) {
    if quiet() {
        return;
    }
    let msg = crate::functions::http::web_id::hide_queries(msg);
    let line = format!("[rakione {} {}] {msg}", std::process::id(), utc_stamp());
    match session_log() {
        Some(m) => {
            if let Ok(mut f) = m.lock() {
                let _ = writeln!(f, "{line}");
            }
        }
        None => eprintln!("{line}"),
    }
}
