// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::shared::{tokenize, Tok};
use super::util::char_to_byte;

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn line_start(c: &[char], i: usize) -> usize {
    c[..i.min(c.len())].iter().rposition(|&x| x == '\n').map_or(0, |p| p + 1)
}

fn line_end(c: &[char], i: usize) -> usize {
    c[i.min(c.len())..].iter().position(|&x| x == '\n').map_or(c.len(), |p| i + p)
}

fn finish(c: Vec<char>, start: usize, end: usize) -> Edit {
    let len = c.len();
    Edit { text: c.into_iter().collect(), start: start.min(len), end: end.min(len) }
}

pub fn replace_range(text: &str, start: usize, end: usize, with: &str) -> Edit {
    let c = chars(text);
    let (s, e) = (start.min(end).min(c.len()), start.max(end).min(c.len()));
    let mut out = c[..s].to_vec();
    out.extend(with.chars());
    out.extend_from_slice(&c[e..]);
    let caret = s + with.chars().count();
    finish(out, caret, caret)
}

pub fn indent_unit(use_spaces: bool, size: usize) -> String {
    if use_spaces {
        " ".repeat(size.clamp(1, 8))
    } else {
        "\t".to_string()
    }
}

fn ends_with_word(s: &str, w: &str) -> bool {
    s.ends_with(w)
        && s[..s.len() - w.len()].chars().next_back().map_or(true, |c| !(c.is_alphanumeric() || c == '_'))
}

fn opens_block(line: &str) -> bool {
    let t = line.trim_end();
    if t.ends_with("--") || t.starts_with("--") {
        return false;
    }
    ["then", "do", "else", "repeat"].iter().any(|w| ends_with_word(t, w))
        || t.ends_with('{')
        || t.ends_with('(')
        || t.ends_with('[')
        || (t.ends_with(')') && t.contains("function"))
}

