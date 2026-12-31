// SPDX-License-Identifier: AGPL-3.0-or-later
use super::icons::Icon;
use super::theme::{self, BORDER, DIM, ERR, TEXT, WARN};
use super::util::{find_all, now_hms};
use super::widgets;
use super::{icons, ModernApp};
use crate::shared::{classify, Kind, Level};
use rakione::core::logging::logpath::{CONSOLE_CLEAR, CONSOLE_TAG};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, Sense, TextFormat};
use std::collections::VecDeque;

#[derive(Clone)]
pub struct Line {
    pub text: String,
    pub level: Level,
    pub ts: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    All,
    Roblox,
    Rakione,
}

fn is_internal(l: &Line) -> bool {
    l.text.trim_start().starts_with("[rakione")
}

#[derive(Default)]
pub struct Model {
    pub lines: VecDeque<Line>,
    pending: Vec<Line>,
    partial: String,
    pub errors: usize,
    pub warnings: usize,
    pub version: u64,
    seen_epoch: u32,
    primed: bool,
}

fn count(l: &Line, dir: isize, m: &mut Model) {
    let add = |v: &mut usize| *v = (*v as isize + dir).max(0) as usize;
    match l.level {
        Level::Error => add(&mut m.errors),
        Level::Warn => add(&mut m.warnings),
        _ => {}
    }
}

impl Model {
    pub fn ingest(&mut self, epoch: u32, fresh: &str, cap: usize, paused: bool) {
        if epoch != self.seen_epoch {
            self.seen_epoch = epoch;
            self.clear();
        }
        let stamp = if self.primed { now_hms() } else { String::new() };
        if !fresh.is_empty() {
            self.partial.push_str(fresh);
            while let Some(i) = self.partial.find('\n') {
                let raw: String = self.partial.drain(..=i).collect();
                let text = raw.trim_end_matches(['\n', '\r']).to_string();
                if text == CONSOLE_CLEAR {
                    self.clear_script_lines();
                    continue;
                }
                let line = Line { level: classify(&text), text, ts: stamp.clone() };
                self.pending.push(line);
            }
        }
        self.primed = true;
        if !paused {
            self.flush(cap);
        }
    }

