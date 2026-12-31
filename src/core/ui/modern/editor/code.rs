// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

impl ModernApp {
    fn pre_edit(&mut self, ctx: &egui::Context, id: egui::Id) {
        let focused = ctx.memory(|m| m.has_focus(id));
        let cmd = self.ed.cmd.take();
        if !focused && cmd.is_none() {
            return;
        }
        let Some((a, b)) = caret_range(ctx, id) else {
            if cmd == Some(Cmd::TriggerComplete) {
                self.ed.cmd = cmd;
            }
            return;
        };
        let s = &self.settings;
        let unit = textops::indent_unit(s.use_spaces, s.tab_size);
        let (auto_indent, auto_close) = (s.auto_indent, s.auto_close);
        let text = self.tabs[self.active].source.as_str();
        let ac_open = self.ed.ac.is_some();
        let act = match cmd {
            Some(Cmd::ToggleComment) => KeyAct::Edit(textops::toggle_comment(text, a, b)),
            Some(Cmd::Duplicate) => KeyAct::Edit(textops::duplicate_line(text, a, b)),
            Some(Cmd::TriggerComplete) => {
                self.ed.ac = None;
                let caret = a.max(b);
                let (start, prefix) = complete::word_before(text, caret);
                let items = complete::candidates(&prefix, text);
                if !items.is_empty() {
                    self.ed.ac = Some(Completion { start, items, sel: 0 });
                }
                KeyAct::None
            }
            None => ctx.input_mut(|i| {
                if ac_open {
                    if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                        return KeyAct::AcMove(1);
                    }
                    if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                        return KeyAct::AcMove(-1);
                    }
                    if i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab) {
                        return KeyAct::AcAccept;
                    }
                    if i.consume_key(Modifiers::NONE, Key::Escape) {
                        return KeyAct::AcClose;
                    }
                }
                if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                    return KeyAct::Edit(textops::indent(text, a, b, &unit, true));
                }
                if i.consume_key(Modifiers::NONE, Key::Tab) {
                    return KeyAct::Edit(textops::indent(text, a, b, &unit, false));
                }
                if auto_indent && i.consume_key(Modifiers::NONE, Key::Enter) {
                    return KeyAct::Edit(textops::newline(text, a, b, &unit));
                }
                if auto_close && i.key_pressed(Key::Backspace) && i.modifiers.is_none() {
                    if let Some(e) = textops::backspace_pair(text, a, b) {
                        i.consume_key(Modifiers::NONE, Key::Backspace);
                        return KeyAct::Edit(e);
                    }
                }
                if auto_close {
                    let pos = i.events.iter().position(|e| {
                        matches!(e, Event::Text(t) if t.chars().count() == 1 && "()[]{}\"'".contains(t.as_str()))
                    });
                    if let Some(p) = pos {
                        if let Event::Text(t) = &i.events[p] {
                            let ch = t.chars().next().unwrap_or(' ');
                            if let Some(e) = textops::auto_close(text, a, b, ch) {
                                i.events.remove(p);
                                return KeyAct::Edit(e);
                            }
                        }
                    }
                }
                KeyAct::None
            }),
        };
        match act {
            KeyAct::None => {}
            KeyAct::Edit(e) => {
                self.apply_edit(ctx, id, e);
                self.ed.ac = None;
            }
            KeyAct::AcMove(d) => {
                if let Some(ac) = &mut self.ed.ac {
                    let n = ac.items.len() as i32;
                    ac.sel = (ac.sel as i32 + d).rem_euclid(n) as usize;
                }
            }
            KeyAct::AcAccept => self.accept_completion(ctx, id),
            KeyAct::AcClose => self.ed.ac = None,
        }
    }

    fn apply_edit(&mut self, ctx: &egui::Context, id: egui::Id, e: Edit) {
        self.tabs[self.active].source = e.text;
        let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(e.start), CCursor::new(e.end))));
        egui::TextEdit::store_state(ctx, id, st);
    }

    fn accept_completion(&mut self, ctx: &egui::Context, id: egui::Id) {
        let Some(ac) = self.ed.ac.take() else { return };
        let Some((a, b)) = caret_range(ctx, id) else { return };
        let word = ac.items[ac.sel.min(ac.items.len() - 1)].clone();
        let e = textops::replace_range(&self.tabs[self.active].source, ac.start, a.max(b), &word);
        self.apply_edit(ctx, id, e);
    }

    fn update_completion(&mut self, text: &str, caret: usize, typed: bool) {
        let (start, prefix) = complete::word_before(text, caret);
        let open_here = self.ed.ac.as_ref().is_some_and(|a| a.start == start);
        let n = prefix.chars().count();
        if n == 0 || (!open_here && !(typed && n >= 2)) {
            self.ed.ac = None;
            return;
        }
        let items = complete::candidates(&prefix, text);
        self.ed.ac = if items.is_empty() {
            None
        } else {
            let sel = self.ed.ac.as_ref().filter(|a| a.start == start).map_or(0, |a| a.sel.min(items.len() - 1));
            Some(Completion { start, items, sel })
        };
    }

    pub(in crate::modern) fn code_area(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let acc = theme::accent(ui);
        let tab_id = self.tab_id();
        let id = editor_id(tab_id);
        self.pre_edit(&ctx, id);
        if self.ed.find.open {
            let text = self.tabs[self.active].source.clone();
            self.ed.find.refresh(&text);
        }

        let s = &self.settings;
        let font = egui::FontId::monospace(s.editor_font_size);
        let (wrap, numbers, hl_line) = (s.word_wrap, s.line_numbers, s.highlight_line);
        let row_h = ui.painter().fonts_mut(|f| f.row_height(&font));
        let glyph = ui.painter().fonts_mut(|f| f.glyph_width(&font, '0'));
        let lines = self.tabs[self.active].source.split('\n').count().max(1);
        let digits = lines.to_string().len().max(2);
        let gutter = if numbers { digits as f32 * glyph + 20.0 } else { 6.0 };
        let rows = ((ui.available_height() / row_h) as usize).max(4);
        let keyword = acc.base;
        let focus_now = std::mem::take(&mut self.ed.focus_editor);
        let reveal = self.ed.reveal.take();
        let mut hovered = false;
        let mut caret_info = self.ed.caret;
        let mut typed = false;
        let mut caret_idx = 0usize;

        egui::Frame::new()
            .fill(EDITOR_BG)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(theme::radius(10))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let scroll = if wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
                scroll.id_salt(("rk_scroll", tab_id)).auto_shrink([false, false]).show(ui, |ui| {
                    let width = ui.available_width();
                    ui.horizontal_top(|ui| {
                        ui.add_space(gutter);
                        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_w: f32| {
                            let mut job = syntax::highlight(buf.as_str(), &font, keyword);
                            job.wrap.max_width = if wrap { wrap_w } else { f32::INFINITY };
                            ui.painter().layout_job(job)
                        };
                        let out = egui::TextEdit::multiline(&mut self.tabs[self.active].source)
                            .id(id)
                            .font(font.clone())
                            .frame(egui::Frame::new())
                            .margin(egui::Margin::symmetric(4, 6))
                            .desired_width(if wrap { (width - gutter - 8.0).max(120.0) } else { f32::INFINITY })
                            .desired_rows(rows)
                            .lock_focus(true)
                            .layouter(&mut layouter)
                            .show(ui);
                        if focus_now {
                            out.response.request_focus();
                        }
                        hovered = out.response.hovered();
                        typed = out.response.changed();
                        let galley = out.galley.clone();
                        let gpos = out.galley_pos;
                        let clip = ui.clip_rect();
                        let painter = ui.painter().clone();
                        let text = &self.tabs[self.active].source;
                        let big = text.len() > OVERLAY_LIMIT;
                        let offset = gpos.to_vec2();
                        let row_rect = |c: usize| galley.pos_from_cursor(CCursor::new(c)).translate(offset);
                        let full = out.response.rect;

                        if let Some(r) = out.cursor_range {
                            let p = r.primary.index.0;
                            let q = r.secondary.index.0;
                            caret_idx = p;
                            let (ws, _) = complete::word_before(text, p);
                            self.ed.ac_anchor = Some(row_rect(ws).left_bottom());
                            let (l, c) = find::line_col(text, p);
                            caret_info = (l, c, p.abs_diff(q));
                            if hl_line && p == q {
                                let rr = row_rect(p);
                                painter.rect_filled(
                                    egui::Rect::from_min_max(egui::pos2(full.left() - gutter, rr.top()), egui::pos2(full.right(), rr.bottom())),
                                    0.0,
                                    egui::Color32::from_white_alpha(7),
                                );
                            }
                            if !big {
                                if let Some((x, y)) = textops::bracket_match(text, p) {
                                    for c in [x, y] {
                                        let a = row_rect(c);
                                        let b = row_rect(c + 1);
                                        let rect = egui::Rect::from_min_max(a.min, egui::pos2(b.max.x.max(a.min.x + glyph), a.max.y));
                                        painter.rect_filled(rect, 2.0, acc.alpha(60));
                                        painter.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, acc.alpha(160)), egui::StrokeKind::Inside);
                                    }
                                }
                            }
                        }

                        if self.ed.find.open && !self.ed.find.matches.is_empty() && !big {
                            let lo = galley.cursor_from_pos((clip.min - offset).to_vec2()).index.0;
                            let hi = galley.cursor_from_pos((clip.max - offset).to_vec2()).index.0;
                            let ms = &self.ed.find.matches;
                            let first = ms.partition_point(|m| m.end < lo);
                            for (k, m) in ms.iter().enumerate().skip(first) {
                                if m.start > hi {
                                    break;
                                }
                                let a = row_rect(m.start);
                                let b = row_rect(m.end);
                                if (a.top() - b.top()).abs() > 1.0 {
                                    continue;
                                }
                                let rect = egui::Rect::from_min_max(a.min, egui::pos2(b.min.x.max(a.min.x + 2.0), a.max.y));
                                let cur = self.ed.find.current == Some(k);
                                painter.rect_filled(rect, 2.0, acc.alpha(if cur { 120 } else { 55 }));
                                if cur {
                                    painter.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, acc.base), egui::StrokeKind::Inside);
                                }
                            }
                        }

                        if numbers {
                            let right = full.left() - 8.0;
                            let nfont = egui::FontId::monospace((font.size - 1.0).max(9.0));
                            let mut line = 1usize;
                            let mut line_start = true;
                            for prow in &galley.rows {
                                let top = gpos.y + prow.pos.y;
                                if line_start && top + prow.size.y >= clip.top() && top <= clip.bottom() {
                                    painter.text(
                                        egui::pos2(right, top + prow.size.y / 2.0),
                                        egui::Align2::RIGHT_CENTER,
                                        line,
                                        nfont.clone(),
                                        DIM.gamma_multiply(0.8),
                                    );
                                }
                                line_start = prow.ends_with_newline;
                                if prow.ends_with_newline {
                                    line += 1;
                                }
                            }
                        }

                        if let Some(idx) = reveal {
                            let r = row_rect(idx);
                            ui.scroll_to_rect(r.expand2(egui::vec2(60.0, row_h * 2.0)), Some(Align::Center));
                        }
                    });
                });
            });
        self.ed.hovered = hovered;
        self.ed.caret = caret_info;
        if ctx.memory(|m| m.has_focus(id)) {
            let text = self.tabs[self.active].source.clone();
            self.update_completion(&text, caret_idx, typed);
        } else {
            self.ed.ac = None;
        }
        self.completion_popup(&ctx, id);
    }

    fn completion_popup(&mut self, ctx: &egui::Context, id: egui::Id) {
        let (Some(ac), Some(anchor)) = (&self.ed.ac, self.ed.ac_anchor) else { return };
        let mut pick: Option<usize> = None;
        let sel = ac.sel;
        let items = ac.items.clone();
        let acc = theme::Accent::from(self.settings.accent_color());
        egui::Area::new(egui::Id::new("ac_popup")).fixed_pos(anchor + egui::vec2(0.0, 2.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(PANEL)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(theme::radius(6))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_min_width(180.0);
                    for (i, w) in items.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), egui::Sense::click());
                        if i == sel {
                            ui.painter().rect_filled(rect, theme::radius(3), acc.muted);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, theme::radius(3), theme::RAISED);
                        }
                        ui.painter().text(
                            rect.left_center() + egui::vec2(8.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            w,
                            egui::FontId::monospace(self.settings.editor_font_size - 1.0),
                            if i == sel { acc.hover } else { TEXT },
                        );
                        if resp.clicked() {
                            pick = Some(i);
                        }
                    }
                });
        });
        if let Some(i) = pick {
            if let Some(ac) = &mut self.ed.ac {
                ac.sel = i;
            }
            self.accept_completion(ctx, id);
            self.ed.focus_editor = true;
        }
    }
}
