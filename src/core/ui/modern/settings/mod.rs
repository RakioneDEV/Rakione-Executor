// SPDX-License-Identifier: AGPL-3.0-or-later
mod controls;
mod sections;

use super::super::config::{Settings, ACCENTS};
use super::actions::{Action, EDITING_SHORTCUTS};
use super::icons::{self, Icon};
use super::syntax;
use super::theme::{self, BORDER, DIM, EDITOR_BG, ERR, PANEL, RAISED, TEXT, WARN};
use super::widgets::{self, Style};
use super::ModernApp;
use crate::shared::Kind;
use eframe::egui::{self, pos2, vec2, Align, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind};
use std::ops::RangeInclusive;
use controls::*;
use sections::section_keybindings;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Editor,
    Console,
    Paths,
    Mcp,
    Keybindings,
    Advanced,
    About,
}

impl Section {
    const ALL: [Section; 9] = [
        Section::General,
        Section::Appearance,
        Section::Editor,
        Section::Console,
        Section::Paths,
        Section::Mcp,
        Section::Keybindings,
        Section::Advanced,
        Section::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Editor => "Editor",
            Section::Console => "Console",
            Section::Paths => "Paths",
            Section::Mcp => "MCP",
            Section::Keybindings => "Keybindings",
            Section::Advanced => "Advanced",
            Section::About => "About",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Section::General => Icon::Settings,
            Section::Appearance => Icon::Star,
            Section::Editor => Icon::Editor,
            Section::Console => Icon::Console,
            Section::Paths => Icon::Folder,
            Section::Mcp => Icon::Mcp,
            Section::Keybindings => Icon::Keyboard,
            Section::Advanced => Icon::Wrench,
            Section::About => Icon::Info,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub section: Section,
    pub confirm_reset: bool,
    pub mcp_clients: Vec<rakione::core::mcp::clients::ClientStatus>,
    pub mcp_scanned: bool,
    pub mcp_confirm_connect: Option<&'static str>,
    pub mcp_reboot_prompt: Option<&'static str>,
}

impl ModernApp {
    pub(in crate::modern) fn settings_page(&mut self, ui: &mut egui::Ui) {
        self.settings_tabs(ui);
        ui.add_space(8.0);
        let full = ui.available_rect_before_wrap();
        let width = full.width().min(940.0);
        let column = Rect::from_min_size(pos2(full.center().x - width / 2.0, full.top()), vec2(width, full.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            egui::ScrollArea::vertical().id_salt("settings_body").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                match self.set_ui.section {
                    Section::General => self.section_general(ui),
                    Section::Appearance => self.section_appearance(ui),
                    Section::Editor => self.section_editor(ui),
                    Section::Console => self.section_console(ui),
                    Section::Paths => self.section_paths(ui),
                    Section::Mcp => self.section_mcp(ui),
                    Section::Keybindings => section_keybindings(ui),
                    Section::Advanced => self.section_advanced(ui),
                    Section::About => self.section_about(ui),
                }
            });
        });
    }

    fn settings_tabs(&mut self, ui: &mut egui::Ui) {
        let acc = theme::accent(ui);
        let count = Section::ALL.len() as f32;
        let item = ((ui.available_width() - 10.0 - 4.0 * (count - 1.0)) / count).min(100.0);
        let size = vec2(item * count + 4.0 * (count - 1.0) + 10.0, 64.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
        let bar = Rect::from_center_size(row.center(), size);
        ui.painter().rect_filled(bar, theme::radius(14), PANEL);
        let mut x = bar.left() + 5.0;
        for (i, section) in Section::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x, bar.top() + 5.0), vec2(item, 54.0));
            x += item + 4.0;
            let resp = ui.interact(rect, ui.id().with(("settings_tab", i)), Sense::click());
            let on = self.set_ui.section == section;
            let p = ui.painter();
            if on {
                p.rect_filled(rect, theme::radius(10), acc.muted);
            }
            let color = if on { acc.hover } else if resp.hovered() { TEXT } else { DIM };
            let glyph = Rect::from_center_size(pos2(rect.center().x, rect.top() + 18.0), vec2(20.0, 20.0));
            icons::paint(p, glyph, section.icon(), color);
            p.text(pos2(rect.center().x, rect.bottom() - 13.0), egui::Align2::CENTER_CENTER, section.label(), FontId::proportional(12.0), color);
            if resp.clicked() {
                self.set_ui.section = section;
            }
        }
    }
}
