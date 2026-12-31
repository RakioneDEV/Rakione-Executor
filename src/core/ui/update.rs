// SPDX-License-Identifier: AGPL-3.0-or-later
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

pub fn start(enabled: bool) -> Receiver<String> {
    let (tx, rx) = channel();
    let exe = std::env::current_exe().unwrap_or_default();
    if enabled && is_installed(&exe) {
        let _ = std::thread::Builder::new().name("rakione-update".into()).spawn(move || {
            if let Some(version) = update(&exe) {
                let _ = tx.send(version);
            }
        });
    }
    rx
}

fn current(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().nth(3)?.join("current").canonicalize().ok()
}

pub fn is_installed(exe: &Path) -> bool {
    current(exe).is_some_and(|folder| exe.parent() == Some(folder.as_path()))
}

fn update(exe: &Path) -> Option<String> {
    let mut command = Command::new(exe.with_file_name("rakione"));
    command.arg("update").stdin(Stdio::null()).stdout(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            libc::nice(19);
            Ok(())
        })
    };
    command.status().ok()?;
    replaced_by(exe)
}

fn replaced_by(exe: &Path) -> Option<String> {
    let folder = current(exe).filter(|folder| exe.parent() != Some(folder.as_path()))?;
    Some(folder.file_name()?.to_str()?.split_once('-')?.0.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn tells_installed_from_development_and_old_from_new() {
        let dir = std::env::temp_dir().join(format!("rakione-ui-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in ["Rakione/versions/0.9.0-aa", "Rakione/versions/0.10.0-bb", "repo/target/release", "latest-build"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        let link = dir.join("Rakione/current");
        symlink(dir.join("Rakione/versions/0.9.0-aa"), &link).unwrap();
        let exe = dir.join("Rakione/versions/0.9.0-aa/ui");

        assert!(is_installed(&exe));
        assert_eq!(replaced_by(&exe), None);
        for other in [dir.join("repo/target/release/ui"), dir.join("latest-build/ui"), PathBuf::new()] {
            assert!(!is_installed(&other), "{}", other.display());
            assert_eq!(replaced_by(&other), None);
        }

        fs::remove_file(&link).unwrap();
        symlink(dir.join("Rakione/versions/0.10.0-bb"), &link).unwrap();
        assert_eq!(replaced_by(&exe).as_deref(), Some("0.10.0"));
        fs::remove_file(&link).unwrap();
        assert_eq!(replaced_by(&exe), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
