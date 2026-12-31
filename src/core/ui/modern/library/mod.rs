// SPDX-License-Identifier: AGPL-3.0-or-later
mod dialogs;
mod discover;
mod list;
mod ops;
mod page;
mod preview;
mod rows;

use super::super::config::{Session, Settings};
use super::fuzzy;
use super::icons::{self, Icon};
use super::scripts::{self, normalize_tags, Scan, ScriptEntry, Tags};
use super::syntax;
use super::theme::{self, BORDER, DIM, ERR, TEXT};
use super::util::{age, human_size};
use super::widgets::{self, Style};
use super::ModernApp;
use crate::shared::Kind;
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use rows::{build_rows, Row};

const PREVIEW_LINES: usize = 60;
const RECENT_CAP: usize = 30;
const ROW_H: f32 = 30.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Name,
    Modified,
    Size,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    All,
    Favourites,
    Recent,
    Discover,
}

#[derive(Clone, Default)]
pub struct Filter {
    pub search: String,
    pub sort: Sort,
    pub desc: bool,
    pub view: View,
    pub tag: Option<String>,
}

impl Filter {
    fn is_flat(&self) -> bool {
        !self.search.trim().is_empty() || self.view != View::All || self.tag.is_some()
    }
}

enum Prompt {
    NewScript(String),
    NewFolder(String),
    Rename(PathBuf, String),
    Move(Vec<PathBuf>, String),
    Tags(Vec<PathBuf>, String),
    Delete(Vec<PathBuf>),
}

pub struct Library {
    root: PathBuf,
    scan: Scan,
    dirty: bool,
    last_scan: Instant,
    tags: Tags,
    tags_dirty: bool,
    pub favourites: Vec<String>,
    pub recent: Vec<String>,
    filter: Filter,
    open: HashSet<String>,
    selected: Vec<PathBuf>,
    anchor: Option<usize>,
    cur_dir: String,
    preview: Option<(PathBuf, String)>,
    rows: Vec<Row>,
    rows_key: u64,
    version: u64,
    prompt: Option<Prompt>,
    prompt_focus: bool,
    pub discover: discover::DiscoverState,
}

impl Library {
    pub fn new(settings: &Settings, session: &Session) -> Self {
        let root = settings.scripts_path();
        let scan = scripts::scan(&root);
        Self {
            root,
            scan,
            dirty: false,
            last_scan: Instant::now(),
            tags: Tags::load(),
            tags_dirty: false,
            favourites: session.favourites.clone(),
            recent: session.recent.clone(),
            filter: Filter::default(),
            open: HashSet::new(),
            selected: Vec::new(),
            anchor: None,
            cur_dir: String::new(),
            preview: None,
            rows: Vec::new(),
            rows_key: u64::MAX,
            version: 0,
            prompt: None,
            prompt_focus: false,
            discover: discover::DiscoverState::default(),
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn needs_rescan(&self, settings: &Settings, visible: bool) -> bool {
        self.dirty || self.root != settings.scripts_path() || (visible && self.last_scan.elapsed() > Duration::from_secs(3))
    }

    pub fn rescan(&mut self, settings: &Settings) {
        self.root = settings.scripts_path();
        let new = scripts::scan(&self.root);
        if new != self.scan {
            self.scan = new;
            self.version += 1;
            self.preview = None;
        }
        let root = self.root.clone();
        let exists: HashSet<String> = self.scan.files.iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
        let keep = |p: &String| !Path::new(p).starts_with(&root) || exists.contains(p);
        self.favourites.retain(&keep);
        self.recent.retain(&keep);
        self.selected.retain(|p| exists.contains(&*p.to_string_lossy()));
        self.dirty = false;
        self.last_scan = Instant::now();
    }

    pub fn script_count(&self) -> usize {
        self.scan.files.len()
    }

    pub fn files(&self) -> &[ScriptEntry] {
        &self.scan.files
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn truncated(&self) -> bool {
        self.scan.truncated
    }

    pub fn touch_recent(&mut self, p: &Path) {
        let s = p.to_string_lossy().into_owned();
        self.recent.retain(|x| *x != s);
        self.recent.insert(0, s);
        self.recent.truncate(RECENT_CAP);
    }

    pub fn is_fav(&self, p: &Path) -> bool {
        self.favourites.iter().any(|x| *x == p.to_string_lossy())
    }

    pub fn save_tags_if_dirty(&mut self) {
        if self.tags_dirty {
            self.tags_dirty = false;
            if let Err(e) = self.tags.save() {
                eprintln!("rakione ui: cannot save tags: {e}");
            }
        }
    }

    fn move_keys(&mut self, old: &Path, new: &Path) {
        let (o, n) = (old.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());
        let prefix = format!("{o}/");
        let fix = |v: &mut Vec<String>| {
            for x in v.iter_mut() {
                if *x == o {
                    *x = n.clone();
                } else if let Some(rest) = x.strip_prefix(&prefix) {
                    *x = format!("{n}/{rest}");
                }
            }
        };
        fix(&mut self.favourites);
        fix(&mut self.recent);
        self.tags.moved(old, new);
        self.tags_dirty = true;
        self.selected.clear();
        self.preview = None;
        self.dirty = true;
    }

    fn drop_keys(&mut self, path: &Path) {
        let s = path.to_string_lossy().into_owned();
        let prefix = format!("{s}/");
        self.favourites.retain(|x| *x != s && !x.starts_with(&prefix));
        self.recent.retain(|x| *x != s && !x.starts_with(&prefix));
        self.tags.removed(path);
        self.tags_dirty = true;
        self.selected.retain(|p| p != path && !p.starts_with(path));
        self.preview = None;
        self.dirty = true;
    }

    pub(super) fn entry_of(&self, p: &Path) -> Option<&ScriptEntry> {
        self.scan.files.iter().find(|e| e.path == p)
    }

    fn rows(&mut self) -> &[Row] {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        self.version.hash(&mut h);
        self.filter.search.hash(&mut h);
        (self.filter.sort as u8, self.filter.desc, self.filter.view as u8, &self.filter.tag).hash(&mut h);
        let mut open: Vec<&String> = self.open.iter().collect();
        open.sort();
        open.hash(&mut h);
        self.favourites.hash(&mut h);
        self.recent.len().hash(&mut h);
        self.tags.serialize().hash(&mut h);
        let key = h.finish();
        if key != self.rows_key {
            self.rows_key = key;
            self.rows = build_rows(&self.scan, &self.tags, &self.favourites, &self.recent, &self.filter, &self.open);
        }
        &self.rows
    }
}