    fn clear_script_lines(&mut self) {
        self.pending.retain(|l| !l.text.starts_with(CONSOLE_TAG));
        let mut lines = std::mem::take(&mut self.lines);
        lines.retain(|l| {
            let keep = !l.text.starts_with(CONSOLE_TAG);
            if !keep {
                count(l, -1, self);
            }
            keep
        });
        self.lines = lines;
        self.version += 1;
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn flush(&mut self, cap: usize) {
        if !self.pending.is_empty() {
            let mut drained = std::mem::take(&mut self.pending);
            for l in &drained {
                count(l, 1, self);
            }
            self.lines.extend(drained.drain(..));
            self.version += 1;
        }
        self.trim(cap);
    }

    pub fn trim(&mut self, cap: usize) {
        let mut cut = false;
        while self.lines.len() > cap {
            if let Some(l) = self.lines.pop_front() {
                count(&l, -1, self);
                cut = true;
            }
        }
        if cut {
            self.version += 1;
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.pending.clear();
        self.partial.clear();
        self.errors = 0;
        self.warnings = 0;
        self.version += 1;
    }
}

pub struct State {
    pub levels: [bool; 4],
    pub source: Source,
    pub filter: String,
    pub case_sensitive: bool,
    pub paused: bool,
    pub timestamps: bool,
    pub autoscroll: bool,
    pub selection: Option<(usize, usize)>,
    cache: Vec<usize>,
    cache_key: (u64, [bool; 4], Source, String, bool),
}

impl State {
    pub fn new(timestamps: bool, autoscroll: bool) -> Self {
        Self {
            levels: [true; 4],
            source: Source::All,
            filter: String::new(),
            case_sensitive: false,
            paused: false,
            timestamps,
            autoscroll,
            selection: None,
            cache: Vec::new(),
            cache_key: (u64::MAX, [true; 4], Source::All, String::new(), false),
        }
    }

    fn index(l: Level) -> usize {
        match l {
            Level::Error => 0,
            Level::Warn => 1,
            Level::Info => 2,
            Level::Internal => 3,
        }
    }

    pub fn passes(&self, l: &Line) -> bool {
        if !self.levels[Self::index(l.level)] {
            return false;
        }
        match self.source {
            Source::All => {}
            Source::Roblox if is_internal(l) => return false,
            Source::Rakione if !is_internal(l) => return false,
            _ => {}
        }
        self.filter.is_empty() || !find_all(&l.text, &self.filter, self.case_sensitive).is_empty()
    }

    pub fn visible(&mut self, model: &Model) -> &[usize] {
        let key = (model.version, self.levels, self.source, self.filter.clone(), self.case_sensitive);
        if key != self.cache_key {
            self.cache = model.lines.iter().enumerate().filter(|(_, l)| self.passes(l)).map(|(i, _)| i).collect();
            self.cache_key = key;
        }
        &self.cache
    }

    pub fn text_of(&self, model: &Model, indices: impl Iterator<Item = usize>) -> String {
        let mut out = String::new();
        for i in indices {
            if let Some(l) = model.lines.get(i) {
                if self.timestamps && !l.ts.is_empty() {
                    out.push_str(&l.ts);
                    out.push(' ');
                }
                out.push_str(&l.text);
                out.push('\n');
            }
        }
        out
    }

    pub fn selected_text(&self, model: &Model) -> Option<String> {
        let (a, b) = self.selection?;
        let (lo, hi) = (a.min(b), a.max(b));
        let t = self.text_of(model, (lo..=hi).filter(|i| model.lines.get(*i).is_some_and(|l| self.passes(l))));
        (!t.is_empty()).then_some(t)
    }
}

fn level_color(l: Level) -> Color32 {
    theme::level_color(l)
}

fn row_job(l: &Line, st: &State, font: &FontId, selected: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let base = level_color(l.level);
    if st.timestamps {
        let ts = if l.ts.is_empty() { "--:--:--" } else { &l.ts };
        job.append(&format!("{ts}  "), 0.0, TextFormat::simple(font.clone(), DIM));
    }
    let mut last = 0;
    let hits = find_all(&l.text, &st.filter, st.case_sensitive);
    for r in hits {
        job.append(&l.text[last..r.start], 0.0, TextFormat::simple(font.clone(), base));
        let mut f = TextFormat::simple(font.clone(), Color32::BLACK);
        f.background = if selected { Color32::WHITE } else { WARN };
        job.append(&l.text[r.clone()], 0.0, f);
        last = r.end;
    }
    job.append(&l.text[last..], 0.0, TextFormat::simple(font.clone(), base));
    job
}

pub fn lines_view(ui: &mut egui::Ui, st: &mut State, model: &Model, id: &str, font_size: f32) -> Option<String> {
    let acc = theme::accent(ui);
    let font = FontId::monospace(font_size);
    let row_h = ui.painter().fonts_mut(|f| f.row_height(&font)) + 3.0;
    let count = st.visible(model).len();
    let st_ro: &State = &*st;
    let mut copied = None;
    let mut new_sel = st_ro.selection;
    let sel_range = st_ro.selection.map(|(a, b)| (a.min(b), a.max(b)));
    let stick = st_ro.autoscroll && !st_ro.paused;
    egui::ScrollArea::both()
        .id_salt(id)
        .auto_shrink([false, false])
        .min_scrolled_height(0.0)
        .stick_to_bottom(stick)
        .show_rows(ui, row_h, count, |ui, range| {
            let width = ui.available_width().max(200.0);
            for vi in range {
                let mi = st_ro.cache[vi];
                let Some(line) = model.lines.get(mi) else { continue };
                let selected = sel_range.is_some_and(|(lo, hi)| mi >= lo && mi <= hi);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_h), Sense::click());
                if selected {
                    ui.painter().rect_filled(rect, 0.0, acc.alpha(46));
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 0.0, Color32::from_white_alpha(8));
                }
                if line.level == Level::Error {
                    ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(2.0, row_h)), 0.0, ERR);
                }
                let galley = ui.painter().layout_job(row_job(line, st_ro, &font, selected));
                let pos = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
                ui.painter().with_clip_rect(rect).galley(pos, galley, TEXT);
                if resp.clicked() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    match (shift, new_sel) {
                        (true, Some((a, _))) => new_sel = Some((a, mi)),
                        _ => {
                            new_sel = Some((mi, mi));
                            copied = Some(line.text.clone());
                        }
                    }
                }
                resp.on_hover_text("Click to copy, Shift+click to select a range");
            }
        });
    st.selection = new_sel;
    copied
}

