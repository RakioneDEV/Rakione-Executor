// SPDX-License-Identifier: AGPL-3.0-or-later
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const ENTRY_NAME: &str = "rakione";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Home,
    Config,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    McpServers { typed: bool },
    VsCode,
    OpenCode,
    CodexToml,
}

pub struct ClientSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub binaries: &'static [&'static str],
    pub markers: &'static [(Base, &'static str)],
    pub config: (Base, &'static str),
    pub also: &'static [(Base, &'static str)],
    pub format: Format,
}

pub const CLIENTS: &[ClientSpec] = &[
    ClientSpec {
        id: "claude",
        name: "Claude Code",
        binaries: &["claude"],
        markers: &[(Base::Home, ".claude"), (Base::Home, ".claude.json")],
        config: (Base::Home, ".claude.json"),
        also: &[],
        format: Format::McpServers { typed: true },
    },
    ClientSpec {
        id: "codex",
        name: "Codex",
        binaries: &["codex"],
        markers: &[(Base::Home, ".codex")],
        config: (Base::Home, ".codex/config.toml"),
        also: &[],
        format: Format::CodexToml,
    },
    ClientSpec {
        id: "antigravity",
        name: "Antigravity",
        binaries: &["antigravity", "antigravity-ide", "agy"],
        markers: &[(Base::Home, ".gemini/antigravity"), (Base::Home, ".gemini/antigravity-cli")],
        config: (Base::Home, ".gemini/config/mcp_config.json"),
        also: &[
            (Base::Home, ".gemini/antigravity-cli/mcp_config.json"),
            (Base::Home, ".gemini/antigravity/mcp_config.json"),
        ],
        format: Format::McpServers { typed: false },
    },
    ClientSpec {
        id: "opencode",
        name: "OpenCode",
        binaries: &["opencode"],
        markers: &[(Base::Config, "opencode")],
        config: (Base::Config, "opencode/opencode.json"),
        also: &[],
        format: Format::OpenCode,
    },
    ClientSpec {
        id: "cursor",
        name: "Cursor",
        binaries: &["cursor"],
        markers: &[(Base::Home, ".cursor")],
        config: (Base::Home, ".cursor/mcp.json"),
        also: &[],
        format: Format::McpServers { typed: false },
    },
    ClientSpec {
        id: "windsurf",
        name: "Windsurf",
        binaries: &["windsurf"],
        markers: &[(Base::Home, ".codeium/windsurf")],
        config: (Base::Home, ".codeium/windsurf/mcp_config.json"),
        also: &[],
        format: Format::McpServers { typed: false },
    },
    ClientSpec {
        id: "gemini",
        name: "Gemini CLI",
        binaries: &["gemini"],
        markers: &[(Base::Home, ".gemini/settings.json")],
        config: (Base::Home, ".gemini/settings.json"),
        also: &[],
        format: Format::McpServers { typed: false },
    },
    ClientSpec {
        id: "vscode",
        name: "VS Code",
        binaries: &["code"],
        markers: &[(Base::Config, "Code/User")],
        config: (Base::Config, "Code/User/mcp.json"),
        also: &[],
        format: Format::VsCode,
    },
];

#[derive(Clone, Debug)]
pub struct ClientEnv {
    pub home: PathBuf,
    pub config_home: PathBuf,
    pub path_dirs: Vec<PathBuf>,
}

impl ClientEnv {
    pub fn from_process() -> Self {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let path_dirs = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Self { home, config_home, path_dirs }
    }

    fn base(&self, base: Base, rel: &str) -> PathBuf {
        match base {
            Base::Home => self.home.join(rel),
            Base::Config => self.config_home.join(rel),
        }
    }

    fn config_paths(&self, spec: &ClientSpec) -> Vec<PathBuf> {
        let main = self.base(spec.config.0, spec.config.1);
        let found: Vec<PathBuf> = std::iter::once(&spec.config)
            .chain(spec.also)
            .map(|(base, rel)| self.base(*base, rel))
            .filter(|p| !spec.also.is_empty() && p.parent().is_some_and(Path::is_dir))
            .collect();
        if found.is_empty() { vec![main] } else { found }
    }

