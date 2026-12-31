// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::config::{config_dir, escape, unescape, write_config};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const EXTENSIONS: &[&str] = &["lua", "luau", "txt"];
const MAX_FILES: usize = 5000;
const MAX_DEPTH: usize = 8;
const PREVIEW_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptEntry {
    pub path: PathBuf,
    pub rel: String,
    pub size: u64,
    pub modified: SystemTime,
}

impl ScriptEntry {
    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }

    pub fn dir(&self) -> &str {
        self.rel.rfind('/').map_or("", |i| &self.rel[..i])
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Scan {
    pub files: Vec<ScriptEntry>,
    pub dirs: Vec<String>,
    pub truncated: bool,
}

pub fn is_script(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn scan(root: &Path) -> Scan {
    let mut out = Scan::default();
    walk(root, root, 0, &mut out);
    out.files.sort_by(|a, b| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()));
    out.dirs.sort_by_key(|d| d.to_lowercase());
    out
}

fn rel_of(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Scan) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        if out.files.len() >= MAX_FILES {
            out.truncated = true;
            return;
        }
        let path = ent.path();
        let Ok(ft) = ent.file_type() else { continue };
        let hidden = ent.file_name().to_string_lossy().starts_with('.');
        if hidden {
            continue;
        }
        if ft.is_dir() {
            if depth < MAX_DEPTH {
                out.dirs.push(rel_of(root, &path));
                walk(root, &path, depth + 1, out);
            }
        } else if (ft.is_file() || ft.is_symlink()) && is_script(&path) {
            let Ok(md) = std::fs::metadata(&path) else { continue };
            if !md.is_file() {
                continue;
            }
            out.files.push(ScriptEntry {
                rel: rel_of(root, &path),
                size: md.len(),
                modified: md.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
            });
        }
    }
}

pub fn preview(path: &Path, max_lines: usize) -> Result<String, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.take(PREVIEW_BYTES).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    Ok(text.lines().take(max_lines).collect::<Vec<_>>().join("\n"))
}

pub fn valid_rel(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && !n.starts_with('/')
        && n.split('/').all(|c| {
            !c.is_empty() && c != "." && c != ".." && !c.contains('\\') && !c.contains('\0') && c.len() <= 200
        })
}

pub fn with_extension(name: &str) -> String {
    if is_script(Path::new(name)) {
        name.to_string()
    } else {
        format!("{name}.luau")
    }
}

pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .unwrap_or(first)
}

