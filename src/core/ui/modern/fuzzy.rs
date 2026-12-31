// SPDX-License-Identifier: AGPL-3.0-or-later
pub fn score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(|c| c.to_lowercase()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().collect();
    let lower: Vec<char> = t.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut qi = 0;
    let mut total = 0i32;
    let mut prev: Option<usize> = None;
    for (i, &c) in lower.iter().enumerate() {
        if qi < q.len() && c == q[qi] {
            let mut s = 1;
            if prev == Some(i.wrapping_sub(1)) && i > 0 {
                s += 6;
            }
            let boundary = i == 0 || matches!(t[i - 1], ' ' | '/' | '_' | '-' | '.' | ':');
            if boundary {
                s += 8;
            }
            if t[i].is_uppercase() && i > 0 && t[i - 1].is_lowercase() {
                s += 4;
            }
            if i == qi {
                s += 3;
            }
            total += s;
            prev = Some(i);
            qi += 1;
        }
    }
    if qi < q.len() {
        return None;
    }
    Some(total * 4 - (t.len() as i32).min(200) / 8)
}

pub fn rank<T>(query: &str, items: &[T], text: impl Fn(&T) -> String) -> Vec<usize> {
    let mut scored: Vec<(i32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| score(query, &text(it)).map(|s| (s, i)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_required() {
        assert!(score("abc", "a_b_c").is_some());
        assert!(score("abc", "acb").is_none());
        assert_eq!(score("", "anything"), Some(0));
    }

    #[test]
    fn case_insensitive_and_unicode_safe() {
        assert!(score("ESP", "esp hack").is_some());
        assert!(score("é", "Écran").is_some());
    }

    #[test]
    fn word_starts_beat_scattered() {
        let a = score("ea", "Execute All").unwrap();
        let b = score("ea", "research data").unwrap();
        assert!(a > b);
    }

    #[test]
    fn rank_orders_best_first() {
        let items = ["toggle wrap", "new tab", "close tab"];
        let r = rank("tab", &items, |s| s.to_string());
        assert_eq!(r.len(), 2);
        assert_eq!(items[r[0]], "new tab");
    }
}
