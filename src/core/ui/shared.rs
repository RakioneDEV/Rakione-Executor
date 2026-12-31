// SPDX-License-Identifier: AGPL-3.0-or-later
use rakione::core::logging::logpath::CONSOLE_TAG;
use eframe::egui;
use std::io::{Read, Seek};
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

pub fn default_sock_path() -> String {
    rakione::core::ipc::sockpath::from_env()
}

pub fn default_log_path() -> String {
    if let Ok(p) = std::env::var("RAKIONE_LOG") {
        if !p.is_empty() {
            return p;
        }
    }
    rakione::core::logging::logpath::latest_in_env_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| rakione::core::logging::logpath::session_path_from_env().to_string_lossy().into_owned())
}

pub fn send_script(sock: &str, src: &str) -> std::io::Result<rakione::core::ipc::status::Outcome> {
    if rakione::core::ipc::status::is_unsupported(&UnixStream::connect(sock)?) {
        return Err(std::io::Error::other("Rakione does not support this Roblox version"));
    }
    rakione::core::ipc::status::run(sock, src, std::time::Duration::from_secs(15))
}

pub struct LogTail {
    pub fresh: String,
    pub epoch: u32,
    read_bytes: u64,
}

impl LogTail {
    pub fn new() -> Self {
        Self {
            fresh: String::new(),
            epoch: 0,
            read_bytes: 0,
        }
    }

    pub fn reset(&mut self) {
        self.fresh.clear();
        self.epoch = self.epoch.wrapping_add(1);
        self.read_bytes = 0;
    }

