// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::{Component, Path, PathBuf};

const BLOCKED_EXTS: &[&str] = &[
    "exe", "com", "scr", "pif", "cpl", "msc", "bat", "cmd", "ps1", "psd1", "vbs", "vbe", "js",
    "jse", "wsf", "wsh", "hta", "scf", "lnk", "zip", "rar", "7z", "cab", "iso", "img", "xml",
    "msi", "msp", "reg", "inf", "url",
    "dll", "ws", "sh", "bash", "bin", "app", "deb", "run", "jar",
    "application", "chm", "diagcab", "website", "xbap", "mst", "pyw", "jnlp", "vhd", "vhdx",
    "appref-ms", "settingcontent-ms", "library-ms", "searchconnector-ms",
];

pub fn root() -> PathBuf {
    let root = if let Ok(p) = std::env::var("RAKIONE_WORKSPACE")
        && !p.is_empty()
    {
        PathBuf::from(p)
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        PathBuf::from(home).join(".rakione").join("workspace")
    };
    let _ = std::fs::create_dir_all(&root);
    root
}

pub fn resolve(rel: &str) -> Option<PathBuf> {
    resolve_in(&root(), rel)
}

pub fn resolve_in(root: &Path, rel: &str) -> Option<PathBuf> {
    let normalized = rel.replace('\\', "/");
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return None;
    }
    if normalized.starts_with("//") {
        return None;
    }
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for comp in Path::new(normalized.trim_start_matches('/')).components() {
        match comp {
            Component::Normal(c) => parts.push(c.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let mut p = root.to_path_buf();
    for part in parts {
        p.push(part);
    }
    Some(p)
}

pub fn write_path(rel: &str) -> Result<PathBuf, String> {
    write_path_in(&root(), rel)
}

pub fn write_path_in(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let path = resolve_in(root, rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?;
    if let Some(name) = path.file_name() {
        let name = name.to_string_lossy();
        let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace() || c.is_control());
        if let Some((_, ext)) = name.rsplit_once('.')
            && BLOCKED_EXTS.iter().any(|b| ext.eq_ignore_ascii_case(b))
        {
            return Err(format!("blocked extension '{ext}'"));
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_reject_drive_letters_and_parent_escape() {
        let root = Path::new("/tmp/rakione-ws");
        for path in ["C:/test3", "C:\\test3", "../test4", "../../test4", "/../test"] {
            assert!(resolve_in(root, path).is_none(), "accepted illegal path {path:?}");
        }
        assert_eq!(resolve_in(root, "folder/test.txt").unwrap(), root.join("folder/test.txt"));
        assert_eq!(resolve_in(root, "a/../b").unwrap(), root.join("b"));
    }

    #[test]
    fn write_paths_block_executable_extensions() {
        let root = Path::new("/tmp/rakione-ws");
        for name in ["a.exe", "a.SH", "a.bat", "archive.zip", "x.js"] {
            assert!(write_path_in(root, name).is_err(), "accepted {name}");
        }
        assert!(write_path_in(root, "folder/script.luau").is_ok());
        assert!(write_path_in(root, "notes.txt").is_ok());
    }
}
