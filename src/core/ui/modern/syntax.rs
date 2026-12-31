// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::shared::{tokenize, Tok};
use super::theme::{self, TEXT};
use eframe::egui::{
    text::{LayoutJob, TextFormat},
    Color32, FontId,
};

fn color(tok: Tok, keyword: Color32) -> Color32 {
    match tok {
        Tok::Keyword => keyword,
        Tok::Builtin => theme::SYN_BUILTIN,
        Tok::Str => theme::SYN_STRING,
        Tok::Comment => theme::SYN_COMMENT,
        Tok::Number => theme::SYN_NUMBER,
    }
}

pub fn highlight(src: &str, font: &FontId, keyword: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut push = |s: &str, c: Color32| {
        if !s.is_empty() {
            job.append(s, 0.0, TextFormat::simple(font.clone(), c));
        }
    };
    let mut plain = 0usize;
    for (range, tok) in tokenize(src) {
        push(&src[plain..range.start], TEXT);
        push(&src[range.clone()], color(tok, keyword));
        plain = range.end;
    }
    push(&src[plain..], TEXT);
    job
}
