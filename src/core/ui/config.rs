// SPDX-License-Identifier: AGPL-3.0-or-later
use eframe::egui::Color32;
use rakione::core::mcp::config::McpOptions;
use std::path::{Path, PathBuf};

pub const ACCENTS: &[(&str, Color32)] = &[
    ("Orange", Color32::from_rgb(255, 122, 26)),
    ("Amber", Color32::from_rgb(245, 176, 40)),
    ("Ember", Color32::from_rgb(255, 87, 51)),
    ("Green", Color32::from_rgb(76, 195, 138)),
    ("Blue", Color32::from_rgb(77, 155, 255)),
    ("Violet", Color32::from_rgb(155, 124, 255)),
    ("Mono", Color32::from_rgb(222, 222, 226)),
];

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".config")
        });
    base.join("rakione")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub accent: usize,
    pub ui_font_size: f32,
    pub editor_font_size: f32,
    pub ui_scale: f32,
    pub compact: bool,
    pub tab_size: usize,
    pub use_spaces: bool,
    pub word_wrap: bool,
    pub auto_indent: bool,
    pub auto_close: bool,
    pub line_numbers: bool,
    pub highlight_line: bool,
    pub editor_console: bool,
    pub console_height: f32,
    pub scripts_dir: String,
    pub sock_path: String,
    pub log_path: String,
    pub autoscroll: bool,
    pub timestamps: bool,
    pub max_lines: usize,
    pub exec_shortcut: bool,
    pub autoexec_enabled: bool,
    pub decompiler: bool,
    pub auto_update: bool,
    pub launch_nightcap: bool,
    pub luarmor_workaround: bool,
    pub spoofer: bool,
    pub spoof_hwid: bool,
    pub spoof_ip: bool,
    pub spoof_userid: bool,
    pub spoof_gameid: bool,
    pub raknet: bool,
    pub spoofer_proxy: String,
    pub script_provider: String,
    pub scriptblox_api_key: String,
    pub rscripts_api_key: String,
    pub autoexec: Vec<String>,
    pub discord_rpc: bool,
    pub mcp: McpOptions,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: 0,
            ui_font_size: 13.0,
            editor_font_size: 14.0,
            ui_scale: 1.0,
            compact: false,
            tab_size: 4,
            use_spaces: true,
            word_wrap: false,
            auto_indent: true,
            auto_close: true,
            line_numbers: true,
            highlight_line: true,
            editor_console: true,
            console_height: 150.0,
            scripts_dir: String::new(),
            sock_path: String::new(),
            log_path: String::new(),
            autoscroll: true,
            timestamps: false,
            max_lines: 5000,
            exec_shortcut: true,
            autoexec_enabled: false,
            decompiler: true,
            auto_update: true,
            launch_nightcap: false,
            luarmor_workaround: true,
            spoofer: false,
            spoof_hwid: true,
            spoof_ip: true,
            spoof_userid: true,
            spoof_gameid: true,
            raknet: false,
            spoofer_proxy: String::new(),
            script_provider: "scriptblox".into(),
            scriptblox_api_key: String::new(),
            rscripts_api_key: String::new(),
            autoexec: Vec::new(),
            discord_rpc: true,
            mcp: McpOptions::default(),
        }
    }
}

impl Settings {
    pub fn accent_color(&self) -> Color32 {
        ACCENTS[self.accent.min(ACCENTS.len() - 1)].1
    }

    pub fn scripts_path(&self) -> PathBuf {
        if self.scripts_dir.trim().is_empty() {
            config_dir().join("scripts")
        } else {
            PathBuf::from(self.scripts_dir.trim())
        }
    }

    pub fn sock(&self) -> String {
        non_empty_or(&self.sock_path, super::shared::default_sock_path)
    }

    pub fn log(&self) -> String {
        non_empty_or(&self.log_path, super::shared::default_log_path)
    }

