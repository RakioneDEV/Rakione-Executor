// SPDX-License-Identifier: AGPL-3.0-or-later
use super::util::{char_to_byte, find_all};
use std::hash::{Hash, Hasher};
use std::ops::Range;

pub fn matches(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    let bytes = find_all(text, query, case_sensitive);
    let mut out = Vec::with_capacity(bytes.len());
    let mut chars = 0usize;
    let mut last = 0usize;
    for r in bytes {
        chars += text[last..r.start].chars().count();
        let len = text[r.clone()].chars().count();
        out.push(chars..chars + len);
        chars += len;
        last = r.end;
    }
    out
}

pub fn next(ms: &[Range<usize>], from: usize) -> Option<usize> {
    if ms.is_empty() {
        return None;
    }
    Some(ms.iter().position(|m| m.start >= from).unwrap_or(0))
}

pub fn prev(ms: &[Range<usize>], before: usize) -> Option<usize> {
    if ms.is_empty() {
        return None;
    }
    Some(ms.iter().rposition(|m| m.start < before).unwrap_or(ms.len() - 1))
}

pub fn replace_one(text: &str, m: &Range<usize>, with: &str) -> (String, usize) {
    let a = char_to_byte(text, m.start);
    let b = char_to_byte(text, m.end);
    let mut out = String::with_capacity(text.len() + with.len());
    out.push_str(&text[..a]);
    out.push_str(with);
    out.push_str(&text[b..]);
    (out, m.start + with.chars().count())
}

pub fn replace_all(text: &str, query: &str, with: &str, case_sensitive: bool) -> (String, usize) {
    let ranges = find_all(text, query, case_sensitive);
    if ranges.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for r in &ranges {
        out.push_str(&text[last..r.start]);
        out.push_str(with);
        last = r.end;
    }
    out.push_str(&text[last..]);
    (out, ranges.len())
}

pub fn line_to_char(text: &str, line: usize) -> usize {
    let mut idx = 0usize;
    let mut last = 0usize;
    for (n, l) in text.split('\n').enumerate() {
        last = idx;
        if n + 1 >= line {
            return idx;
        }
        idx += l.chars().count() + 1;
    }
    last
}

pub fn line_col(text: &str, ci: usize) -> (usize, usize) {
    let b = char_to_byte(text, ci);
    let before = &text[..b];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub replace_mode: bool,
    pub query: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub matches: Vec<Range<usize>>,
    pub current: Option<usize>,
    pub focus: bool,
    key: u64,
}

impl FindState {
    pub fn refresh(&mut self, text: &str) {
        if !self.open || self.query.is_empty() {
            if !self.matches.is_empty() {
                self.matches.clear();
                self.current = None;
                self.key = 0;
            }
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        self.query.hash(&mut h);
        self.case_sensitive.hash(&mut h);
        let key = h.finish();
        if key != self.key {
            self.key = key;
            self.matches = matches(text, &self.query, self.case_sensitive);
            if self.current.is_some_and(|c| c >= self.matches.len()) {
                self.current = None;
            }
        }
    }

    pub fn summary(&self) -> String {
        if self.query.is_empty() {
            String::new()
        } else if self.matches.is_empty() {
            "No results".to_string()
        } else {
            format!("{} of {}", self.current.map_or(0, |c| c + 1), self.matches.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_ranges_with_multibyte() {
        let ms = matches("é a é a", "a", true);
        assert_eq!(ms, vec![2..3, 6..7]);
    }

    #[test]
    fn case_insensitive_matches() {
        assert_eq!(matches("Foo foo FOO", "foo", false).len(), 3);
        assert_eq!(matches("Foo foo FOO", "foo", true).len(), 1);
    }

    #[test]
    fn next_prev_wrap() {
        let ms = vec![0..1, 4..5, 9..10];
        assert_eq!(next(&ms, 0), Some(0));
        assert_eq!(next(&ms, 5), Some(2));
        assert_eq!(next(&ms, 10), Some(0));
        assert_eq!(prev(&ms, 4), Some(0));
        assert_eq!(prev(&ms, 0), Some(2));
        assert_eq!(next(&[], 0), None);
        assert_eq!(prev(&[], 0), None);
    }

    #[test]
    fn replace_one_and_all() {
        let (t, caret) = replace_one("a-bb-c", &(2..4), "XYZ");
        assert_eq!(t, "a-XYZ-c");
        assert_eq!(caret, 5);
        let (t, n) = replace_all("aXbxc", "x", "--", false);
        assert_eq!((t.as_str(), n), ("a--b--c", 2));
        assert_eq!(replace_all("abc", "z", "y", true), ("abc".to_string(), 0));
        assert_eq!(replace_all("abc", "", "y", true).1, 0);
    }

    #[test]
    fn replacement_may_contain_query() {
        let (t, n) = replace_all("aa", "a", "aa", true);
        assert_eq!((t.as_str(), n), ("aaaa", 2));
    }

    #[test]
    fn line_helpers() {
        let t = "ab\ncd\n\nef";
        assert_eq!(line_to_char(t, 1), 0);
        assert_eq!(line_to_char(t, 2), 3);
        assert_eq!(line_to_char(t, 4), 7);
        assert_eq!(line_to_char(t, 99), 7);
        assert_eq!(line_col(t, 4), (2, 2));
        assert_eq!(line_col(t, 0), (1, 1));
        assert_eq!(line_col(t, 9), (4, 3));
    }

    #[test]
    fn state_refresh_tracks_edits() {
        let mut f = FindState { open: true, query: "a".into(), ..Default::default() };
        f.refresh("aaa");
        assert_eq!(f.matches.len(), 3);
        f.current = Some(2);
        f.refresh("a");
        assert_eq!(f.matches.len(), 1);
        assert_eq!(f.current, None);
        assert_eq!(f.summary(), "0 of 1");
        f.query.clear();
        f.refresh("a");
        assert!(f.matches.is_empty());
        assert_eq!(f.summary(), "");
    }
}
