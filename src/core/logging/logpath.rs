// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::PathBuf;

pub const CONSOLE_TAG: &str = "[console] ";
pub const CONSOLE_CLEAR: &str = "[console:clear]";

pub fn log_dir(xdg: Option<&str>, home: Option<&str>) -> PathBuf {
    match (xdg.filter(|s| !s.is_empty()), home.filter(|s| !s.is_empty())) {
        (Some(x), _) => PathBuf::from(x).join("Rakione/logs"),
        (None, Some(h)) => PathBuf::from(h).join(".local/share/Rakione/logs"),
        (None, None) => PathBuf::from("/tmp/Rakione/logs"),
    }
}

pub fn stamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn file_name(unix_secs: u64, pid: u32) -> String {
    format!("rakione-{}-{pid}.log", stamp(unix_secs))
}

pub fn session_path(xdg: Option<&str>, home: Option<&str>, unix_secs: u64, pid: u32) -> PathBuf {
    log_dir(xdg, home).join(file_name(unix_secs, pid))
}

pub fn session_path_from_env() -> PathBuf {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    session_path(
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
        secs,
        std::process::id(),
    )
}

pub fn latest_in_env_dir() -> Option<PathBuf> {
    let dir = log_dir(
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    );
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("rakione-") && n.ends_with(".log")
        })
        .max_by_key(|e| e.file_name())
        .map(|e| e.path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_wins_when_non_empty() {
        assert_eq!(log_dir(Some("/x"), Some("/h")), PathBuf::from("/x/Rakione/logs"));
    }

    #[test]
    fn empty_xdg_falls_back_to_home() {
        assert_eq!(log_dir(Some(""), Some("/h")), PathBuf::from("/h/.local/share/Rakione/logs"));
        assert_eq!(log_dir(None, Some("/h")), PathBuf::from("/h/.local/share/Rakione/logs"));
    }

    #[test]
    fn no_env_uses_tmp() {
        assert_eq!(log_dir(None, None), PathBuf::from("/tmp/Rakione/logs"));
    }

    #[test]
    fn stamp_known_values() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_709_164_800 + 3661), "20240229-010101");
        assert_eq!(stamp(1_766_448_000), "20251223-000000");
    }

    #[test]
    fn file_name_sorts_chronologically() {
        assert_eq!(file_name(0, 42), "rakione-19700101-000000-42.log");
        assert!(file_name(1_000, 9) < file_name(2_000, 1));
    }
}