    pub fn serialize(&self) -> String {
        let mut out = format!(
            "accent_name={}\nui_font_size={}\neditor_font_size={}\nui_scale={}\ncompact={}\n\
             tab_size={}\nuse_spaces={}\nword_wrap={}\nauto_indent={}\nauto_close={}\n\
             line_numbers={}\nhighlight_line={}\neditor_console={}\nscripts_dir={}\nsock_path={}\nlog_path={}\n\
             autoscroll={}\ntimestamps={}\nmax_lines={}\nexec_shortcut={}\n\
             autoexec_enabled={}\ndecompiler={}\nauto_update={}\nlaunch_nightcap={}\nluarmor_workaround={}\nspoofer={}\nraknet={}\nspoofer_proxy={}\nconsole_height={}\n\
             script_provider={}\nscriptblox_api_key={}\nrscripts_api_key={}\n",
            ACCENTS[self.accent.min(ACCENTS.len() - 1)].0,
            self.ui_font_size,
            self.editor_font_size,
            self.ui_scale,
            self.compact,
            self.tab_size,
            self.use_spaces,
            self.word_wrap,
            self.auto_indent,
            self.auto_close,
            self.line_numbers,
            self.highlight_line,
            self.editor_console,
            escape(&self.scripts_dir),
            escape(&self.sock_path),
            escape(&self.log_path),
            self.autoscroll,
            self.timestamps,
            self.max_lines,
            self.exec_shortcut,
            self.autoexec_enabled,
            self.decompiler,
            self.auto_update,
            self.launch_nightcap,
            self.luarmor_workaround,
            self.spoofer,
            self.raknet,
            escape(&proxy_url(&self.spoofer_proxy)),
            self.console_height,
            escape(&self.script_provider),
            escape(&self.scriptblox_api_key),
            escape(&self.rscripts_api_key),
        );
        for p in &self.autoexec {
            out.push_str(&format!("autoexec={}\n", escape(p)));
        }
        out.push_str(&format!("discord_rpc={}\n", self.discord_rpc));
        out.push_str(&format!(
            "spoof_hwid={}\nspoof_ip={}\nspoof_userid={}\nspoof_gameid={}\n",
            self.spoof_hwid, self.spoof_ip, self.spoof_userid, self.spoof_gameid
        ));
        self.mcp.serialize(&mut out);
        out
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            if s.mcp.apply_key(key, val) {
                continue;
            }
            let flag = val == "true";
            match key {
                "discord_rpc" => s.discord_rpc = flag,
                "accent_name" => {
                    if let Some(i) = ACCENTS.iter().position(|(n, _)| *n == val) {
                        s.accent = i;
                    }
                }
                "accent" => {
                    s.accent = match val.parse::<usize>() {
                        Ok(1) => 4,
                        Ok(3) => 3,
                        _ => 0,
                    };
                }
                "ui_font_size" => set_f32(&mut s.ui_font_size, val, 11.0, 18.0),
                "editor_font_size" => set_f32(&mut s.editor_font_size, val, 9.0, 32.0),
                "font_size" => {
                    set_f32(&mut s.ui_font_size, &shift(val, -1.5), 11.0, 18.0);
                    set_f32(&mut s.editor_font_size, &shift(val, -0.5), 9.0, 32.0);
                }
                "ui_scale" => set_f32(&mut s.ui_scale, val, 0.75, 1.75),
                "compact" => s.compact = flag,
                "tab_size" => {
                    if let Ok(v) = val.parse::<usize>() {
                        s.tab_size = v.clamp(1, 8);
                    }
                }
                "use_spaces" => s.use_spaces = flag,
                "word_wrap" => s.word_wrap = flag,
                "auto_indent" => s.auto_indent = flag,
                "auto_close" => s.auto_close = flag,
                "line_numbers" => s.line_numbers = flag,
                "highlight_line" => s.highlight_line = flag,
                "editor_console" => s.editor_console = flag,
                "console_height" => set_f32(&mut s.console_height, val, 60.0, 600.0),
                "scripts_dir" => s.scripts_dir = unescape(val),
                "sock_path" => s.sock_path = unescape(val),
                "log_path" => s.log_path = unescape(val),
                "autoscroll" => s.autoscroll = flag,
                "timestamps" => s.timestamps = flag,
                "max_lines" => {
                    if let Ok(v) = val.parse::<usize>() {
                        s.max_lines = v.clamp(100, 100_000);
                    }
                }
                "exec_shortcut" => s.exec_shortcut = flag,
                "autoexec_enabled" => s.autoexec_enabled = flag,
                "decompiler" => s.decompiler = flag,
                "auto_update" => s.auto_update = flag,
                "launch_nightcap" => s.launch_nightcap = flag,
                "luarmor_workaround" => s.luarmor_workaround = flag,
                "spoofer" => s.spoofer = flag,
                "spoof_hwid" => s.spoof_hwid = flag,
                "spoof_ip" => s.spoof_ip = flag,
                "spoof_userid" => s.spoof_userid = flag,
                "spoof_gameid" => s.spoof_gameid = flag,
                "raknet" => s.raknet = flag,
                "spoofer_proxy" => s.spoofer_proxy = proxy_url(&unescape(val)),
                "script_provider" => {
                    let v = unescape(val);
                    if v == "scriptblox" || v == "rscripts" {
                        s.script_provider = v;
                    }
                }
                "scriptblox_api_key" => s.scriptblox_api_key = unescape(val),
                "rscripts_api_key" => s.rscripts_api_key = unescape(val),
                "autoexec" => {
                    let p = unescape(val);
                    if !p.is_empty() && !s.autoexec.contains(&p) {
                        s.autoexec.push(p);
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn load() -> Self {
        std::fs::read_to_string(config_dir().join("settings.conf"))
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        write_config("settings.conf", &self.serialize())
    }
}

pub fn proxy_url(raw: &str) -> String {
    let url = raw.trim().trim_end_matches('/');
    let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("socks5://")) else {
        return String::new();
    };
    let bad = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '/' | '?' | '#');
    let host = rest.rsplit_once('@').map_or(rest, |(_, h)| h);
    let mut parts = host.split(':');
    let name_ok = parts.next().is_some_and(|n| !n.is_empty());
    let port_ok = parts.next().is_none_or(|p| p.parse::<u16>().is_ok());
    if name_ok && port_ok && parts.next().is_none() && !rest.contains(bad) { url.to_owned() } else { String::new() }
}

fn pair(val: &str) -> Option<[f32; 2]> {
    let v: Vec<f32> = val.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (v.len() == 2 && v.iter().all(|x| x.is_finite())).then(|| [v[0], v[1]])
}

fn set_f32(slot: &mut f32, val: &str, lo: f32, hi: f32) {
    if let Ok(v) = val.parse::<f32>() {
        if v.is_finite() {
            *slot = v.clamp(lo, hi);
        }
    }
}

fn shift(val: &str, delta: f32) -> String {
    val.parse::<f32>().map_or_else(|_| val.to_string(), |v| (v + delta).to_string())
}

fn non_empty_or(v: &str, default: fn() -> String) -> String {
    if v.trim().is_empty() {
        default()
    } else {
        v.trim().to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabData {
    pub title: String,
    pub path: Option<String>,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub tabs: Vec<TabData>,
    pub active: usize,
    pub pinned: Vec<usize>,
    pub favourites: Vec<String>,
    pub recent: Vec<String>,
    pub page: String,
    pub window_size: Option<[f32; 2]>,
    pub window_pos: Option<[f32; 2]>,
}

impl Session {
    pub fn serialize(&self) -> String {
        let mut out = format!("active={}\npage={}\n", self.active, escape(&self.page));
        if let Some(w) = self.window_size {
            out.push_str(&format!("window_size={},{}\n", w[0], w[1]));
        }
        if let Some(w) = self.window_pos {
            out.push_str(&format!("window_pos={},{}\n", w[0], w[1]));
        }
        for t in &self.tabs {
            out.push_str(&format!(
                "tab={}\t{}\t{}\n",
                escape(&t.title),
                escape(t.path.as_deref().unwrap_or("")),
                escape(&t.source)
            ));
        }
        for i in &self.pinned {
            out.push_str(&format!("pinned={i}\n"));
        }
        for f in &self.favourites {
            out.push_str(&format!("fav={}\n", escape(f)));
        }
        for r in &self.recent {
            out.push_str(&format!("recent={}\n", escape(r)));
        }
        out
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            match key {
                "active" => s.active = val.parse().unwrap_or(0),
                "page" => s.page = unescape(val),
                "window_size" => {
                    s.window_size = pair(val).filter(|v| v[0] >= 320.0 && v[1] >= 240.0 && v[0] < 20_000.0 && v[1] < 20_000.0);
                }
                "window_pos" => s.window_pos = pair(val).filter(|v| v[0].abs() < 100_000.0 && v[1].abs() < 100_000.0),
                "tab" => {
                    let mut parts = val.splitn(3, '\t');
                    if let (Some(title), Some(path), Some(source)) =
                        (parts.next(), parts.next(), parts.next())
                    {
                        s.tabs.push(TabData {
                            title: unescape(title),
                            path: Some(unescape(path)).filter(|p| !p.is_empty()),
                            source: unescape(source),
                        });
                    }
                }
                "pinned" => {
                    if let Ok(i) = val.parse::<usize>() {
                        s.pinned.push(i);
                    }
                }
                "fav" => s.favourites.push(unescape(val)),
                "recent" => s.recent.push(unescape(val)),
                _ => {}
            }
        }
        if s.active >= s.tabs.len() {
            s.active = 0;
        }
        let n = s.tabs.len();
        s.pinned.retain(|&i| i < n);
        s.pinned.sort_unstable();
        s.pinned.dedup();
        s
    }

    pub fn load() -> Self {
        std::fs::read_to_string(config_dir().join("session.conf"))
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        write_config("session.conf", &self.serialize())
    }
}

pub fn write_config(name: &str, content: &str) -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    write_atomic(&dir.join(name), content)
}

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let s = Settings {
            accent: 3,
            ui_font_size: 15.0,
            editor_font_size: 16.5,
            ui_scale: 1.25,
            compact: true,
            tab_size: 2,
            use_spaces: false,
            word_wrap: true,
            auto_indent: false,
            auto_close: false,
            line_numbers: false,
            highlight_line: false,
            editor_console: false,
            console_height: 275.0,
            scripts_dir: "/home/a b/scripts".into(),
            sock_path: "/run/x.sock".into(),
            log_path: String::new(),
            autoscroll: false,
            timestamps: true,
            max_lines: 1234,
            exec_shortcut: false,
            autoexec_enabled: true,
            decompiler: false,
            auto_update: false,
            launch_nightcap: true,
            luarmor_workaround: false,
            spoofer: true,
            spoof_hwid: false,
            spoof_ip: false,
            spoof_userid: false,
            spoof_gameid: false,
            raknet: true,
            spoofer_proxy: "socks5://u:p@127.0.0.1:1080".into(),
            script_provider: "rscripts".into(),
            scriptblox_api_key: "sb_key_123".into(),
            rscripts_api_key: "rs_key_456".into(),
            autoexec: vec!["/s/a.luau".into(), "/s/b c.luau".into()],
            discord_rpc: false,
            mcp: McpOptions {
                enabled: false,
                read_only: true,
                tools_execute: false,
                tools_scripts: true,
                tools_logs: false,
                tools_workspace: true,
                tools_info: false,
                server_path: "/opt/my tools/rakione-mcp".into(),
            },
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn settings_tolerate_garbage() {
        let s = Settings::parse("nonsense\naccent_name=Nope\nui_font_size=abc\nmax_lines=1\ntab_size=99\n=\n");
        assert_eq!(s.accent, 0);
        assert_eq!(s.ui_font_size, Settings::default().ui_font_size);
        assert_eq!(s.max_lines, 100);
        assert_eq!(s.tab_size, 8);
        assert_eq!(Settings::parse(""), Settings::default());
        assert!(!Settings::parse("spoofer=maybe\n").spoofer);
        assert!(!Settings::default().spoofer);
        assert!(Settings::default().luarmor_workaround);
        assert!(Settings::parse("compact=true\n").auto_update);
        assert!(!Settings::default().launch_nightcap);
    }

    #[test]
    fn proxy_urls_are_validated() {
        assert_eq!(proxy_url(" http://h:8080/ "), "http://h:8080");
        assert_eq!(proxy_url("socks5://h:1080"), "socks5://h:1080");
        for bad in ["", "h:8080", "https://h:1", "socks4://h:1", "http://", "http://h:1/x", "http://h :1", "ftp://h"] {
            assert_eq!(proxy_url(bad), "", "{bad:?}");
        }
        assert_eq!(Settings::parse("spoofer_proxy=https://h:1\n").spoofer_proxy, "");
        assert_eq!(Settings::parse("spoofer_proxy=http://h:1\n").spoofer_proxy, "http://h:1");
        let s = Settings { spoofer_proxy: "bogus".into(), ..Settings::default() };
        assert_eq!(Settings::parse(&s.serialize()).spoofer_proxy, "");
    }

    #[test]
    fn settings_migrate_old_keys() {
        let s = Settings::parse("accent=1\nfont_size=16\nclassic_ui=true\nmax_lines=777\n");
        assert_eq!(s.accent, 4);
        assert_eq!(s.ui_font_size, 14.5);
        assert_eq!(s.editor_font_size, 15.5);
        assert_eq!(s.max_lines, 777);
    }

    #[test]
    fn session_roundtrip_keeps_multiline_sources() {
        let s = Session {
            tabs: vec![
                TabData {
                    title: "a".into(),
                    path: None,
                    source: "print(1)\n\tprint(\"\\n\")\r\n".into(),
                },
                TabData {
                    title: "b".into(),
                    path: Some("/x/b.luau".into()),
                    source: String::new(),
                },
            ],
            active: 1,
            pinned: vec![1],
            favourites: vec!["/x/b.luau".into()],
            recent: vec!["/x/c.luau".into(), "/y/d.luau".into()],
            page: "library".into(),
            window_size: Some([1000.0, 700.0]),
            window_pos: Some([10.0, -20.0]),
        };
        assert_eq!(Session::parse(&s.serialize()), s);
    }

    #[test]
    fn session_sanitises_bad_values() {
        let s = Session::parse("active=7\ntab=a\t\tx\npinned=5\npinned=0\nwindow_size=1,2\nwindow_pos=x,1\n");
        assert_eq!(s.active, 0);
        assert_eq!(s.tabs.len(), 1);
        assert_eq!(s.pinned, vec![0]);
        assert_eq!(s.window_size, None);
        assert_eq!(s.window_pos, None);
    }
}