    fn has_command(&self, names: &[&str]) -> bool {
        names.iter().any(|name| {
            self.path_dirs.iter().any(|dir| {
                let p = dir.join(name);
                std::fs::metadata(p).is_ok_and(|m| m.is_file())
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub installed: bool,
    pub command_found: bool,
    pub registered: bool,
    pub config_path: PathBuf,
}

pub fn spec(id: &str) -> Option<&'static ClientSpec> {
    CLIENTS.iter().find(|c| c.id == id)
}

pub fn status(spec: &ClientSpec, env: &ClientEnv) -> ClientStatus {
    let command_found = env.has_command(spec.binaries);
    let marker = spec.markers.iter().any(|(base, rel)| env.base(*base, rel).exists());
    let paths = env.config_paths(spec);
    let registered = paths.iter().all(|p| is_registered(spec, p));
    let exists = paths.iter().any(|p| p.exists());
    let path = paths[0].clone();
    ClientStatus {
        id: spec.id,
        name: spec.name,
        installed: command_found || marker || exists,
        command_found,
        registered,
        config_path: path,
    }
}

pub fn detect_all(env: &ClientEnv) -> Vec<ClientStatus> {
    let mut out: Vec<ClientStatus> = CLIENTS.iter().map(|c| status(c, env)).collect();
    out.sort_by(|a, b| b.installed.cmp(&a.installed).then_with(|| a.name.cmp(b.name)));
    out
}

pub fn register(id: &str, env: &ClientEnv, server_path: &str) -> Result<PathBuf, String> {
    let spec = spec(id).ok_or_else(|| format!("unknown MCP client: {id}"))?;
    if server_path.trim().is_empty() {
        return Err("the Rakione MCP server path is empty".into());
    }
    let paths = env.config_paths(spec);
    for path in &paths {
        register_at(spec, path, server_path)?;
    }
    Ok(paths[0].clone())
}

fn register_at(spec: &ClientSpec, path: &Path, server_path: &str) -> Result<(), String> {
    match spec.format {
        Format::McpServers { typed } => {
            let mut root = read_json(path)?;
            let servers = child_object(&mut root, "mcpServers")?;
            let mut entry = Map::new();
            if typed {
                entry.insert("type".into(), json!("stdio"));
            }
            entry.insert("command".into(), json!(server_path));
            entry.insert("args".into(), json!([]));
            servers.insert(ENTRY_NAME.into(), Value::Object(entry));
            write_json(path, &root)?;
        }
        Format::VsCode => {
            let mut root = read_json(path)?;
            let servers = child_object(&mut root, "servers")?;
            servers.insert(
                ENTRY_NAME.into(),
                json!({ "type": "stdio", "command": server_path, "args": [] }),
            );
            write_json(path, &root)?;
        }
        Format::OpenCode => {
            let mut root = read_json(path)?;
            let mcp = child_object(&mut root, "mcp")?;
            mcp.insert(
                ENTRY_NAME.into(),
                json!({ "type": "local", "command": [server_path], "enabled": true }),
            );
            write_json(path, &root)?;
        }
        Format::CodexToml => {
            let old = read_text(path)?;
            let new = codex_upsert(&old, server_path);
            write_text(path, &new)?;
        }
    }
    Ok(())
}

pub fn unregister(id: &str, env: &ClientEnv) -> Result<bool, String> {
    let spec = spec(id).ok_or_else(|| format!("unknown MCP client: {id}"))?;
    let mut changed = false;
    for path in env.config_paths(spec) {
        changed |= unregister_at(spec, &path)?;
    }
    Ok(changed)
}

fn unregister_at(spec: &ClientSpec, path: &Path) -> Result<bool, String> {
    if !path.exists() {
        return Ok(false);
    }
    match spec.format {
        Format::McpServers { .. } => {
            let mut root = read_json(path)?;
            let changed = remove_child(&mut root, "mcpServers");
            if changed {
                write_json(path, &root)?;
            }
            Ok(changed)
        }
        Format::VsCode => {
            let mut root = read_json(path)?;
            let changed = remove_child(&mut root, "servers");
            if changed {
                write_json(path, &root)?;
            }
            Ok(changed)
        }
        Format::OpenCode => {
            let mut root = read_json(path)?;
            let changed = remove_child(&mut root, "mcp");
            if changed {
                write_json(path, &root)?;
            }
            Ok(changed)
        }
        Format::CodexToml => {
            let old = read_text(path)?;
            let new = codex_remove(&old);
            let changed = new != old;
            if changed {
                write_text(path, &new)?;
            }
            Ok(changed)
        }
    }
}

fn is_registered(spec: &ClientSpec, path: &Path) -> bool {
    match spec.format {
        Format::McpServers { .. } => json_has(path, "mcpServers"),
        Format::VsCode => json_has(path, "servers"),
        Format::OpenCode => json_has(path, "mcp"),
        Format::CodexToml => std::fs::read_to_string(path).map(|t| codex_section(&t).is_some()).unwrap_or(false),
    }
}

fn json_has(path: &Path, key: &str) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|v| v.get(key).and_then(|o| o.get(ENTRY_NAME)).is_some())
}

fn read_text(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("rakione.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("could not replace {}: {e}", path.display())
    })
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON ({e}); not changing it", path.display()))?;
    if !value.is_object() {
        return Err(format!("{} is not a JSON object; not changing it", path.display()));
    }
    Ok(value)
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    write_text(path, &text)
}

fn child_object<'a>(root: &'a mut Value, key: &str) -> Result<&'a mut Map<String, Value>, String> {
    let obj = root.as_object_mut().ok_or("config root is not a JSON object")?;
    let slot = obj.entry(key).or_insert_with(|| json!({}));
    slot.as_object_mut().ok_or_else(|| format!("config field '{key}' is not an object"))
}

