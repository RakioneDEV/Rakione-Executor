// SPDX-License-Identifier: AGPL-3.0-or-later
mod code;
mod commands;
mod page;
mod tabs;

use super::complete;
use super::find::{self, FindState};
use super::icons::{self, Icon};
use super::scripts;
use super::syntax;
use super::textops::{self, Edit};
use super::theme::{self, BORDER, DIM, EDITOR_BG, PANEL, TEXT};
use super::util::char_to_byte;
use super::widgets::{self, Style};
use super::{ClosedTab, ModernApp, Page, Tab};
use crate::shared::{Kind, console_grip};
use eframe::egui::{self, text::CCursor, text::CCursorRange, Align, Event, Key, Modifiers};
use std::path::PathBuf;

const CLOSED_CAP: usize = 20;
const MAX_OPEN_BYTES: u64 = 8 * 1024 * 1024;
const OVERLAY_LIMIT: usize = 400_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    ToggleComment,
    Duplicate,
    TriggerComplete,
}

struct Completion {
    start: usize,
    items: Vec<String>,
    sel: usize,
}

#[derive(Default)]
pub struct State {
    pub find: FindState,
    pub goto: Option<String>,
    pub confirm_close: Option<u64>,
    pub hovered: bool,
    cmd: Option<Cmd>,
    rename: Option<(u64, String)>,
    drag: Option<usize>,
    reveal: Option<usize>,
    pub focus_editor: bool,
    scroll_to_tab: bool,
    ac: Option<Completion>,
    ac_anchor: Option<egui::Pos2>,
    caret: (usize, usize, usize),
}

enum TabAct {
    Activate(usize),
    Close(usize),
    Pin(usize),
    Rename(usize),
    CloseOthers(usize),
    Move(usize, usize),
}

enum KeyAct {
    None,
    Edit(Edit),
    AcMove(i32),
    AcAccept,
    AcClose,
}

fn editor_id(tab_id: u64) -> egui::Id {
    egui::Id::new(("rk_editor", tab_id))
}

fn short_title(t: &str, max: usize) -> String {
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let head: String = t.chars().take(max.saturating_sub(1)).collect();
        format!("{head}...")
    }
}

pub fn caret_range(ctx: &egui::Context, id: egui::Id) -> Option<(usize, usize)> {
    let st = egui::TextEdit::load_state(ctx, id)?;
    let r = st.cursor.char_range()?;
    Some((r.secondary.index.0, r.primary.index.0))
}
