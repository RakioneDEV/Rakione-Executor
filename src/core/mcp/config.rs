// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpOptions {
    pub enabled: bool,
    pub read_only: bool,
    pub tools_execute: bool,
    pub tools_scripts: bool,
    pub tools_logs: bool,
    pub tools_workspace: bool,
    pub tools_info: bool,
    pub server_path: String,
}

impl Default for McpOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            read_only: false,
            tools_execute: true,
            tools_scripts: true,
            tools_logs: true,
            tools_workspace: true,
            tools_info: true,
            server_path: String::new(),
        }
    }
}

impl McpOptions {
    pub fn apply_key(&mut self, key: &str, val: &str) -> bool {
        let flag = val == "true";
        match key {
            "mcp_enabled" => self.enabled = flag,
            "mcp_read_only" => self.read_only = flag,
            "mcp_tools_execute" => self.tools_execute = flag,
            "mcp_tools_scripts" => self.tools_scripts = flag,
            "mcp_tools_logs" => self.tools_logs = flag,
            "mcp_tools_workspace" => self.tools_workspace = flag,
            "mcp_tools_info" => self.tools_info = flag,
            "mcp_server_path" => self.server_path = unescape(val),
            _ => return false,
        }
        true
    }

    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines() {
            if let Some((key, val)) = line.split_once('=') {
                out.apply_key(key, val);
            }
        }
        out
    }

    pub fn serialize(&self, out: &mut String) {
        out.push_str(&format!(
            "mcp_enabled={}\nmcp_read_only={}\nmcp_tools_execute={}\nmcp_tools_scripts={}\n\
             mcp_tools_logs={}\nmcp_tools_workspace={}\nmcp_tools_info={}\nmcp_server_path={}\n",
            self.enabled,
            self.read_only,
            self.tools_execute,
            self.tools_scripts,
            self.tools_logs,
            self.tools_workspace,
            self.tools_info,
            escape(&self.server_path),
        ));
    }
}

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

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.conf")
}

pub fn default_scripts_dir() -> PathBuf {
    config_dir().join("scripts")
}

pub fn setting(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        if let Some((k, val)) = line.split_once('=')
            && k == key
        {
            return Some(unescape(val));
        }
    }
    None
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
    fn options_roundtrip() {
        let o = McpOptions {
            enabled: false,
            read_only: true,
            tools_execute: false,
            tools_scripts: true,
            tools_logs: false,
            tools_workspace: false,
            tools_info: true,
            server_path: "/opt/my bin/rakione-mcp".into(),
        };
        let mut text = String::new();
        o.serialize(&mut text);
        assert_eq!(McpOptions::parse(&text), o);
        assert_eq!(McpOptions::parse("unrelated=1\n"), McpOptions::default());
    }

    #[test]
    fn reads_flat_settings() {
        let text = "sock_path=/run/user/1/rakione/rakione.sock\nscripts_dir=/home/a/my scripts\nmcp_enabled=false\n";
        assert_eq!(setting(text, "sock_path").as_deref(), Some("/run/user/1/rakione/rakione.sock"));
        assert_eq!(setting(text, "scripts_dir").as_deref(), Some("/home/a/my scripts"));
        assert_eq!(setting(text, "missing"), None);
        assert!(!McpOptions::parse(text).enabled);
    }
}