    pub fn poll(&mut self, path: &str) {
        self.fresh.clear();
        let Ok(mut f) = std::fs::File::open(path) else {
            return;
        };
        let Ok(len) = f.metadata().map(|m| m.len()) else {
            return;
        };
        if len < self.read_bytes {
            self.epoch = self.epoch.wrapping_add(1);
            self.read_bytes = 0;
        }
        if len == self.read_bytes {
            return;
        }
        if f.seek(std::io::SeekFrom::Start(self.read_bytes)).is_err() {
            return;
        }
        let mut chunk = Vec::new();
        if f.read_to_end(&mut chunk).is_err() {
            return;
        }
        self.read_bytes = len;
        self.fresh = String::from_utf8_lossy(&chunk).into_owned();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Internal,
}

pub fn classify(line: &str) -> Level {
    if line.contains("[roblox]") || line.starts_with(CONSOLE_TAG) {
        if line.contains("Error:") {
            Level::Error
        } else if line.contains("Warning:") {
            Level::Warn
        } else {
            Level::Info
        }
    } else if line.trim_start().starts_with("[rakione") {
        if line.contains("] ERROR ") {
            Level::Error
        } else {
            Level::Internal
        }
    } else {
        Level::Info
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Info,
    Ok,
    Warn,
    Err,
}

pub fn pick_save(file_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Luau/Lua", &["luau", "lua"])
        .set_file_name(file_name)
        .save_file()
}

pub fn pick_open() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Luau/Lua", &["luau", "lua", "txt"])
        .pick_file()
}

const KEYWORDS: &[&str] = &[
    "and", "break", "continue", "do", "else", "elseif", "end", "export", "false", "for",
    "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true",
    "until", "while",
];

const BUILTINS: &[&str] = &[
    "print", "warn", "error", "assert", "pcall", "xpcall", "pairs", "ipairs", "next", "select",
    "tostring", "tonumber", "type", "typeof", "require", "setmetatable", "getmetatable",
    "rawget", "rawset", "rawequal", "unpack", "game", "workspace", "script", "task", "wait",
    "spawn", "delay", "string", "table", "math", "os", "coroutine", "buffer", "bit32", "utf8",
    "Instance", "Vector3", "Vector2", "CFrame", "Color3", "UDim2", "UDim", "Enum", "Ray",
    "TweenInfo", "BrickColor",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tok {
    Keyword,
    Builtin,
    Str,
    Comment,
    Number,
}

fn long_bracket_level(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'=') {
        j += 1;
    }
    if b.get(j) == Some(&b'[') {
        Some(j - i - 1)
    } else {
        None
    }
}

fn long_bracket_end(src: &str, i: usize, level: usize) -> usize {
    let open_len = level + 2;
    let close = format!("]{}]", "=".repeat(level));
    match src[i + open_len..].find(&close) {
        Some(p) => i + open_len + p + close.len(),
        None => src.len(),
    }
}

pub fn tokenize(src: &str) -> Vec<(Range<usize>, Tok)> {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < n {
        let c = b[i];
        let tok: Option<(usize, Option<Tok>)> = if c == b'-' && b.get(i + 1) == Some(&b'-') {
            if let Some(level) = long_bracket_level(b, i + 2) {
                Some((long_bracket_end(src, i + 2, level), Some(Tok::Comment)))
            } else {
                let end = src[i..].find('\n').map(|p| i + p).unwrap_or(n);
                Some((end, Some(Tok::Comment)))
            }
        } else if c == b'"' || c == b'\'' || c == b'`' {
            let mut j = i + 1;
            while j < n && b[j] != c && b[j] != b'\n' {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let j = j.min(n);
            let end = if j < n && b[j] == c { j + 1 } else { j };
            Some((end, Some(Tok::Str)))
        } else if c == b'[' {
            long_bracket_level(b, i).map(|level| (long_bracket_end(src, i, level), Some(Tok::Str)))
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let mut j = i + 1;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'.') {
                if b[j] == b'.' && b.get(j + 1) == Some(&b'.') {
                    break;
                }
                j += 1;
            }
            Some((j, Some(Tok::Number)))
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let mut j = i + 1;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let word = &src[i..j];
            let member = src[..i].ends_with('.') || src[..i].ends_with(':');
            let tok = if member {
                None
            } else if KEYWORDS.contains(&word) {
                Some(Tok::Keyword)
            } else if BUILTINS.contains(&word) {
                Some(Tok::Builtin)
            } else {
                None
            };
            Some((j, tok))
        } else {
            None
        };

        match tok {
            Some((end, kind)) => {
                let end = end.max(i + 1).min(n);
                if let Some(kind) = kind {
                    out.push((i..end, kind));
                }
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

pub fn console_grip(ui: &egui::Ui, panel: egui::Rect) -> egui::Response {
    let area = egui::Rect::from_x_y_ranges(panel.x_range(), panel.top()..=panel.top() + 6.0);
    let grip = ui.interact(area, ui.id().with("console_grip"), egui::Sense::drag());
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        ui.painter().hline(panel.x_range(), panel.top() + 1.0, ui.visuals().widgets.hovered.fg_stroke);
    }
    grip
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(&str, Tok)> {
        tokenize(src).into_iter().map(|(r, t)| (&src[r], t)).collect()
    }

    #[test]
    fn keywords_builtins_numbers() {
        assert_eq!(
            kinds("local x = 12 print(x)"),
            vec![
                ("local", Tok::Keyword),
                ("12", Tok::Number),
                ("print", Tok::Builtin)
            ]
        );
    }

    #[test]
    fn members_are_not_keywords() {
        assert!(kinds("a.end + b:print()").is_empty());
    }

    #[test]
    fn strings_and_comments() {
        assert_eq!(
            kinds("x = \"a\\\"b\" -- note\ny"),
            vec![("\"a\\\"b\"", Tok::Str), ("-- note", Tok::Comment)]
        );
    }

    #[test]
    fn long_brackets() {
        assert_eq!(
            kinds("--[==[ c ]] ]==] [[s]]"),
            vec![("--[==[ c ]] ]==]", Tok::Comment), ("[[s]]", Tok::Str)]
        );
    }

    #[test]
    fn unterminated_and_unicode_do_not_panic() {
        let _ = tokenize("local s = \"héllo \\é");
        let _ = tokenize("--[[ never closed é");
        let _ = tokenize("1..x é ..5");
    }

    #[test]
    fn concat_after_number() {
        assert_eq!(kinds("1..x"), vec![("1", Tok::Number)]);
    }

    #[test]
    fn classify_levels() {
        assert!(classify("[roblox] Error: boom") == Level::Error);
        assert!(classify("[roblox] Warning: hm") == Level::Warn);
        assert!(classify("[roblox] hello") == Level::Info);
        assert!(classify("[console] Error: boom") == Level::Error);
        assert!(classify("  [rakione] hooked") == Level::Internal);
    }
}
