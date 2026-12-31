// SPDX-License-Identifier: AGPL-3.0-or-later
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn char_to_byte(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b)
}

pub fn find_all(hay: &str, needle: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        hay.match_indices(needle).map(|(i, m)| i..i + m.len()).collect()
    } else {
        let h = hay.to_ascii_lowercase();
        let n = needle.to_ascii_lowercase();
        h.match_indices(&n).map(|(i, m)| i..i + m.len()).collect()
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub fn now_hms() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
}

pub fn age(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..=59 => format!("{s} s ago"),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} d ago", s / 86_400),
    }
}

pub fn ellipsize_start(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let tail: String = s.chars().skip(n - max.saturating_sub(3)).collect();
    format!("...{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_byte_conversions_handle_multibyte() {
        let s = "aé€b";
        assert_eq!(char_to_byte(s, 2), 3);
        assert_eq!(char_to_byte(s, 99), s.len());
    }

    #[test]
    fn find_all_modes() {
        assert_eq!(find_all("aAa", "a", true), vec![0..1, 2..3]);
        assert_eq!(find_all("aAa", "a", false).len(), 3);
        assert!(find_all("abc", "", true).is_empty());
        assert_eq!(find_all("aaaa", "aa", true), vec![0..2, 2..4]);
    }

    #[test]
    fn sizes_and_ellipsis() {
        assert_eq!(human_size(10), "10 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(ellipsize_start("abcdefghij", 6), "...hij");
        assert_eq!(ellipsize_start("abc", 6), "abc");
    }
}