pub fn create_script(root: &Path, rel: &str) -> Result<PathBuf, String> {
    if !valid_rel(rel) {
        return Err("Invalid script name".into());
    }
    let path = root.join(with_extension(rel.trim()));
    if path.exists() {
        return Err(format!("{} already exists", rel.trim()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, "").map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn create_folder(root: &Path, rel: &str) -> Result<PathBuf, String> {
    if !valid_rel(rel) {
        return Err("Invalid folder name".into());
    }
    let path = root.join(rel.trim());
    if path.exists() {
        return Err(format!("{} already exists", rel.trim()));
    }
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let n = new_name.trim();
    if !valid_rel(n) || n.contains('/') {
        return Err("Invalid name".into());
    }
    let n = if path.is_dir() { n.to_string() } else { with_extension(n) };
    let target = path.with_file_name(&n);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(format!("{n} already exists"));
    }
    std::fs::rename(path, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn move_to(root: &Path, path: &Path, dest_rel: &str) -> Result<PathBuf, String> {
    let dest_rel = dest_rel.trim().trim_matches('/');
    let dir = if dest_rel.is_empty() {
        root.to_path_buf()
    } else if valid_rel(dest_rel) {
        root.join(dest_rel)
    } else {
        return Err("Invalid folder".into());
    };
    let name = path.file_name().ok_or("No file name")?;
    let target = dir.join(name);
    if target == path {
        return Ok(target);
    }
    if path.is_dir() && target.starts_with(path) {
        return Err("Cannot move a folder into itself".into());
    }
    if target.exists() {
        return Err(format!("{} already exists there", name.to_string_lossy()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::rename(path, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn duplicate(path: &Path) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("No parent folder")?;
    let name = path.file_name().ok_or("No file name")?.to_string_lossy().into_owned();
    let target = unique_path(dir, &name);
    std::fs::copy(path, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub fn delete(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        std::fs::remove_dir_all(path).map_err(|e| e.to_string())
    } else {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

pub fn import(root: &Path, dest_rel: &str, sources: &[PathBuf]) -> Result<usize, String> {
    let dir = if dest_rel.is_empty() { root.to_path_buf() } else { root.join(dest_rel) };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut n = 0;
    for s in sources {
        n += import_one(&dir, s, 0)?;
    }
    Ok(n)
}

fn import_one(dir: &Path, src: &Path, depth: usize) -> Result<usize, String> {
    if src.is_dir() {
        if depth >= MAX_DEPTH {
            return Ok(0);
        }
        let name = src.file_name().ok_or("No folder name")?.to_string_lossy().into_owned();
        let sub = dir.join(name);
        let mut n = 0;
        for ent in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            if ent.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            std::fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
            n += import_one(&sub, &ent.path(), depth + 1)?;
        }
        Ok(n)
    } else if is_script(src) {
        let name = src.file_name().ok_or("No file name")?.to_string_lossy().into_owned();
        std::fs::copy(src, unique_path(dir, &name)).map_err(|e| format!("{name}: {e}"))?;
        Ok(1)
    } else {
        Ok(0)
    }
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Tags {
    map: BTreeMap<String, Vec<String>>,
}

pub fn normalize_tags(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in input.split([',', ' ']) {
        let t = t.trim().trim_start_matches('#').to_lowercase();
        if !t.is_empty() && t.len() <= 24 && !out.contains(&t) {
            out.push(t);
        }
    }
    out.sort();
    out
}

impl Tags {
    pub fn get(&self, path: &Path) -> &[String] {
        self.map.get(&*path.to_string_lossy()).map_or(&[], |v| v.as_slice())
    }

    pub fn set(&mut self, path: &Path, tags: Vec<String>) {
        let key = path.to_string_lossy().into_owned();
        if tags.is_empty() {
            self.map.remove(&key);
        } else {
            self.map.insert(key, tags);
        }
    }

    pub fn moved(&mut self, from: &Path, to: &Path) {
        let from_s = from.to_string_lossy().into_owned();
        let prefix = format!("{from_s}/");
        let keys: Vec<String> =
            self.map.keys().filter(|k| **k == from_s || k.starts_with(&prefix)).cloned().collect();
        for k in keys {
            if let Some(v) = self.map.remove(&k) {
                let new = format!("{}{}", to.to_string_lossy(), &k[from_s.len()..]);
                self.map.insert(new, v);
            }
        }
    }

    pub fn removed(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        let prefix = format!("{s}/");
        self.map.retain(|k, _| *k != s && !k.starts_with(&prefix));
    }

    pub fn all(&self) -> Vec<String> {
        let mut v: Vec<String> = self.map.values().flatten().cloned().collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for (k, v) in &self.map {
            out.push_str(&format!("{}\t{}\n", escape(k), v.join(",")));
        }
        out
    }

    pub fn parse(text: &str) -> Self {
        let mut t = Self::default();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let tags = normalize_tags(v);
                if !tags.is_empty() {
                    t.map.insert(unescape(k), tags);
                }
            }
        }
        t
    }

    pub fn load() -> Self {
        std::fs::read_to_string(config_dir().join("library_tags.conf"))
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        write_config("library_tags.conf", &self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rakione-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scan_lists_scripts_dirs_and_skips_hidden() {
        let d = tmp("scan");
        std::fs::create_dir_all(d.join("sub/deep")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join("b.lua"), "x").unwrap();
        std::fs::write(d.join("A.LUAU"), "x").unwrap();
        std::fs::write(d.join("sub/c.txt"), "x").unwrap();
        std::fs::write(d.join("note.md"), "x").unwrap();
        std::fs::write(d.join(".git/h.lua"), "x").unwrap();
        let s = scan(&d);
        let rels: Vec<&str> = s.files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, vec!["A.LUAU", "b.lua", "sub/c.txt"]);
        assert_eq!(s.dirs, vec!["sub", "sub/deep"]);
        assert_eq!(s.files[2].name(), "c.txt");
        assert_eq!(s.files[2].dir(), "sub");
        assert!(scan(Path::new("/nonexistent/rakione/dir")).files.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn name_validation() {
        assert!(valid_rel("a/b.lua"));
        assert!(!valid_rel("../x"));
        assert!(!valid_rel("/abs"));
        assert!(!valid_rel("a//b"));
        assert!(!valid_rel("  "));
        assert_eq!(with_extension("x"), "x.luau");
        assert_eq!(with_extension("x.lua"), "x.lua");
    }

    #[test]
    fn file_operations_roundtrip() {
        let d = tmp("ops");
        let a = create_script(&d, "sub/a").unwrap();
        assert!(a.ends_with("sub/a.luau"));
        assert!(create_script(&d, "sub/a").is_err());
        assert!(create_script(&d, "../evil").is_err());
        let b = rename(&a, "b").unwrap();
        assert!(b.exists() && !a.exists());
        let c = duplicate(&b).unwrap();
        assert!(c.ends_with("sub/b (2).luau"));
        let m = move_to(&d, &c, "").unwrap();
        assert_eq!(m, d.join("b (2).luau"));
        assert!(move_to(&d, &b, "x/../y").is_err());
        let f = create_folder(&d, "dir").unwrap();
        assert!(move_to(&d, &f, "dir/inner").is_err());
        delete(&m).unwrap();
        delete(&d.join("sub")).unwrap();
        assert!(!d.join("sub").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn import_copies_scripts_only() {
        let src = tmp("imp-src");
        let dst = tmp("imp-dst");
        std::fs::create_dir_all(src.join("pack")).unwrap();
        std::fs::write(src.join("pack/x.lua"), "1").unwrap();
        std::fs::write(src.join("pack/skip.bin"), "1").unwrap();
        std::fs::write(src.join("y.luau"), "2").unwrap();
        let n = import(&dst, "in", &[src.join("pack"), src.join("y.luau"), src.join("y.luau")]).unwrap();
        assert_eq!(n, 3);
        assert!(dst.join("in/pack/x.lua").exists());
        assert!(dst.join("in/y (2).luau").exists());
        assert!(!dst.join("in/pack/skip.bin").exists());
        let _ = std::fs::remove_dir_all(src);
        let _ = std::fs::remove_dir_all(dst);
    }

    #[test]
    fn preview_limits_lines() {
        let d = tmp("prev");
        std::fs::write(d.join("p.lua"), "1\n2\n3\n4").unwrap();
        assert_eq!(preview(&d.join("p.lua"), 2).unwrap(), "1\n2");
        assert!(preview(&d.join("missing.lua"), 2).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn tags_roundtrip_and_follow_moves() {
        let mut t = Tags::default();
        t.set(Path::new("/s/a.luau"), normalize_tags("ESP, #Combat esp"));
        t.set(Path::new("/s/dir/b.luau"), vec!["misc".into()]);
        assert_eq!(t.get(Path::new("/s/a.luau")), ["combat", "esp"]);
        assert_eq!(t.all(), vec!["combat", "esp", "misc"]);
        assert_eq!(Tags::parse(&t.serialize()), t);
        t.moved(Path::new("/s/dir"), Path::new("/s/new"));
        assert_eq!(t.get(Path::new("/s/new/b.luau")), ["misc"]);
        t.removed(Path::new("/s/a.luau"));
        assert!(t.get(Path::new("/s/a.luau")).is_empty());
        t.set(Path::new("/s/new/b.luau"), vec![]);
        assert!(t.all().is_empty());
    }

    #[test]
    fn tags_parse_tolerates_garbage() {
        assert_eq!(Tags::parse("no tab here\n\t\n/x\t,,\n"), Tags::default());
    }
}
