// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    fn rel_of(&self, p: &Path) -> String {
        p.strip_prefix(self.lib.root()).unwrap_or(p).to_string_lossy().into_owned()
    }

    pub(in crate::modern) fn path_moved(&mut self, old: &Path, new: &Path) {
        self.lib.move_keys(old, new);
        let (o, n) = (old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());
        let prefix = format!("{o}/");
        for x in &mut self.settings.autoexec {
            if *x == o {
                *x = n.clone();
            } else if let Some(rest) = x.strip_prefix(&prefix) {
                *x = format!("{n}/{rest}");
            }
        }
        for t in &mut self.tabs {
            if let Some(p) = &t.path {
                if p == old {
                    t.path = Some(new.to_path_buf());
                } else if let Ok(rest) = p.strip_prefix(old) {
                    t.path = Some(new.join(rest));
                }
            }
        }
    }

    pub(super) fn lib_create_script(&mut self, name: &str) {
        let root = self.lib.root().to_path_buf();
        match scripts::create_script(&root, name) {
            Ok(p) => {
                self.lib.mark_dirty();
                self.notify(Kind::Ok, format!("Created {}", self.rel_of(&p)));
                self.open_path(p);
            }
            Err(e) => self.notify(Kind::Err, format!("Create failed: {e}")),
        }
    }

    pub(super) fn lib_create_folder(&mut self, name: &str) {
        let root = self.lib.root().to_path_buf();
        match scripts::create_folder(&root, name) {
            Ok(p) => {
                let rel = self.rel_of(&p);
                self.lib.open.insert(rel.clone());
                self.lib.mark_dirty();
                self.notify(Kind::Ok, format!("Created folder {rel}"));
            }
            Err(e) => self.notify(Kind::Err, format!("Create failed: {e}")),
        }
    }

    pub(super) fn lib_rename(&mut self, path: &Path, name: &str) {
        match scripts::rename(path, name) {
            Ok(new) => {
                self.path_moved(path, &new);
                self.notify(Kind::Ok, format!("Renamed to {}", new.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
            }
            Err(e) => self.notify(Kind::Err, format!("Rename failed: {e}")),
        }
    }

    pub(super) fn lib_move(&mut self, paths: &[PathBuf], dest: &str) {
        let root = self.lib.root().to_path_buf();
        let mut moved = 0;
        for p in paths {
            match scripts::move_to(&root, p, dest) {
                Ok(new) => {
                    if new != *p {
                        self.path_moved(p, &new);
                        moved += 1;
                    }
                }
                Err(e) => self.notify(Kind::Err, format!("Move failed: {e}")),
            }
        }
        if moved > 0 {
            self.notify(Kind::Ok, format!("Moved {moved} item{}", if moved == 1 { "" } else { "s" }));
        }
    }

    pub(super) fn lib_delete(&mut self, paths: &[PathBuf]) {
        let mut n = 0;
        for p in paths {
            match scripts::delete(p) {
                Ok(()) => {
                    self.lib.drop_keys(p);
                    self.settings.autoexec.retain(|x| Path::new(x) != p.as_path() && !Path::new(x).starts_with(p));
                    n += 1;
                }
                Err(e) => self.notify(Kind::Err, format!("Delete failed: {e}")),
            }
        }
        if n > 0 {
            self.notify(Kind::Ok, format!("Deleted {n} item{}", if n == 1 { "" } else { "s" }));
        }
    }

    pub(super) fn lib_duplicate(&mut self, path: &Path) {
        match scripts::duplicate(path) {
            Ok(p) => {
                self.lib.mark_dirty();
                self.notify(Kind::Ok, format!("Duplicated as {}", self.rel_of(&p)));
            }
            Err(e) => self.notify(Kind::Err, format!("Duplicate failed: {e}")),
        }
    }

    pub(super) fn lib_toggle_fav(&mut self, paths: &[PathBuf]) {
        let all_fav = paths.iter().all(|p| self.lib.is_fav(p));
        for p in paths {
            let s = p.to_string_lossy().into_owned();
            self.lib.favourites.retain(|x| *x != s);
            if !all_fav {
                self.lib.favourites.push(s);
            }
        }
    }

    pub(super) fn lib_toggle_autoexec(&mut self, paths: &[PathBuf]) {
        let on = |s: &Settings, p: &Path| s.autoexec.iter().any(|x| Path::new(x) == p);
        let all_on = paths.iter().all(|p| on(&self.settings, p));
        for p in paths {
            let s = p.to_string_lossy().into_owned();
            self.settings.autoexec.retain(|x| *x != s);
            if !all_on {
                self.settings.autoexec.push(s);
            }
        }
        if !all_on && !self.settings.autoexec_enabled {
            self.notify(Kind::Info, "Flagged. Turn on auto-execute in Settings, General, to use it");
        }
    }

    pub(super) fn lib_run(&mut self, paths: &[PathBuf]) {
        for p in paths {
            self.run_path(p);
        }
    }

    pub(super) fn lib_select(&mut self, ctx: &egui::Context, row_idx: usize, file: usize, rows_len: usize) {
        let (ctrl, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let path = self.lib.scan.files[file].path.clone();
        if shift {
            if let Some(a) = self.lib.anchor {
                let (lo, hi) = (a.min(row_idx), a.max(row_idx).min(rows_len.saturating_sub(1)));
                let range: Vec<PathBuf> = self.lib.rows[lo..=hi]
                    .iter()
                    .filter_map(|r| if let Row::File { idx, .. } = r { Some(self.lib.scan.files[*idx].path.clone()) } else { None })
                    .collect();
                self.lib.selected = range;
                return;
            }
        }
        if ctrl {
            if let Some(i) = self.lib.selected.iter().position(|p| *p == path) {
                self.lib.selected.remove(i);
            } else {
                self.lib.selected.push(path);
            }
        } else {
            self.lib.selected = vec![path];
        }
        self.lib.anchor = Some(row_idx);
        self.lib.cur_dir = self.lib.scan.files[file].dir().to_string();
        self.lib.preview = None;
    }
}