fn closer_of(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

pub fn newline(text: &str, a: usize, b: usize, unit: &str) -> Edit {
    let c = chars(text);
    let (a, b) = (a.min(b).min(c.len()), a.max(b).min(c.len()));
    let ls = line_start(&c, a);
    let before: String = c[ls..a].iter().collect();
    let base: String = before.chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
    let between = a > 0
        && b == a
        && closer_of(c[a - 1]).is_some_and(|cl| c.get(a) == Some(&cl));
    let mut ins = String::from("\n");
    ins.push_str(&base);
    let caret_extra;
    if between {
        ins.push_str(unit);
        caret_extra = ins.chars().count();
        ins.push('\n');
        ins.push_str(&base);
    } else {
        if opens_block(&before) {
            ins.push_str(unit);
        }
        caret_extra = ins.chars().count();
    }
    let mut out: Vec<char> = c[..a].to_vec();
    out.extend(ins.chars());
    out.extend_from_slice(&c[b..]);
    let caret = a + caret_extra;
    finish(out, caret, caret)
}

fn shift_remove(p: usize, at: usize, n: usize) -> usize {
    if p <= at {
        p
    } else if p >= at + n {
        p - n
    } else {
        at
    }
}

fn touched_lines(c: &[char], a: usize, b: usize) -> Vec<usize> {
    let end_ref = if b > a && b > 0 && c.get(b - 1) == Some(&'\n') { b - 1 } else { b };
    let first = line_start(c, a);
    let last = line_start(c, end_ref);
    let mut v = vec![first];
    let mut s = first;
    while s < last {
        s = line_end(c, s) + 1;
        v.push(s);
    }
    v
}

pub fn indent(text: &str, a: usize, b: usize, unit: &str, outdent: bool) -> Edit {
    let c = chars(text);
    let (a, b) = (a.min(b).min(c.len()), a.max(b).min(c.len()));
    if a == b && !outdent {
        let col = a - line_start(&c, a);
        let ins: String = if unit == "\t" {
            "\t".into()
        } else {
            let w = unit.chars().count().max(1);
            " ".repeat(w - col % w)
        };
        let mut out = c[..a].to_vec();
        out.extend(ins.chars());
        out.extend_from_slice(&c[a..]);
        let n = ins.chars().count();
        return finish(out, a + n, a + n);
    }
    let width = unit.chars().count().max(1);
    let starts = touched_lines(&c, a, b);
    let mut out: Vec<char> = Vec::with_capacity(c.len() + starts.len() * width);
    let (mut da, mut db) = (0isize, 0isize);
    let mut pos = 0;
    for &s in &starts {
        out.extend_from_slice(&c[pos..s]);
        let e = line_end(&c, s);
        if outdent {
            let rem = if c.get(s) == Some(&'\t') {
                1
            } else {
                c[s..e].iter().take(width).take_while(|ch| **ch == ' ').count()
            };
            pos = s + rem;
            da += shift_remove(a, s, rem) as isize - a as isize;
            db += shift_remove(b, s, rem) as isize - b as isize;
        } else {
            pos = s;
            if e > s {
                out.extend(unit.chars());
                if a >= s {
                    da += width as isize;
                }
                if b >= s {
                    db += width as isize;
                }
            }
        }
    }
    out.extend_from_slice(&c[pos..]);
    finish(out, (a as isize + da).max(0) as usize, (b as isize + db).max(0) as usize)
}

pub fn toggle_comment(text: &str, a: usize, b: usize) -> Edit {
    let c = chars(text);
    let (a, b) = (a.min(b).min(c.len()), a.max(b).min(c.len()));
    let starts = touched_lines(&c, a, b);
    let indent_of = |s: usize| -> usize {
        let e = line_end(&c, s);
        c[s..e].iter().take_while(|ch| **ch == ' ' || **ch == '\t').count()
    };
    let blank = |s: usize| -> bool { indent_of(s) == line_end(&c, s) - s };
    let live: Vec<usize> = starts.iter().copied().filter(|&s| !blank(s)).collect();
    let all_commented = !live.is_empty()
        && live.iter().all(|&s| {
            let i = s + indent_of(s);
            c.get(i) == Some(&'-') && c.get(i + 1) == Some(&'-')
        });
    let col = live.iter().map(|&s| indent_of(s)).min().unwrap_or(0);
    let mut out: Vec<char> = Vec::with_capacity(c.len() + starts.len() * 3);
    let mut delta_a = 0isize;
    let mut delta_b = 0isize;
    let mut pos = 0;
    for &s in &starts {
        if blank(s) {
            continue;
        }
        if all_commented {
            let at = s + indent_of(s);
            let rem = if c.get(at + 2) == Some(&' ') { 3 } else { 2 };
            out.extend_from_slice(&c[pos..at]);
            pos = at + rem;
            let adj = |p: usize| -> isize { shift_remove(p, at, rem) as isize - p as isize };
            if a > at {
                delta_a += adj(a);
            }
            if b > at {
                delta_b += adj(b);
            }
        } else {
            let at = s + col;
            out.extend_from_slice(&c[pos..at]);
            out.extend("-- ".chars());
            pos = at;
            if a >= at {
                delta_a += 3;
            }
            if b >= at {
                delta_b += 3;
            }
        }
    }
    out.extend_from_slice(&c[pos..]);
    finish(out, (a as isize + delta_a).max(0) as usize, (b as isize + delta_b).max(0) as usize)
}

pub fn duplicate_line(text: &str, a: usize, b: usize) -> Edit {
    let c = chars(text);
    let (a, b) = (a.min(b).min(c.len()), a.max(b).min(c.len()));
    let starts = touched_lines(&c, a, b);
    let first = starts[0];
    let last_end = line_end(&c, *starts.last().unwrap_or(&first));
    let block: Vec<char> = c[first..last_end].to_vec();
    let mut out: Vec<char> = c[..last_end].to_vec();
    out.push('\n');
    out.extend_from_slice(&block);
    out.extend_from_slice(&c[last_end..]);
    let shift = block.len() + 1;
    finish(out, a + shift, b + shift)
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub fn auto_close(text: &str, a: usize, b: usize, typed: char) -> Option<Edit> {
    let c = chars(text);
    let (a, b) = (a.min(b).min(c.len()), a.max(b).min(c.len()));
    let is_quote = typed == '"' || typed == '\'';
    let close = if is_quote { Some(typed) } else { closer_of(typed) };
    if a == b && matches!(typed, ')' | ']' | '}' | '"' | '\'') && c.get(a) == Some(&typed) {
        return Some(finish(c, a + 1, a + 1));
    }
    let close = close?;
    if a != b {
        let mut out = c[..a].to_vec();
        out.push(typed);
        out.extend_from_slice(&c[a..b]);
        out.push(close);
        out.extend_from_slice(&c[b..]);
        return Some(finish(out, a + 1, b + 1));
    }
    let next = c.get(a).copied();
    let prev = if a > 0 { Some(c[a - 1]) } else { None };
    let next_ok = next.map_or(true, |n| n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | ';'));
    if !next_ok || (is_quote && (prev.is_some_and(is_word) || next.is_some_and(is_word))) {
        return None;
    }
    let mut out = c[..a].to_vec();
    out.push(typed);
    out.push(close);
    out.extend_from_slice(&c[a..]);
    Some(finish(out, a + 1, a + 1))
}

pub fn backspace_pair(text: &str, a: usize, b: usize) -> Option<Edit> {
    if a != b || a == 0 {
        return None;
    }
    let c = chars(text);
    let (o, cl) = (*c.get(a - 1)?, *c.get(a)?);
    let paired = closer_of(o) == Some(cl) || ((o == '"' || o == '\'') && o == cl);
    if !paired {
        return None;
    }
    let mut out = c[..a - 1].to_vec();
    out.extend_from_slice(&c[a + 1..]);
    Some(finish(out, a - 1, a - 1))
}

pub fn bracket_match(text: &str, caret: usize) -> Option<(usize, usize)> {
    const LIMIT: usize = 40_000;
    let c = chars(text);
    let ignored: Vec<std::ops::Range<usize>> = tokenize(text)
        .into_iter()
        .filter(|(_, t)| matches!(t, Tok::Str | Tok::Comment))
        .map(|(r, _)| r)
        .collect();
    let is_ignored = |ci: usize| {
        let byte = char_to_byte(text, ci);
        ignored.binary_search_by(|r| {
            if byte < r.start {
                std::cmp::Ordering::Greater
            } else if byte >= r.end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
    };
    let candidates = [Some(caret), caret.checked_sub(1)];
    for at in candidates.into_iter().flatten() {
        let Some(&ch) = c.get(at) else { continue };
        let (partner, forward) = match ch {
            '(' => (')', true),
            '[' => (']', true),
            '{' => ('}', true),
            ')' => ('(', false),
            ']' => ('[', false),
            '}' => ('{', false),
            _ => continue,
        };
        if is_ignored(at) {
            continue;
        }
        let mut depth = 0usize;
        let mut i = at;
        let mut steps = 0usize;
        loop {
            if forward {
                i += 1;
                if i >= c.len() {
                    break;
                }
            } else {
                if i == 0 {
                    break;
                }
                i -= 1;
            }
            steps += 1;
            if steps > LIMIT {
                break;
            }
            let x = c[i];
            if x != ch && x != partner {
                continue;
            }
            if is_ignored(i) {
                continue;
            }
            if x == ch {
                depth += 1;
            } else if depth == 0 {
                return Some((at, i));
            } else {
                depth -= 1;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: &str = "    ";

    #[test]
    fn replace_range_moves_caret() {
        let e = replace_range("local pri = 1", 6, 9, "print");
        assert_eq!(e.text, "local print = 1");
        assert_eq!((e.start, e.end), (11, 11));
        assert_eq!(replace_range("ab", 5, 9, "x").text, "abx");
    }

    #[test]
    fn enter_keeps_indent_and_opens_blocks() {
        let e = newline("  foo()", 7, 7, U);
        assert_eq!(e.text, "  foo()\n  ");
        assert_eq!(e.start, 10);
        let e = newline("if x then", 9, 9, U);
        assert_eq!(e.text, "if x then\n    ");
        let e = newline("local function f(a)", 19, 19, U);
        assert_eq!(e.text, "local function f(a)\n    ");
        let e = newline("-- do", 5, 5, U);
        assert_eq!(e.text, "-- do\n");
    }

    #[test]
    fn enter_splits_empty_pair() {
        let e = newline("t = {}", 5, 5, U);
        assert_eq!(e.text, "t = {\n    \n}");
        assert_eq!(e.start, 5 + 1 + 4);
    }

    #[test]
    fn enter_replaces_selection() {
        let e = newline("abcd", 1, 3, U);
        assert_eq!(e.text, "a\nd");
    }

    #[test]
    fn indent_selection_and_outdent() {
        let e = indent("a\nb\nc", 0, 3, U, false);
        assert_eq!(e.text, "    a\n    b\nc");
        let back = indent(&e.text, e.start, e.end, U, true);
        assert_eq!(back.text, "a\nb\nc");
    }

    #[test]
    fn tab_without_selection_aligns_to_stop() {
        let e = indent("ab", 2, 2, U, false);
        assert_eq!(e.text, "ab  ");
        let t = indent("ab", 2, 2, "\t", false);
        assert_eq!(t.text, "ab\t");
    }

    #[test]
    fn outdent_handles_partial_and_tabs() {
        assert_eq!(indent("  x", 0, 0, U, true).text, "x");
        assert_eq!(indent("\tx", 1, 1, U, true).text, "x");
        assert_eq!(indent("x", 0, 0, U, true).text, "x");
    }

    #[test]
    fn comment_toggle_roundtrip() {
        let e = toggle_comment("a\n  b\n\nc", 0, 8);
        assert_eq!(e.text, "-- a\n--   b\n\n-- c");
        let back = toggle_comment(&e.text, 0, e.text.chars().count());
        assert_eq!(back.text, "a\n  b\n\nc");
    }

    #[test]
    fn comment_uses_common_indent() {
        let e = toggle_comment("  a\n    b", 0, 9);
        assert_eq!(e.text, "  -- a\n  --   b");
    }

    #[test]
    fn comment_single_line_and_blank() {
        assert_eq!(toggle_comment("x", 0, 0).text, "-- x");
        assert_eq!(toggle_comment("--x", 0, 0).text, "x");
        assert_eq!(toggle_comment("", 0, 0).text, "");
    }

    #[test]
    fn duplicate_moves_selection_to_copy() {
        let e = duplicate_line("ab\ncd", 1, 1);
        assert_eq!(e.text, "ab\nab\ncd");
        assert_eq!(e.start, 4);
        let e = duplicate_line("ab", 0, 2);
        assert_eq!(e.text, "ab\nab");
    }

    #[test]
    fn auto_close_rules() {
        let e = auto_close("", 0, 0, '(').unwrap();
        assert_eq!((e.text.as_str(), e.start), ("()", 1));
        let e = auto_close("()", 1, 1, ')').unwrap();
        assert_eq!((e.text.as_str(), e.start), ("()", 2));
        assert!(auto_close("x", 0, 0, '(').is_none());
        assert!(auto_close("don", 3, 3, '\'').is_none());
        let e = auto_close("abc", 0, 3, '"').unwrap();
        assert_eq!(e.text, "\"abc\"");
        assert!(auto_close("", 0, 0, 'a').is_none());
    }

    #[test]
    fn backspace_deletes_empty_pairs_only() {
        let e = backspace_pair("f()", 2, 2).unwrap();
        assert_eq!(e.text, "f");
        assert!(backspace_pair("(x)", 1, 1).is_none());
        assert!(backspace_pair("()", 0, 0).is_none());
    }

    #[test]
    fn bracket_matching() {
        assert_eq!(bracket_match("f(a, (b))", 1), Some((1, 8)));
        assert_eq!(bracket_match("f(a, (b))", 9), Some((8, 1)));
        assert_eq!(bracket_match("(", 0), None);
        assert_eq!(bracket_match("(\")\")", 0), Some((0, 4)));
        assert_eq!(bracket_match("(--)\n)", 0), Some((0, 5)));
        assert_eq!(bracket_match("abc", 1), None);
    }
}