pub fn tail_view(ui: &mut egui::Ui, model: &Model, font_size: f32) -> Option<String> {
    if model.lines.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("No log output yet").small().color(DIM));
        });
        return None;
    }
    let font = FontId::monospace(font_size);
    let row_h = ui.painter().fonts_mut(|f| f.row_height(&font)) + 3.0;
    let fit = ((ui.available_height() / row_h) as usize).max(1);
    let mut copied = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    for line in model.lines.iter().skip(model.lines.len().saturating_sub(fit)) {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 0.0, Color32::from_white_alpha(8));
        }
        if line.level == Level::Error {
            ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(2.0, row_h)), 0.0, ERR);
        }
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let ts = if line.ts.is_empty() { "--:--:--" } else { &line.ts };
        job.append(&format!("{ts}  "), 0.0, TextFormat::simple(font.clone(), DIM));
        job.append(&line.text, 0.0, TextFormat::simple(font.clone(), level_color(line.level)));
        let galley = ui.painter().layout_job(job);
        let pos = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).galley(pos, galley, TEXT);
        if resp.on_hover_text("Click to copy").clicked() {
            copied = Some(line.text.clone());
        }
    }
    copied
}

fn level_chip(ui: &mut egui::Ui, st: &mut State, idx: usize, name: &str) {
    let on = st.levels[idx];
    if widgets::chip(ui, name, on).clicked() {
        st.levels[idx] = !on;
    }
}

