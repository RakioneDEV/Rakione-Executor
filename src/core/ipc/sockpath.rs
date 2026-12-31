// SPDX-License-Identifier: AGPL-3.0-or-later
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

fn path(chosen: Option<String>, runtime: Option<String>, uid: u32) -> PathBuf {
    let set = |v: Option<String>| v.filter(|v| !v.is_empty()).map(PathBuf::from);
    set(chosen).unwrap_or_else(|| match set(runtime) {
        Some(dir) => dir.join("rakione/rakione.sock"),
        None => PathBuf::from(format!("/tmp/rakione-{uid}/rakione.sock")),
    })
}

fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn from_env() -> String {
    let var = |name: &str| std::env::var(name).ok();
    path(var("RAKIONE_SOCK"), var("XDG_RUNTIME_DIR"), uid()).to_string_lossy().into_owned()
}

pub fn prepare(sock: &str) -> std::io::Result<()> {
    let Some(dir) = Path::new(sock).parent() else { return Ok(()) };
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    if Path::new(sock) != path(None, std::env::var("XDG_RUNTIME_DIR").ok(), uid()) {
        return Ok(());
    }
    private(dir, uid())
}

fn private(dir: &Path, uid: u32) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0 {
        return Ok(());
    }
    Err(std::io::Error::other(format!("{} is not a private folder of this user", dir.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn order_of_places() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(path(s("/a/b.sock"), s("/run/user/7"), 7), Path::new("/a/b.sock"));
        assert_eq!(path(s(""), s("/run/user/7"), 7), Path::new("/run/user/7/rakione/rakione.sock"));
        assert_eq!(path(None, None, 7), Path::new("/tmp/rakione-7/rakione.sock"));
    }

    #[test]
    fn only_a_private_folder_is_accepted() {
        let dir = std::env::temp_dir().join(format!("rakione-sockpath-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o700);
        assert!(private(&dir, uid()).is_ok());
        assert!(private(&dir, uid() + 1).is_err());
        mode(0o755);
        assert!(private(&dir, uid()).is_err());
        let link = dir.with_extension("link");
        mode(0o700);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(private(&link, uid()).is_err());
        std::fs::remove_file(&link).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