fn remove_child(root: &mut Value, key: &str) -> bool {
    root.get_mut(key)
        .and_then(Value::as_object_mut)
        .is_some_and(|o| o.remove(ENTRY_NAME).is_some())
}

const CODEX_HEADER: &str = "[mcp_servers.rakione]";

fn is_header(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('[') && t.ends_with(']')
}

fn codex_section(text: &str) -> Option<(usize, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|l| l.trim() == CODEX_HEADER)?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| is_header(l))
        .map_or(lines.len(), |i| start + 1 + i);
    Some((start, end))
}

fn codex_block(server_path: &str) -> String {
    format!(
        "{CODEX_HEADER}\ncommand = {}\nargs = []\n",
        serde_json::to_string(server_path).unwrap_or_else(|_| "\"\"".into())
    )
}

fn codex_upsert(text: &str, server_path: &str) -> String {
    let block = codex_block(server_path);
    if let Some((start, end)) = codex_section(text) {
        let lines: Vec<&str> = text.lines().collect();
        let mut out = String::new();
        for l in &lines[..start] {
            out.push_str(l);
            out.push('\n');
        }
        out.push_str(&block);
        for (i, l) in lines[end..].iter().enumerate() {
            if i == 0 && !l.trim().is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(l);
            out.push('\n');
        }
        return out;
    }
    let mut out = text.to_string();
    if !out.trim().is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
    }
    out.push_str(&block);
    out
}

