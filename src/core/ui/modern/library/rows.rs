// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Dir { rel: String, depth: usize, open: bool, count: usize },
    File { idx: usize, depth: usize },
}

fn parent_of(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

fn cmp_entries(a: &ScriptEntry, b: &ScriptEntry, f: &Filter) -> std::cmp::Ordering {
    let ord = match f.sort {
        Sort::Name => a.rel.to_lowercase().cmp(&b.rel.to_lowercase()),
        Sort::Modified => b.modified.cmp(&a.modified),
        Sort::Size => b.size.cmp(&a.size),
    };
    if f.desc {
        ord.reverse()
    } else {
        ord
    }
}

pub fn build_rows(scan: &Scan, tags: &Tags, favs: &[String], recent: &[String], f: &Filter, open: &HashSet<String>) -> Vec<Row> {
    if f.is_flat() {
        let q = f.search.trim();
        let mut hits: Vec<(i32, usize)> = Vec::new();
        for (i, e) in scan.files.iter().enumerate() {
            let p = e.path.to_string_lossy();
            let in_view = match f.view {
                View::All => true,
                View::Favourites => favs.iter().any(|x| *x == p),
                View::Recent => recent.iter().any(|x| *x == p),
                View::Discover => false,
            };
            if !in_view || f.tag.as_ref().is_some_and(|t| !tags.get(&e.path).contains(t)) {
                continue;
            }
            let tag_text = tags.get(&e.path).join(" ");
            let score = fuzzy::score(q, &format!("{} {tag_text}", e.rel)).or_else(|| fuzzy::score(q, &tag_text));
            if let Some(s) = score {
                hits.push((s, i));
            }
        }
        if !q.is_empty() {
            hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        } else if f.view == View::Recent {
            let pos = |i: usize| recent.iter().position(|x| *x == scan.files[i].path.to_string_lossy()).unwrap_or(usize::MAX);
            hits.sort_by_key(|h| pos(h.1));
        } else {
            hits.sort_by(|a, b| cmp_entries(&scan.files[a.1], &scan.files[b.1], f));
        }
        return hits.into_iter().map(|(_, idx)| Row::File { idx, depth: 0 }).collect();
    }
    let mut rows = Vec::new();
    tree_rows(scan, f, open, "", 0, &mut rows);
    rows
}

fn tree_rows(scan: &Scan, f: &Filter, open: &HashSet<String>, dir: &str, depth: usize, out: &mut Vec<Row>) {
    for d in scan.dirs.iter().filter(|d| parent_of(d) == dir) {
        let is_open = open.contains(d.as_str());
        let prefix = format!("{d}/");
        let count = scan.files.iter().filter(|e| e.rel.starts_with(&prefix)).count();
        out.push(Row::Dir { rel: d.clone(), depth, open: is_open, count });
        if is_open {
            tree_rows(scan, f, open, d, depth + 1, out);
        }
    }
    let mut files: Vec<usize> = scan.files.iter().enumerate().filter(|(_, e)| e.dir() == dir).map(|(i, _)| i).collect();
    files.sort_by(|a, b| cmp_entries(&scan.files[*a], &scan.files[*b], f));
    out.extend(files.into_iter().map(|idx| Row::File { idx, depth }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn entry(rel: &str, size: u64, secs: u64) -> ScriptEntry {
        ScriptEntry {
            path: PathBuf::from(format!("/lib/{rel}")),
            rel: rel.into(),
            size,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
        }
    }

    fn scan() -> Scan {
        Scan {
            files: vec![entry("a.luau", 10, 5), entry("esp/b.luau", 30, 9), entry("esp/deep/c.lua", 20, 1), entry("z.lua", 5, 7)],
            dirs: vec!["esp".into(), "esp/deep".into()],
            truncated: false,
        }
    }

    #[test]
    fn tree_respects_expansion() {
        let s = scan();
        let f = Filter::default();
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &HashSet::new());
        assert_eq!(
            rows,
            vec![
                Row::Dir { rel: "esp".into(), depth: 0, open: false, count: 2 },
                Row::File { idx: 0, depth: 0 },
                Row::File { idx: 3, depth: 0 },
            ]
        );
        let open: HashSet<String> = ["esp".to_string()].into();
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &open);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2], Row::File { idx: 1, depth: 1 });
    }

    #[test]
    fn sorting_modes() {
        let s = scan();
        let mut f = Filter { sort: Sort::Size, ..Default::default() };
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &HashSet::new());
        assert_eq!(rows[1], Row::File { idx: 0, depth: 0 });
        f.desc = true;
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &HashSet::new());
        assert_eq!(rows[1], Row::File { idx: 3, depth: 0 });
        f.sort = Sort::Modified;
        f.desc = false;
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &HashSet::new());
        assert_eq!(rows[1], Row::File { idx: 3, depth: 0 });
    }

    #[test]
    fn search_is_flat_and_fuzzy() {
        let s = scan();
        let f = Filter { search: "eb".into(), ..Default::default() };
        let rows = build_rows(&s, &Tags::default(), &[], &[], &f, &HashSet::new());
        assert_eq!(rows, vec![Row::File { idx: 1, depth: 0 }]);
        let none = Filter { search: "qqq".into(), ..Default::default() };
        assert!(build_rows(&s, &Tags::default(), &[], &[], &none, &HashSet::new()).is_empty());
    }

    #[test]
    fn views_and_tags_filter() {
        let s = scan();
        let mut tags = Tags::default();
        tags.set(Path::new("/lib/z.lua"), vec!["util".into()]);
        let favs = vec!["/lib/a.luau".to_string()];
        let f = Filter { view: View::Favourites, ..Default::default() };
        assert_eq!(build_rows(&s, &tags, &favs, &[], &f, &HashSet::new()), vec![Row::File { idx: 0, depth: 0 }]);
        let f = Filter { tag: Some("util".into()), ..Default::default() };
        assert_eq!(build_rows(&s, &tags, &favs, &[], &f, &HashSet::new()), vec![Row::File { idx: 3, depth: 0 }]);
        let f = Filter { search: "util".into(), ..Default::default() };
        assert_eq!(build_rows(&s, &tags, &favs, &[], &f, &HashSet::new()), vec![Row::File { idx: 3, depth: 0 }]);
        let recent = vec!["/lib/z.lua".to_string(), "/lib/a.luau".to_string()];
        let f = Filter { view: View::Recent, ..Default::default() };
        let rows = build_rows(&s, &tags, &[], &recent, &f, &HashSet::new());
        assert_eq!(rows, vec![Row::File { idx: 3, depth: 0 }, Row::File { idx: 0, depth: 0 }]);
    }
}
