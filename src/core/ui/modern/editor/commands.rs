// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    pub(in crate::modern) fn execute_active(&mut self) {
        let t = &self.tabs[self.active];
        let (src, title) = (t.source.clone(), t.title.clone());
        self.execute_source(&src, &title);
    }

    pub(in crate::modern) fn execute_selection(&mut self, ctx: &egui::Context) {
        let t = &self.tabs[self.active];
        let id = editor_id(t.id);
        let range = caret_range(ctx, id).map(|(a, b)| (a.min(b), a.max(b)));
        match range {
            Some((a, b)) if a != b => {
                let src = t.source[char_to_byte(&t.source, a)..char_to_byte(&t.source, b)].to_string();
                let label = format!("{} (selection)", t.title);
                self.execute_source(&src, &label);
            }
            _ => self.notify(Kind::Warn, "Select some code first, or use Execute for the whole script"),
        }
    }

    pub(in crate::modern) fn execute_file_from_disk(&mut self) {
        let Some(path) = crate::shared::pick_open() else { return };
        self.run_path(&path);
    }

    pub(in crate::modern) fn run_path(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path) {
            Ok(src) => {
                let name = path.file_name().map_or_else(|| "script".into(), |n| n.to_string_lossy().into_owned());
                self.lib.touch_recent(path);
                self.execute_source(&src, &name);
            }
            Err(e) => self.notify(Kind::Err, format!("Read failed: {e}")),
        }
    }

    pub(in crate::modern) fn open_find(&mut self, ctx: &egui::Context, replace: bool) {
        let f = &mut self.ed.find;
        f.open = true;
        f.replace_mode = replace;
        f.focus = true;
        self.ed.goto = None;
        let t = &self.tabs[self.active];
        if let Some((a, b)) = caret_range(ctx, editor_id(t.id)).map(|(a, b)| (a.min(b), a.max(b))) {
            let sel = &t.source[char_to_byte(&t.source, a)..char_to_byte(&t.source, b)];
            if !sel.is_empty() && !sel.contains('\n') && sel.chars().count() <= 100 {
                self.ed.find.query = sel.to_string();
            }
        }
    }

    pub(in crate::modern) fn find_step(&mut self, ctx: &egui::Context, forward: bool) {
        let t = &self.tabs[self.active];
        if self.ed.find.query.is_empty() {
            return;
        }
        let ms = find::matches(&t.source, &self.ed.find.query, self.ed.find.case_sensitive);
        let caret = caret_range(ctx, editor_id(t.id)).map_or(0, |(a, b)| if forward { a.max(b) } else { a.min(b) });
        let pick = if forward { find::next(&ms, caret) } else { find::prev(&ms, caret) };
        match pick {
            Some(i) => {
                let m = ms[i].clone();
                self.ed.find.current = Some(i);
                self.select_range(ctx, m.start, m.end);
            }
            None => {
                self.ed.find.current = None;
                self.set_status(Kind::Warn, "No matches");
            }
        }
    }

    pub(super) fn select_range(&mut self, ctx: &egui::Context, start: usize, end: usize) {
        let id = editor_id(self.tab_id());
        let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(start), CCursor::new(end))));
        egui::TextEdit::store_state(ctx, id, st);
        self.ed.reveal = Some(start);
    }

    pub(super) fn replace_current(&mut self, ctx: &egui::Context) {
        let t = &self.tabs[self.active];
        let ms = find::matches(&t.source, &self.ed.find.query, self.ed.find.case_sensitive);
        let sel = caret_range(ctx, editor_id(t.id)).map(|(a, b)| (a.min(b), a.max(b)));
        let hit = ms.iter().find(|m| sel == Some((m.start, m.end))).cloned();
        match hit {
            Some(m) => {
                let (text, caret) = find::replace_one(&t.source, &m, &self.ed.find.replace);
                self.tabs[self.active].source = text;
                self.select_range(ctx, caret, caret);
                self.find_step(ctx, true);
            }
            None => self.find_step(ctx, true),
        }
    }

    pub(super) fn replace_everything(&mut self, ctx: &egui::Context) {
        let f = &self.ed.find;
        let (text, n) = find::replace_all(&self.tabs[self.active].source, &f.query, &f.replace, f.case_sensitive);
        if n == 0 {
            self.set_status(Kind::Warn, "Nothing to replace");
            return;
        }
        self.tabs[self.active].source = text;
        self.ed.find.current = None;
        let _ = ctx;
        self.notify(Kind::Ok, format!("Replaced {n} occurrence{}", if n == 1 { "" } else { "s" }));
    }

    pub(super) fn goto_line(&mut self, ctx: &egui::Context, line: usize) {
        let idx = find::line_to_char(&self.tabs[self.active].source, line.max(1));
        self.select_range(ctx, idx, idx);
        self.ed.focus_editor = true;
    }

    pub(in crate::modern) fn zoom_editor(&mut self, factor: f32) {
        let s = (self.settings.editor_font_size * factor).clamp(9.0, 32.0);
        self.settings.editor_font_size = (s * 2.0).round() / 2.0;
    }

    pub(in crate::modern) fn queue_cmd(&mut self, c: Cmd) {
        if self.page != Page::Home {
            self.page = Page::Editor;
        }
        self.ed.cmd = Some(c);
        self.ed.focus_editor = true;
    }

    pub(in crate::modern) fn editor_position_text(&self) -> String {
        let (l, c, sel) = self.ed.caret;
        let mut s = format!("Ln {l}, Col {c}");
        if sel > 0 {
            s.push_str(&format!("  ({sel} selected)"));
        }
        let indent = if self.settings.use_spaces { format!("Spaces {}", self.settings.tab_size) } else { "Tabs".into() };
        format!("{s}   {indent}")
    }
}