fn codex_remove(text: &str) -> String {
    let Some((start, end)) = codex_section(text) else {
        return text.to_string();
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    for l in &lines[..start] {
        out.push_str(l);
        out.push('\n');
    }
    for l in &lines[end..] {
        out.push_str(l);
        out.push('\n');
    }
    out.trim_end().to_string() + if out.trim().is_empty() { "" } else { "\n" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_env(name: &str) -> (ClientEnv, PathBuf) {
        let root = std::env::temp_dir().join(format!("rakione-mcp-clients-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let env = ClientEnv {
            home: root.join("home"),
            config_home: root.join("config"),
            path_dirs: vec![root.join("bin")],
        };
        (env, root)
    }

    #[test]
    fn detects_clients_by_binary_marker_or_config() {
        let (env, root) = temp_env("detect");
        assert!(detect_all(&env).iter().all(|c| !c.installed));
        std::fs::write(env.path_dirs[0].join("claude"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(env.path_dirs[0].join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(env.home.join(".codex")).unwrap();
        std::fs::create_dir_all(env.config_home.join("opencode")).unwrap();
        let found: Vec<&str> = detect_all(&env).into_iter().filter(|c| c.installed).map(|c| c.id).collect();
        assert!(found.contains(&"claude"));
        assert!(found.contains(&"codex"));
        assert!(found.contains(&"opencode"));
        assert!(!found.contains(&"cursor"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn registers_and_unregisters_json_clients_preserving_other_fields() {
        let (env, root) = temp_env("json");
        let claude = env.home.join(".claude.json");
        std::fs::write(&claude, r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#).unwrap();
        register("claude", &env, "/opt/rakione-mcp").unwrap();
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&claude).unwrap()).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["mcpServers"]["other"]["command"], "x");
        assert_eq!(value["mcpServers"]["rakione"]["command"], "/opt/rakione-mcp");
        assert_eq!(value["mcpServers"]["rakione"]["type"], "stdio");
        assert!(status(spec("claude").unwrap(), &env).registered);
        assert!(unregister("claude", &env).unwrap());
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&claude).unwrap()).unwrap();
        assert!(value["mcpServers"].get("rakione").is_none());
        assert!(value["mcpServers"].get("other").is_some());
        assert!(!unregister("claude", &env).unwrap());

        register("opencode", &env, "/opt/rakione-mcp").unwrap();
        let oc = env.config_home.join("opencode/opencode.json");
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&oc).unwrap()).unwrap();
        assert_eq!(value["mcp"]["rakione"]["type"], "local");
        assert_eq!(value["mcp"]["rakione"]["command"][0], "/opt/rakione-mcp");
        assert_eq!(value["mcp"]["rakione"]["enabled"], true);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn registers_and_unregisters_codex_toml() {
        let (env, root) = temp_env("toml");
        let cfg = env.home.join(".codex/config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(&cfg, "model = \"o3\"\n\n[mcp_servers.other]\ncommand = \"other\"\n\n[profiles.x]\nfoo = 1\n").unwrap();
        register("codex", &env, "/opt/rakione-mcp").unwrap();
        let text = std::fs::read_to_string(&cfg).unwrap();
        assert!(text.contains("model = \"o3\""));
        assert!(text.contains("[mcp_servers.other]\ncommand = \"other\""));
        assert!(text.contains("[mcp_servers.rakione]\ncommand = \"/opt/rakione-mcp\"\nargs = []"));
        assert!(text.contains("[profiles.x]\nfoo = 1"));
        assert!(status(spec("codex").unwrap(), &env).registered);
        register("codex", &env, "/new/path").unwrap();
        let text = std::fs::read_to_string(&cfg).unwrap();
        assert_eq!(text.matches(CODEX_HEADER).count(), 1);
        assert!(text.contains("/new/path"));
        assert!(!text.contains("/opt/rakione-mcp"));
        unregister("codex", &env).unwrap();
        let text = std::fs::read_to_string(&cfg).unwrap();
        assert!(!text.contains(CODEX_HEADER));
        assert!(text.contains("[profiles.x]\nfoo = 1"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn antigravity_writes_every_location_in_use() {
        let (env, root) = temp_env("antigravity");
        let spec = spec("antigravity").unwrap();
        let main = env.home.join(".gemini/config/mcp_config.json");
        assert_eq!(register("antigravity", &env, "/opt/rakione-mcp").unwrap(), main);
        assert!(status(spec, &env).registered);

        let cli = env.home.join(".gemini/antigravity-cli/mcp_config.json");
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        assert!(!status(spec, &env).registered);
        register("antigravity", &env, "/opt/rakione-mcp").unwrap();
        for path in [&main, &cli] {
            assert!(std::fs::read_to_string(path).unwrap().contains("/opt/rakione-mcp"));
        }
        assert!(!env.home.join(".gemini/antigravity").exists());
        assert!(unregister("antigravity", &env).unwrap());
        assert!(!status(spec, &env).registered);
        assert!(!unregister("antigravity", &env).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_json_is_not_overwritten() {
        let (env, root) = temp_env("badjson");
        let cfg = env.home.join(".claude.json");
        std::fs::write(&cfg, "{ not json").unwrap();
        assert!(register("claude", &env, "/opt/rakione-mcp").is_err());
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(root);
    }
}