impl ModernApp {
    fn console_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            widgets::segmented(ui, &mut self.console.source, &[(Source::All, "All"), (Source::Roblox, "Roblox"), (Source::Rakione, "Rakione")]);
            for (idx, name) in ["Errors", "Warnings", "Output", "Internal"].into_iter().enumerate() {
                level_chip(ui, &mut self.console, idx, name);
            }
        });
        ui.horizontal(|ui| {
            widgets::search_field(ui, &mut self.console.filter, "Filter lines", 220.0);
            if widgets::chip(ui, "Aa", self.console.case_sensitive).on_hover_text("Match case").clicked() {
                self.console.case_sensitive = !self.console.case_sensitive;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Clear, "Clear the console").clicked() {
                    self.clear_console();
                }
                if icons::button(ui, Icon::Save, "Save visible lines to a file").clicked() {
                    self.save_console();
                }
                if icons::button(ui, Icon::Copy, "Copy selected lines, or all visible lines").clicked() {
                    self.copy_console(ui.ctx());
                }
                let paused = self.console.paused;
                let pause_tip = if paused { "Resume" } else { "Pause" };
                if icons::toggle(ui, Icon::Pause, paused, pause_tip).clicked() {
                    self.console.paused = !paused;
                    if paused {
                        self.console_resume();
                    }
                }
                if widgets::chip(ui, "Follow", self.console.autoscroll).on_hover_text("Stick to the newest line").clicked() {
                    self.console.autoscroll = !self.console.autoscroll;
                }
                if widgets::chip(ui, "Time", self.console.timestamps).on_hover_text("Show receive time").clicked() {
                    self.console.timestamps = !self.console.timestamps;
                }
            });
        });
    }

    pub(super) fn console_resume(&mut self) {
        self.console.paused = false;
        self.model.flush(self.settings.max_lines);
    }

    pub(super) fn clear_console(&mut self) {
        self.model.clear();
        self.console.selection = None;
        self.set_status(Kind::Info, "Console cleared");
    }

    pub(super) fn copy_console(&mut self, ctx: &egui::Context) {
        let visible: Vec<usize> = self.console.visible(&self.model).to_vec();
        let text = self
            .console
            .selected_text(&self.model)
            .unwrap_or_else(|| self.console.text_of(&self.model, visible.into_iter()));
        if text.is_empty() {
            self.notify(Kind::Warn, "Nothing to copy");
        } else {
            let n = text.lines().count();
            ctx.copy_text(text);
            self.notify(Kind::Ok, format!("Copied {n} line{}", if n == 1 { "" } else { "s" }));
        }
    }

    pub(super) fn save_console(&mut self) {
        let visible: Vec<usize> = self.console.visible(&self.model).to_vec();
        let text = self.console.text_of(&self.model, visible.into_iter());
        let Some(path) = crate::shared::pick_save("rakione-console.log") else { return };
        match std::fs::write(&path, text) {
            Ok(()) => self.notify(Kind::Ok, format!("Saved {}", path.display())),
            Err(e) => self.notify(Kind::Err, format!("Save failed: {e}")),
        }
    }

    pub(super) fn pump_log(&mut self) {
        self.log.poll(&self.settings.log());
        let cap = self.settings.max_lines;
        let fresh = std::mem::take(&mut self.log.fresh);
        self.model.ingest(self.log.epoch, &fresh, cap, self.console.paused);
        self.model.trim(cap);
    }

    pub(super) fn console_page(&mut self, ui: &mut egui::Ui) {
        self.console_toolbar(ui);
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(theme::EDITOR_BG)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.console_lines(ui, "console_page");
            });
    }

    pub(super) fn console_summary(&self) -> String {
        let mut s = format!(
            "{} lines, {} errors, {} warnings",
            self.model.lines.len(),
            self.model.errors,
            self.model.warnings
        );
        if self.console.paused {
            s.push_str(&format!(", paused ({} queued)", self.model.pending()));
        }
        s
    }

    pub(super) fn console_lines(&mut self, ui: &mut egui::Ui, id: &str) {
        if self.model.lines.is_empty() {
            widgets::empty_state(ui, "No log output yet", &rakione::core::logging::shown(&format!("Watching {}", self.settings.log())));
            return;
        }
        if self.console.visible(&self.model).is_empty() {
            widgets::empty_state(ui, "No lines match the filters", "Adjust the level, source or text filter.");
            return;
        }
        let size = self.settings.editor_font_size - 0.5;
        if let Some(line) = lines_view(ui, &mut self.console, &self.model, id, size) {
            ui.ctx().copy_text(line);
            self.set_status(Kind::Ok, "Line copied");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(text: &str) -> Model {
        let mut m = Model::default();
        m.ingest(0, text, 1000, false);
        m
    }

    const LOG: &str = "[rakione 1 12:00:00.000] hooked\n[roblox] hello\n[roblox] Warning: hm\n[roblox] Error: boom\n[rakione 1 12:00:01.000] ERROR exec: resume error: x\n";

    #[test]
    fn parses_lines_levels_and_counters() {
        let m = model(LOG);
        assert_eq!(m.lines.len(), 5);
        assert_eq!((m.errors, m.warnings), (2, 1));
        assert!(m.lines[0].ts.is_empty());
    }

    #[test]
    fn partial_lines_wait_for_newline() {
        let mut m = Model::default();
        m.ingest(0, "[roblox] he", 100, false);
        assert!(m.lines.is_empty());
        m.ingest(0, "llo\n", 100, false);
        assert_eq!(m.lines[0].text, "[roblox] hello");
        assert!(!m.lines[0].ts.is_empty());
    }

    #[test]
    fn cap_trims_oldest_and_counters() {
        let mut m = model(LOG);
        m.trim(1);
        assert_eq!(m.lines.len(), 1);
        assert_eq!((m.errors, m.warnings), (1, 0));
    }

    #[test]
    fn pause_queues_until_flush() {
        let mut m = Model::default();
        m.ingest(0, "[roblox] a\n", 100, true);
        assert!(m.lines.is_empty());
        assert_eq!(m.pending(), 1);
        m.flush(100);
        assert_eq!(m.lines.len(), 1);
    }

    #[test]
    fn epoch_change_clears() {
        let mut m = model(LOG);
        m.ingest(1, "[roblox] new\n", 100, false);
        assert_eq!(m.lines.len(), 1);
        assert_eq!(m.errors, 0);
    }

    #[test]
    fn filters_combine() {
        let m = model(LOG);
        let mut st = State::new(false, true);
        st.levels[0] = false;
        assert_eq!(st.visible(&m).len(), 3);
        st.source = Source::Roblox;
        assert_eq!(st.visible(&m).len(), 2);
        st.filter = "HELLO".into();
        assert_eq!(st.visible(&m).len(), 1);
        st.case_sensitive = true;
        assert!(st.visible(&m).is_empty());
    }

    #[test]
    fn selected_text_respects_filters_and_order() {
        let m = model(LOG);
        let mut st = State::new(false, true);
        st.selection = Some((3, 1));
        assert_eq!(
            st.selected_text(&m).unwrap(),
            "[roblox] hello\n[roblox] Warning: hm\n[roblox] Error: boom\n"
        );
        st.levels[1] = false;
        assert!(!st.selected_text(&m).unwrap().contains("Warning"));
    }

    #[test]
    fn rconsoleclear_drops_only_script_lines() {
        let mut m = Model::default();
        m.ingest(0, "[roblox] a\n[console] Error: b\n", 100, false);
        m.ingest(0, "[console:clear]\n[console] c\n", 100, false);
        let left: Vec<&str> = m.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(left, ["[roblox] a", "[console] c"]);
        assert_eq!(m.errors, 0);
    }
}
