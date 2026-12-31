// SPDX-License-Identifier: AGPL-3.0-or-later
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::os::unix::net::UnixStream;
use std::net::Shutdown;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
#[path = "../core/logging/logpath.rs"]
mod logpath;
#[allow(dead_code)]
#[path = "../core/ipc/sockpath.rs"]
mod sockpath;
#[allow(dead_code)]
#[path = "../core/ipc/status.rs"]
mod status;
#[allow(dead_code)]
#[path = "../core/workspace.rs"]
mod workspace;
#[allow(dead_code)]
#[path = "../core/mcp/config.rs"]
mod mcp_config;

use mcp_config::McpOptions;

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_SCRIPT_LEN: usize = 16 * 1024 * 1024;
const UNSUPPORTED: &str = "unsupported: Rakione does not support this Roblox version, so scripts cannot run.";
const DEFAULT_LOG_LINES: u64 = 100;
const MAX_LOG_LINES: u64 = 2000;
const MAX_LOG_BYTES: u64 = 256 * 1024;
const MAX_SCRIPT_SEARCH_BYTES: u64 = 512 * 1024;
const MAX_WAIT_MS: u64 = 10_000;
const MAX_WORKSPACE_READ_BYTES: u64 = 4 * 1024 * 1024;

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let reply = match serde_json::from_slice::<Value>(&line) {
            Ok(msg) => handle(&msg),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

struct ServerConfig {
    options: McpOptions,
    sock: String,
    log: String,
    scripts_root: PathBuf,
    workspace_root: PathBuf,
}

impl ServerConfig {
    fn load() -> Self {
        let text = std::fs::read_to_string(mcp_config::settings_path()).unwrap_or_default();
        let options = McpOptions::parse(&text);
        let env_nonempty = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let setting = |key: &str| {
            mcp_config::setting(&text, key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let sock = env_nonempty("RAKIONE_SOCK")
            .or_else(|| setting("sock_path"))
            .unwrap_or_else(sockpath::from_env);
        let log = env_nonempty("RAKIONE_LOG")
            .or_else(|| setting("log_path"))
            .or_else(|| logpath::latest_in_env_dir().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let scripts_root = setting("scripts_dir")
            .map(PathBuf::from)
            .unwrap_or_else(mcp_config::default_scripts_dir);
        let workspace_root = workspace::root();
        Self { options, sock, log, scripts_root, workspace_root }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Execute,
    Scripts,
    Logs,
    Workspace,
    Info,
}

impl Group {
    fn enabled(self, o: &McpOptions) -> bool {
        o.enabled
            && match self {
                Group::Execute => o.tools_execute,
                Group::Scripts => o.tools_scripts,
                Group::Logs => o.tools_logs,
                Group::Workspace => o.tools_workspace,
                Group::Info => o.tools_info,
            }
    }
}

struct ToolSpec {
    name: &'static str,
    group: Group,
    write: bool,
    description: &'static str,
    schema: Value,
}

fn tool_specs() -> Vec<ToolSpec> {
    let empty = json!({ "type": "object", "properties": {} });
    let string_prop = |desc: &str| json!({ "type": "string", "description": desc });
    let lines_prop = json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_LOG_LINES,
        "default": DEFAULT_LOG_LINES,
    });
    vec![
        ToolSpec {
            name: "execute_script",
            group: Group::Execute,
            write: true,
            description: "Send Luau source to the Rakione executor to run in the game. Success means the script was delivered; pass wait_ms to also return log output written afterward, or use read_log.",
            schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Luau source code" },
                    "wait_ms": { "type": "integer", "minimum": 0, "maximum": MAX_WAIT_MS, "description": "How long to wait before returning new log output (default 0)" },
                },
                "required": ["script"],
            }),
        },
        ToolSpec {
            name: "execute_file",
            group: Group::Execute,
            write: true,
            description: "Read a script from the Rakione scripts folder and send it to the executor.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Path relative to the scripts folder"),
                    "wait_ms": { "type": "integer", "minimum": 0, "maximum": MAX_WAIT_MS, "description": "How long to wait before returning new log output (default 0)" },
                },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "list_scripts",
            group: Group::Scripts,
            write: false,
            description: "List scripts in the Rakione scripts folder (the UI Library).",
            schema: json!({
                "type": "object",
                "properties": {
                    "query": string_prop("Optional case-insensitive filter on the relative path"),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 200 },
                },
            }),
        },
        ToolSpec {
            name: "read_script",
            group: Group::Scripts,
            write: false,
            description: "Read a script from the Rakione scripts folder.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("Path relative to the scripts folder") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "write_script",
            group: Group::Scripts,
            write: true,
            description: "Create or overwrite a script in the Rakione scripts folder. A name without a script extension gets .luau.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Path relative to the scripts folder"),
                    "content": string_prop("Script source"),
                    "append": { "type": "boolean", "default": false },
                },
                "required": ["path", "content"],
            }),
        },
        ToolSpec {
            name: "delete_script",
            group: Group::Scripts,
            write: true,
            description: "Delete a script file from the Rakione scripts folder.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("Path relative to the scripts folder") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "search_scripts",
            group: Group::Scripts,
            write: false,
            description: "Search the text of scripts in the Rakione scripts folder.",
            schema: json!({
                "type": "object",
                "properties": {
                    "query": string_prop("Text to find (case-insensitive)"),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                },
                "required": ["query"],
            }),
        },
        ToolSpec {
            name: "read_log",
            group: Group::Logs,
            write: false,
            description: "Read the last lines of the Rakione log (script output, errors, library diagnostics).",
            schema: json!({
                "type": "object",
                "properties": {
                    "lines": lines_prop,
                    "contains": string_prop("Optional case-insensitive filter"),
                },
            }),
        },
        ToolSpec {
            name: "list_logs",
            group: Group::Logs,
            write: false,
            description: "List Rakione log files, newest first.",
            schema: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 50 },
                },
            }),
        },
        ToolSpec {
            name: "connection_status",
            group: Group::Info,
            write: false,
            description: "Check whether the injected library is listening on its socket and ready for scripts.",
            schema: empty.clone(),
        },
        ToolSpec {
            name: "get_info",
            group: Group::Info,
            write: false,
            description: "Return Rakione's MCP configuration: enabled tool groups, socket, log, scripts folder and workspace.",
            schema: empty.clone(),
        },
        ToolSpec {
            name: "list_luau_functions",
            group: Group::Info,
            write: false,
            description: "List the Luau executor APIs Rakione injects, grouped by area.",
            schema: json!({
                "type": "object",
                "properties": {
                    "group": string_prop("Optional group name filter"),
                    "query": string_prop("Optional name substring filter (case-insensitive)"),
                },
            }),
        },
        ToolSpec {
            name: "list_workspace",
            group: Group::Workspace,
            write: false,
            description: "List files in the executor workspace (the folder readfile/writefile/listfiles use).",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Folder relative to the workspace root (default root)"),
                    "recursive": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 200 },
                },
            }),
        },
        ToolSpec {
            name: "read_workspace_file",
            group: Group::Workspace,
            write: false,
            description: "Read a file from the executor workspace.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("File path relative to the workspace root") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "write_workspace_file",
            group: Group::Workspace,
            write: true,
            description: "Write or append a file in the executor workspace (the same rules as writefile/appendfile).",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("File path relative to the workspace root"),
                    "content": string_prop("File contents"),
                    "append": { "type": "boolean", "default": false },
                },
                "required": ["path", "content"],
            }),
        },
        ToolSpec {
            name: "delete_workspace_file",
            group: Group::Workspace,
            write: true,
            description: "Delete a file from the executor workspace.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("File path relative to the workspace root") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "make_workspace_folder",
            group: Group::Workspace,
            write: true,
            description: "Create a folder in the executor workspace.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("Folder path relative to the workspace root") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "delete_workspace_folder",
            group: Group::Workspace,
            write: true,
            description: "Delete a folder and its contents from the executor workspace.",
            schema: json!({
                "type": "object",
                "properties": { "path": string_prop("Folder path relative to the workspace root") },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "get_game_info",
            group: Group::Execute,
            write: false,
            description: "Return live game metadata from the running Roblox client (PlaceId, GameId, JobId, player count, LocalPlayer name/UserId, character position and health).",
            schema: empty.clone(),
        },
        ToolSpec {
            name: "list_players",
            group: Group::Execute,
            write: false,
            description: "List players currently in the server (Name, DisplayName, UserId, Team, distance from LocalPlayer).",
            schema: empty.clone(),
        },
        ToolSpec {
            name: "get_workspace_tree",
            group: Group::Execute,
            write: false,
            description: "Browse the game's Workspace (or any DataModel path) as a tree of Name/ClassName entries.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Dot-separated DataModel path (default: Workspace)"),
                    "depth": { "type": "integer", "minimum": 1, "maximum": 8, "default": 2 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 150 },
                },
            }),
        },
        ToolSpec {
            name: "find_instances",
            group: Group::Execute,
            write: false,
            description: "Search the DataModel by root path, name substring, and/or ClassName (e.g. RemoteEvent, RemoteFunction, LocalScript, ModuleScript).",
            schema: json!({
                "type": "object",
                "properties": {
                    "root": string_prop("Dot-separated root path (default: game)"),
                    "class_name": string_prop("Optional ClassName filter (exact or IsA)"),
                    "query": string_prop("Optional case-insensitive Name substring"),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                },
            }),
        },
        ToolSpec {
            name: "get_instance_properties",
            group: Group::Execute,
            write: false,
            description: "Inspect a DataModel instance path: ClassName, FullName, child count, attributes, tags, and common properties.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Dot-separated DataModel path (e.g. Workspace.Baseplate)"),
                },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "decompile_script",
            group: Group::Execute,
            write: false,
            description: "Call Rakione's decompile() on a LocalScript or ModuleScript path and return the source.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Dot-separated DataModel path to the script"),
                    "wait_ms": { "type": "integer", "minimum": 100, "maximum": 15000, "default": 5000 },
                },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "get_loaded_modules",
            group: Group::Execute,
            write: false,
            description: "List loaded ModuleScripts via getloadedmodules().",
            schema: json!({
                "type": "object",
                "properties": {
                    "query": string_prop("Optional case-insensitive path filter"),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                },
            }),
        },
        ToolSpec {
            name: "get_running_scripts",
            group: Group::Execute,
            write: false,
            description: "List currently running scripts via getrunningscripts().",
            schema: json!({
                "type": "object",
                "properties": {
                    "query": string_prop("Optional case-insensitive path filter"),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                },
            }),
        },
        ToolSpec {
            name: "fire_remote",
            group: Group::Execute,
            write: true,
            description: "Fire a RemoteEvent (FireServer) or invoke a RemoteFunction (InvokeServer) at the given DataModel path with JSON arguments.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": string_prop("Dot-separated DataModel path to the RemoteEvent or RemoteFunction"),
                    "args": { "type": "array", "description": "JSON array of arguments passed to FireServer/InvokeServer", "default": [] },
                    "wait_ms": { "type": "integer", "minimum": 100, "maximum": 15000, "default": 3000 },
                },
                "required": ["path"],
            }),
        },
        ToolSpec {
            name: "spy_remotes",
            group: Group::Execute,
            write: true,
            description: "Temporarily hook __namecall to log outgoing FireServer/InvokeServer calls for duration_ms and return the captured calls.",
            schema: json!({
                "type": "object",
                "properties": {
                    "duration_ms": { "type": "integer", "minimum": 200, "maximum": 15000, "default": 3000 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 },
                },
            }),
        },
    ]
}

fn tool_available(spec: &ToolSpec, opts: &McpOptions) -> bool {
    spec.group.enabled(opts) && !(opts.read_only && spec.write)
}

fn tools(opts: &McpOptions) -> Value {
    let list: Vec<Value> = tool_specs()
        .into_iter()
        .filter(|s| tool_available(s, opts))
        .map(|s| {
            json!({
                "name": s.name,
                "description": s.description,
                "inputSchema": s.schema,
            })
        })
        .collect();
    Value::Array(list)
}

fn tool(name: &str) -> Option<ToolSpec> {
    tool_specs().into_iter().find(|s| s.name == name)
}

fn handle(msg: &Value) -> Option<Value> {
    let cfg = ServerConfig::load();
    handle_with(msg, &cfg)
}

fn handle_with(msg: &Value, cfg: &ServerConfig) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(error(Value::Null, -32600, "invalid request"));
    };
    let id = obj.get("id")?.clone();
    let method = obj.get("method")?.as_str().unwrap_or("");
    let params = &msg["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOL_VERSIONS
                .iter()
                .copied()
                .find(|v| *v == asked)
                .unwrap_or(PROTOCOL_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "rakione", "version": env!("CARGO_PKG_VERSION") },
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools(&cfg.options) }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = &params["arguments"];
            let Some(spec) = tool(name) else {
                return Some(error(id, -32602, &format!("unknown tool: {name}")));
            };
            if !tool_available(&spec, &cfg.options) {
                let why = if !cfg.options.enabled {
                    "the MCP server is disabled in Rakione settings"
                } else if cfg.options.read_only && spec.write {
                    "read-only mode is on in Rakione settings"
                } else {
                    "this tool group is disabled in Rakione settings"
                };
                return Some(error(id, -32602, &format!("tool {name} is unavailable: {why}")));
            }
            let outcome = dispatch(name, args, cfg);
            let (text, is_error) = match outcome {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
        }
        _ => return Some(error(id, -32601, &format!("method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn dispatch(name: &str, args: &Value, cfg: &ServerConfig) -> Result<String, String> {
    match name {
        "execute_script" => execute_script(cfg, args),
        "execute_file" => execute_file(cfg, args),
        "list_scripts" => list_scripts(cfg, args),
        "read_script" => read_script(cfg, args),
        "write_script" => write_script(cfg, args),
        "delete_script" => delete_script(cfg, args),
        "search_scripts" => search_scripts(cfg, args),
        "read_log" => read_log(&cfg.log, args),
        "list_logs" => list_logs(args),
        "connection_status" => Ok(connection_status(&cfg.sock)),
        "get_info" => Ok(get_info(cfg)),
        "list_luau_functions" => Ok(list_luau_functions(args)),
        "list_workspace" => list_workspace(cfg, args),
        "read_workspace_file" => read_workspace_file(cfg, args),
        "write_workspace_file" => write_workspace_file(cfg, args),
        "delete_workspace_file" => delete_workspace_file(cfg, args),
        "make_workspace_folder" => make_workspace_folder(cfg, args),
        "delete_workspace_folder" => delete_workspace_folder(cfg, args),
        "get_game_info" => get_game_info(cfg),
        "list_players" => list_players(cfg),
        "get_workspace_tree" => get_workspace_tree(cfg, args),
        "find_instances" => find_instances(cfg, args),
        "get_instance_properties" => get_instance_properties(cfg, args),
        "decompile_script" => decompile_script(cfg, args),
        "get_loaded_modules" => get_loaded_modules(cfg, args),
        "get_running_scripts" => get_running_scripts(cfg, args),
        "fire_remote" => fire_remote(cfg, args),
        "spy_remotes" => spy_remotes(cfg, args),
        _ => Err(format!("unknown tool: {name}")),
    }
}

fn execute_script(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let src = args["script"].as_str().ok_or("missing string argument: script")?;
    deliver(cfg, src, args).map(|msg| format!("{msg}\nSent {} bytes to {}.", src.len(), cfg.sock))
}

fn execute_file(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = args["path"].as_str().ok_or("missing string argument: path")?;
    let path = checked_path(&cfg.scripts_root, rel, false)?;
    let src = std::fs::read_to_string(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    deliver(cfg, &src, args).map(|msg| format!("{msg}\nSent {} bytes from {rel} to {}.", src.len(), cfg.sock))
}

fn deliver(cfg: &ServerConfig, src: &str, args: &Value) -> Result<String, String> {
    if src.is_empty() {
        return Err("script is empty".into());
    }
    if src.len() > MAX_SCRIPT_LEN {
        return Err(format!("script is larger than {MAX_SCRIPT_LEN} bytes"));
    }
    let wait_ms = args.get("wait_ms").and_then(Value::as_u64).unwrap_or(0).min(MAX_WAIT_MS);
    let before = if wait_ms > 0 { std::fs::metadata(&cfg.log).map(|m| m.len()).ok() } else { None };
    if UnixStream::connect(&cfg.sock).is_ok_and(|s| status::is_unsupported(&s)) {
        return Err(UNSUPPORTED.into());
    }
    let started = std::time::Instant::now();
    let wait = Duration::from_millis(if wait_ms == 0 { 5000 } else { wait_ms });
    let outcome = status::run(&cfg.sock, src, wait).map_err(|e| format!("could not send to {}: {e}", cfg.sock))?;
    let result = match outcome {
        status::Outcome::Returned(values) if values.is_empty() => "\nThe script finished.".into(),
        status::Outcome::Returned(values) => format!("\nThe script returned: {values}"),
        status::Outcome::Running => "\nThe script yielded and is still running.".into(),
        status::Outcome::NoAnswer => "\nNo answer yet; the script may still be queued.".into(),
        status::Outcome::Failed(e) => return Err(format!("the script failed: {e}")),
    };
    if wait_ms == 0 {
        return Ok(result);
    }
    std::thread::sleep(Duration::from_millis(wait_ms).saturating_sub(started.elapsed()));
    let log = match before.and_then(|start| read_between(&cfg.log, start).ok()) {
        Some(text) if !text.trim().is_empty() => format!("\nNew log output:\n{text}"),
        _ => format!("\nNo new log output after {wait_ms} ms."),
    };
    Ok(result + &log)
}

fn send_script(sock: &str, src: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(sock)?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(&(src.len() as u32).to_le_bytes())?;
    stream.write_all(src.as_bytes())
}

fn lua_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

const RESOLVE_LUA: &str = r#"
local function __rk_resolve(path)
    if not path or path == "" or path == "game" then return game end
    local cur = game
    for seg in string.gmatch(path, "[^%.]+") do
        if cur == game then
            local ok, svc = pcall(function() return game:GetService(seg) end)
            if ok and svc then cur = svc else cur = cur:FindFirstChild(seg) end
        else
            cur = cur:FindFirstChild(seg)
        end
        if not cur then return nil, "not found: " .. tostring(seg) .. " in " .. tostring(path) end
    end
    return cur
end
"#;

fn run_probe(cfg: &ServerConfig, body: &str, wait_ms: u64) -> Result<String, String> {
    if cfg.log.is_empty() {
        return Err("no log file configured to read probe output".into());
    }
    if UnixStream::connect(&cfg.sock).is_ok_and(|s| status::is_unsupported(&s)) {
        return Err(UNSUPPORTED.into());
    }
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tag = format!("RKMCP_{}_{}", std::process::id(), nanos % 1_000_000_000);
    let done_mark = format!("[{tag}:DONE]");
    let err_mark = format!("[{tag}:ERR]");
    let out_mark = format!("[{tag}:OUT]");

    let wrapped = format!(
        "task.spawn(function()\n\
         local __hs = game:GetService('HttpService')\n\
         {RESOLVE_LUA}\n\
         local __ok, __res = pcall(function()\n{body}\nend)\n\
         if __ok then\n\
           local __txt = (type(__res) == 'string') and __res or __hs:JSONEncode(__res)\n\
           print('{out_mark} ' .. tostring(__txt))\n\
           print('{done_mark}')\n\
         else\n\
           print('{err_mark} ' .. tostring(__res))\n\
         end\n\
         end)\n"
    );

    let before = std::fs::metadata(&cfg.log).map(|m| m.len()).unwrap_or(0);
    send_script(&cfg.sock, &wrapped).map_err(|e| format!("could not send to {}: {e}", cfg.sock))?;

    let deadline = std::time::Instant::now() + Duration::from_millis(wait_ms.clamp(100, 15_000));
    loop {
        if let Ok(text) = read_between(&cfg.log, before) {
            if let Some(pos) = text.find(&err_mark) {
                let msg = text[pos + err_mark.len()..].lines().next().unwrap_or("").trim();
                return Err(format!("game error: {msg}"));
            }
            if text.contains(&done_mark) {
                let mut collected = Vec::new();
                for line in text.lines() {
                    if let Some(pos) = line.find(&out_mark) {
                        collected.push(line[pos + out_mark.len()..].trim_start());
                    }
                }
                return Ok(collected.join("\n"));
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!("timed out after {wait_ms} ms waiting for game response (is a game running with Rakione injected?)"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn get_game_info(cfg: &ServerConfig) -> Result<String, String> {
    let body = r#"
local Players = game:GetService("Players")
local lp = Players.LocalPlayer
local char = lp and lp.Character
local hrp = char and char:FindFirstChild("HumanoidRootPart")
local hum = char and char:FindFirstChildOfClass("Humanoid")
local pos = hrp and { x = hrp.Position.X, y = hrp.Position.Y, z = hrp.Position.Z } or nil
return {
    placeId = game.PlaceId,
    gameId = game.GameId,
    jobId = game.JobId,
    playerCount = #Players:GetPlayers(),
    maxPlayers = Players.MaxPlayers,
    localPlayer = lp and {
        name = lp.Name,
        displayName = lp.DisplayName,
        userId = lp.UserId,
        team = lp.Team and lp.Team.Name or nil,
        position = pos,
        health = hum and hum.Health or nil,
        maxHealth = hum and hum.MaxHealth or nil,
    } or nil,
}
"#;
    run_probe(cfg, body, 3000)
}

fn list_players(cfg: &ServerConfig) -> Result<String, String> {
    let body = r#"
local Players = game:GetService("Players")
local lp = Players.LocalPlayer
local lhrp = lp and lp.Character and lp.Character:FindFirstChild("HumanoidRootPart")
local out = {}
for _, p in ipairs(Players:GetPlayers()) do
    local hrp = p.Character and p.Character:FindFirstChild("HumanoidRootPart")
    local dist = (lhrp and hrp) and (lhrp.Position - hrp.Position).Magnitude or nil
    table.insert(out, {
        name = p.Name,
        displayName = p.DisplayName,
        userId = p.UserId,
        team = p.Team and p.Team.Name or nil,
        distance = dist and math.floor(dist * 10) / 10 or nil,
        isLocal = (p == lp),
    })
end
return out
"#;
    run_probe(cfg, body, 3000)
}

fn get_workspace_tree(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or("Workspace");
    let depth = args.get("depth").and_then(Value::as_u64).unwrap_or(2).clamp(1, 8);
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(150).clamp(1, 500);
    let body = format!(
        r#"
local root, err = __rk_resolve({path})
if not root then error(err) end
local maxDepth = {depth}
local limit = {limit}
local count = 0
local truncated = false
local function walk(inst, d)
    if count >= limit then truncated = true return nil end
    count = count + 1
    local node = {{ name = inst.Name, className = inst.ClassName }}
    if d < maxDepth then
        local kids = inst:GetChildren()
        if #kids > 0 then
            node.children = {{}}
            for _, c in ipairs(kids) do
                if count >= limit then truncated = true break end
                table.insert(node.children, walk(c, d + 1))
            end
        end
    else
        local n = #inst:GetChildren()
        if n > 0 then node.childCount = n end
    end
    return node
end
return {{ root = root:GetFullName(), truncated = truncated, count = count, tree = walk(root, 0) }}
"#,
        path = lua_str(path),
        depth = depth,
        limit = limit,
    );
    run_probe(cfg, &body, 4000)
}

fn find_instances(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let root = args.get("root").and_then(Value::as_str).unwrap_or("game");
    let class_name = args.get("class_name").and_then(Value::as_str).unwrap_or("");
    let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 500);
    let body = format!(
        r#"
local root, err = __rk_resolve({root})
if not root then error(err) end
local cls = {cls}
local q = {query}
local limit = {limit}
local out = {{}}
local truncated = false
for _, inst in ipairs(root:GetDescendants()) do
    local okCls = (cls == "") or (inst.ClassName == cls) or inst:IsA(cls)
    local okQ = (q == "") or (string.find(string.lower(inst.Name), q, 1, true) ~= nil)
    if okCls and okQ then
        if #out >= limit then truncated = true break end
        table.insert(out, {{ name = inst.Name, className = inst.ClassName, path = inst:GetFullName() }})
    end
end
return {{ root = root:GetFullName(), count = #out, truncated = truncated, matches = out }}
"#,
        root = lua_str(root),
        cls = lua_str(class_name),
        query = lua_str(&query),
        limit = limit,
    );
    run_probe(cfg, &body, 5000)
}

fn get_instance_properties(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let path = args["path"].as_str().ok_or("missing string argument: path")?;
    let body = format!(
        r#"
local inst, err = __rk_resolve({path})
if not inst then error(err) end
local attrs = {{}}
local okA, rawA = pcall(function() return inst:GetAttributes() end)
if okA and type(rawA) == "table" then
    for k, v in pairs(rawA) do attrs[tostring(k)] = tostring(v) end
end
local tags = {{}}
local okT, rawT = pcall(function() return game:GetService("CollectionService"):GetTags(inst) end)
if okT and type(rawT) == "table" then tags = rawT end
local props = {{}}
local candidates = {{
    "Value", "Text", "Visible", "Enabled", "Disabled", "Anchored", "CanCollide",
    "Transparency", "Size", "Position", "CFrame", "Color", "Material", "Health",
    "MaxHealth", "WalkSpeed", "JumpPower", "SoundId", "Image", "MeshId", "Texture",
}}
for _, prop in ipairs(candidates) do
    local ok, val = pcall(function() return inst[prop] end)
    if ok and val ~= nil then props[prop] = tostring(val) end
end
return {{
    name = inst.Name,
    className = inst.ClassName,
    fullName = inst:GetFullName(),
    parent = inst.Parent and inst.Parent:GetFullName() or nil,
    childCount = #inst:GetChildren(),
    attributes = attrs,
    tags = tags,
    properties = props,
}}
"#,
        path = lua_str(path),
    );
    run_probe(cfg, &body, 3000)
}

fn decompile_script(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let path = args["path"].as_str().ok_or("missing string argument: path")?;
    let wait_ms = args.get("wait_ms").and_then(Value::as_u64).unwrap_or(5000).clamp(100, 15_000);
    let body = format!(
        r#"
local inst, err = __rk_resolve({path})
if not inst then error(err) end
if type(decompile) ~= "function" then error("decompile() is not available") end
return decompile(inst)
"#,
        path = lua_str(path),
    );
    run_probe(cfg, &body, wait_ms)
}

fn get_loaded_modules(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 500);
    let body = format!(
        r#"
if type(getloadedmodules) ~= "function" then error("getloadedmodules() is not available") end
local q = {query}
local limit = {limit}
local out = {{}}
for _, m in ipairs(getloadedmodules()) do
    local p = m:GetFullName()
    if q == "" or string.find(string.lower(p), q, 1, true) then
        if #out >= limit then break end
        table.insert(out, p)
    end
end
return out
"#,
        query = lua_str(&query),
        limit = limit,
    );
    run_probe(cfg, &body, 4000)
}

fn get_running_scripts(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 500);
    let body = format!(
        r#"
if type(getrunningscripts) ~= "function" then error("getrunningscripts() is not available") end
local q = {query}
local limit = {limit}
local out = {{}}
for _, s in ipairs(getrunningscripts()) do
    local p = s:GetFullName()
    if q == "" or string.find(string.lower(p), q, 1, true) then
        if #out >= limit then break end
        table.insert(out, {{ name = s.Name, className = s.ClassName, path = p }})
    end
end
return out
"#,
        query = lua_str(&query),
        limit = limit,
    );
    run_probe(cfg, &body, 4000)
}

fn fire_remote(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let path = args["path"].as_str().ok_or("missing string argument: path")?;
    let wait_ms = args.get("wait_ms").and_then(Value::as_u64).unwrap_or(3000).clamp(100, 15_000);
    let call_args = args.get("args").cloned().unwrap_or_else(|| json!([]));
    if !call_args.is_array() {
        return Err("args must be a JSON array".into());
    }
    let call_args_json = serde_json::to_string(&call_args).map_err(|e| e.to_string())?;
    let body = format!(
        r#"
local inst, err = __rk_resolve({path})
if not inst then error(err) end
local argv = __hs:JSONDecode({argv})
if inst:IsA("RemoteEvent") then
    inst:FireServer(table.unpack(argv))
    return {{ ok = true, kind = "RemoteEvent", path = inst:GetFullName(), fired = true }}
elseif inst:IsA("RemoteFunction") then
    local ret = table.pack(inst:InvokeServer(table.unpack(argv)))
    local out = {{}}
    for i = 1, ret.n do
        local v = ret[i]
        table.insert(out, (type(v) == "string" or type(v) == "number" or type(v) == "boolean") and v or tostring(v))
    end
    return {{ ok = true, kind = "RemoteFunction", path = inst:GetFullName(), returned = out }}
else
    error("instance is not a RemoteEvent or RemoteFunction: " .. inst.ClassName)
end
"#,
        path = lua_str(path),
        argv = lua_str(&call_args_json),
    );
    run_probe(cfg, &body, wait_ms)
}

fn spy_remotes(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let duration_ms = args.get("duration_ms").and_then(Value::as_u64).unwrap_or(3000).clamp(200, 15_000);
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, 200);
    let body = format!(
        r##"
if type(hookmetamethod) ~= "function" or type(getnamecallmethod) ~= "function" then
    error("hookmetamethod/getnamecallmethod not available")
end
local calls = {{}}
local limit = {limit}
local active = true
local old
old = hookmetamethod(game, "__namecall", function(self, ...)
    local method = getnamecallmethod()
    if active and (method == "FireServer" or method == "InvokeServer") and #calls < limit then
        local argv = {{}}
        local n = select("#", ...)
        for i = 1, n do
            local v = select(i, ...)
            table.insert(argv, tostring(v))
        end
        local ok, p = pcall(function() return self:GetFullName() end)
        table.insert(calls, {{ method = method, path = ok and p or tostring(self), args = argv }})
    end
    return old(self, ...)
end)
task.wait({secs})
active = false
hookmetamethod(game, "__namecall", old)
return {{ durationMs = {duration_ms}, count = #calls, calls = calls }}
"##,
        limit = limit,
        secs = (duration_ms as f64) / 1000.0,
        duration_ms = duration_ms,
    );
    run_probe(cfg, &body, duration_ms + 3000)
}

fn normalize_rel(input: &str) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("path is empty".into());
    }
    if input.starts_with('/') || input.contains('\\') || input.contains('\0') {
        return Err(format!("path must be relative to the folder: {input}"));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(input).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            _ => return Err(format!("path must stay inside the folder: {input}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("path is empty".into());
    }
    Ok(out)
}

fn checked_path(root: &Path, rel: &str, create_root: bool) -> Result<PathBuf, String> {
    let rel = normalize_rel(rel)?;
    if create_root {
        std::fs::create_dir_all(root).map_err(|e| format!("could not create {}: {e}", root.display()))?;
    }
    let root_canon = std::fs::canonicalize(root).map_err(|e| format!("could not use {}: {e}", root.display()))?;
    let joined = root_canon.join(&rel);
    let mut probe = joined.clone();
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    if probe.exists() {
        let canon = std::fs::canonicalize(&probe).map_err(|e| format!("could not resolve {}: {e}", probe.display()))?;
        if !canon.starts_with(&root_canon) {
            return Err(format!("path escapes the folder: {}", rel.display()));
        }
    }
    Ok(joined)
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "lua" | "luau" | "txt"))
}

fn script_write_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = normalize_rel(rel)?;
    let rel = if is_script(&rel) {
        rel
    } else {
        let mut name = rel.as_os_str().to_os_string();
        name.push(".luau");
        PathBuf::from(name)
    };
    checked_path(root, &rel.to_string_lossy(), true)
}

fn walk_files(dir: &Path, root: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>, truncated: &mut bool) {
    const MAX_FILES: usize = 5000;
    const MAX_DEPTH: usize = 8;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for ent in entries {
        if out.len() >= MAX_FILES {
            *truncated = true;
            return;
        }
        let name = ent.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = ent.path();
        let Ok(ft) = ent.file_type() else { continue };
        if ft.is_dir() {
            if depth < MAX_DEPTH {
                walk_files(&path, root, depth + 1, out, truncated);
            }
        } else if ft.is_file() && is_script(&path) {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn script_files(cfg: &ServerConfig) -> (Vec<(String, PathBuf)>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    if cfg.scripts_root.is_dir() {
        walk_files(&cfg.scripts_root, &cfg.scripts_root, 0, &mut out, &mut truncated);
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    (out, truncated)
}

fn list_scripts(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let query = args.get("query").and_then(Value::as_str).map(|s| s.to_lowercase());
    let limit = arg_limit(args, 200, 2000) as usize;
    let (files, truncated) = script_files(cfg);
    let mut rows = Vec::new();
    for (rel, path) in files {
        if let Some(q) = &query
            && !rel.to_lowercase().contains(q)
        {
            continue;
        }
        let md = std::fs::metadata(&path).ok();
        rows.push(json!({
            "path": rel,
            "size": md.as_ref().map(|m| m.len()).unwrap_or(0),
            "modified": md.and_then(|m| m.modified().ok()).and_then(unix_secs),
        }));
        if rows.len() >= limit {
            break;
        }
    }
    Ok(pretty(&json!({
        "root": cfg.scripts_root.display().to_string(),
        "files": rows,
        "truncated": truncated || rows.len() >= limit,
    })))
}

fn read_script(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = args["path"].as_str().ok_or("missing string argument: path")?;
    let path = checked_path(&cfg.scripts_root, rel, false)?;
    let data = std::fs::read(&path).map_err(|e| format!("could not read {rel}: {e}"))?;
    if data.len() > MAX_SCRIPT_LEN {
        return Err(format!("{rel} is larger than {MAX_SCRIPT_LEN} bytes"));
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn write_script(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = args["path"].as_str().ok_or("missing string argument: path")?;
    let content = args["content"].as_str().ok_or("missing string argument: content")?;
    let append = args.get("append").and_then(Value::as_bool).unwrap_or(false);
    let path = script_write_path(&cfg.scripts_root, rel)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not create folder: {e}"))?;
    }
    if append {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("could not open {}: {e}", path.display()))?;
        f.write_all(content.as_bytes()).map_err(|e| format!("could not write {}: {e}", path.display()))?;
    } else {
        std::fs::write(&path, content).map_err(|e| format!("could not write {}: {e}", path.display()))?;
    }
    let shown = path.strip_prefix(&cfg.scripts_root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    Ok(format!("Wrote {} bytes to {shown}.", content.len()))
}

fn delete_script(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = args["path"].as_str().ok_or("missing string argument: path")?;
    let path = checked_path(&cfg.scripts_root, rel, false)?;
    if !path.is_file() {
        return Err(format!("not a script file: {rel}"));
    }
    std::fs::remove_file(&path).map_err(|e| format!("could not delete {rel}: {e}"))?;
    Ok(format!("Deleted {rel}."))
}

fn search_scripts(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let query = args["query"].as_str().ok_or("missing string argument: query")?;
    if query.is_empty() {
        return Err("query is empty".into());
    }
    let needle = query.to_lowercase();
    let limit = arg_limit(args, 100, 500) as usize;
    let (files, _) = script_files(cfg);
    let mut matches = Vec::new();
    for (rel, path) in files {
        let Ok(f) = std::fs::File::open(&path) else { continue };
        let mut buf = Vec::new();
        if f.take(MAX_SCRIPT_SEARCH_BYTES).read_to_end(&mut buf).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&buf);
        for (i, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                matches.push(json!({ "path": rel, "line": i + 1, "text": line }));
                if matches.len() >= limit {
                    return Ok(pretty(&json!({ "query": query, "matches": matches, "truncated": true })));
                }
            }
        }
    }
    Ok(pretty(&json!({ "query": query, "matches": matches, "truncated": false })))
}

fn arg_limit(args: &Value, default: u64, max: u64) -> u64 {
    match &args["limit"] {
        Value::Null => default,
        v => v.as_u64().unwrap_or(default).clamp(1, max),
    }
}

fn unix_secs(t: SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}

fn read_log(path: &str, args: &Value) -> Result<String, String> {
    if path.is_empty() {
        return Err("no log file found".into());
    }
    let lines = match &args["lines"] {
        Value::Null => DEFAULT_LOG_LINES,
        v => v.as_u64().ok_or("lines must be a positive integer")?,
    };
    let lines = lines.clamp(1, MAX_LOG_LINES) as usize;
    let contains = args.get("contains").and_then(Value::as_str).filter(|s| !s.is_empty());
    let all = tail_lines(path, MAX_LOG_LINES as usize).map_err(|e| format!("could not read {path}: {e}"))?;
    let mut out: Vec<&str> = match contains {
        Some(q) => {
            let q = q.to_lowercase();
            all.iter().filter(|l| l.to_lowercase().contains(&q)).map(String::as_str).collect()
        }
        None => all.iter().map(String::as_str).collect(),
    };
    let start = out.len().saturating_sub(lines);
    out = out[start..].to_vec();
    Ok(out.join("\n"))
}

fn tail_lines(path: &str, max_lines: usize) -> io::Result<Vec<String>> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(MAX_LOG_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    file.take(MAX_LOG_BYTES).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    let mut all: Vec<String> = text.lines().map(str::to_string).collect();
    if start > 0 && all.len() > 1 {
        all.remove(0);
    }
    if all.len() > max_lines {
        all.drain(..all.len() - max_lines);
    }
    Ok(all)
}

fn read_between(path: &str, start: u64) -> io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len <= start {
        return Ok(String::new());
    }
    let start = start.max(len.saturating_sub(MAX_LOG_BYTES));
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    file.take(MAX_LOG_BYTES).read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn list_logs(args: &Value) -> Result<String, String> {
    let limit = arg_limit(args, 50, 500) as usize;
    let dir = logpath::log_dir(
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    );
    let mut rows = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("rakione-") && name.ends_with(".log")) {
                continue;
            }
            let md = ent.metadata().ok();
            rows.push((
                name,
                ent.path(),
                md.as_ref().map(|m| m.len()).unwrap_or(0),
                md.and_then(|m| m.modified().ok()).and_then(unix_secs),
            ));
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let files: Vec<Value> = rows
        .into_iter()
        .take(limit)
        .map(|(name, path, size, modified)| {
            json!({
                "name": name,
                "path": path.display().to_string(),
                "size": size,
                "modified": modified,
            })
        })
        .collect();
    Ok(pretty(&json!({ "folder": dir.display().to_string(), "logs": files })))
}

fn connection_status(sock: &str) -> String {
    let state = if !Path::new(sock).exists() {
        "missing: the socket does not exist. Start the game with Rakione injected.".to_string()
    } else {
        match probe_status(sock) {
            Ok(Some(s)) => match s {
                status::Status::Ready => "ready: the injected library accepts scripts.".to_string(),
                status::Status::Waiting => {
                    "waiting: the library is loaded but Luau is not running in a game yet.".to_string()
                }
                status::Status::Menu => {
                    "menu: Roblox is running outside a game; join a game to run scripts.".to_string()
                }
                status::Status::Unsupported => UNSUPPORTED.to_string(),
            },
            Ok(None) => "connected: the library accepted the connection but did not answer the status query.".to_string(),
            Err(e) => format!("refused: the socket file exists but cannot be connected to ({e})."),
        }
    };
    format!("{state}\nsocket: {sock}")
}

fn probe_status(sock: &str) -> io::Result<Option<status::Status>> {
    let mut stream = UnixStream::connect(sock)?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    stream.write_all(&status::QUERY.to_le_bytes())?;
    stream.shutdown(Shutdown::Write)?;
    let mut reply = String::new();
    let _ = stream.take(64).read_to_string(&mut reply);
    Ok(status::Status::parse(&reply))
}

fn get_info(cfg: &ServerConfig) -> String {
    let o = &cfg.options;
    let enabled_tools: Vec<&str> = tool_specs()
        .into_iter()
        .filter(|s| tool_available(s, o))
        .map(|s| s.name)
        .collect();
    pretty(&json!({
        "name": "rakione",
        "version": env!("CARGO_PKG_VERSION"),
        "enabled": o.enabled,
        "read_only": o.read_only,
        "groups": {
            "execute": o.tools_execute,
            "scripts": o.tools_scripts,
            "logs": o.tools_logs,
            "workspace": o.tools_workspace,
            "info": o.tools_info,
        },
        "tools": enabled_tools,
        "socket": cfg.sock,
        "log": cfg.log,
        "scripts_folder": cfg.scripts_root.display().to_string(),
        "workspace": cfg.workspace_root.display().to_string(),
    }))
}

const LUAU_FUNCTIONS: &[(&str, &[&str])] = &[
    (
        "environment",
        &[
            "getgenv", "getrenv", "getfenv", "setfenv", "getsenv", "getserscript", "_G", "shared",
            "clonefunction", "newcclosure", "checkcaller", "compareinstances",
        ],
    ),
    (
        "closures",
        &[
            "hookfunction", "replaceclosure", "hookfunc", "restorefunction", "restorefunc",
            "isfunctionhooked", "ishooked", "iscclosure", "islclosure", "isexecutorclosure",
            "checkclosure", "isourclosure", "getfunctionhash", "clonefunction", "newcclosure",
        ],
    ),
    (
        "debug",
        &[
            "getconstants", "getconstant", "setconstant", "getupvalues", "getupvalue", "setupvalue",
            "getprotos", "getproto", "getstack", "setstack", "getinfo", "getgc", "filtergc",
            "getreg", "getrawmetatable", "setrawmetatable", "setreadonly", "isreadonly",
            "makereadonly", "hookmetamethod", "getnamecallmethod", "setnamecallmethod",
        ],
    ),
    (
        "filesystem",
        &[
            "readfile", "writefile", "appendfile", "isfile", "isfolder", "makefolder", "delfolder",
            "delfile", "loadfile", "listfiles", "getcustomasset", "loadstring",
        ],
    ),
    (
        "http",
        &["request", "http_request", "game:HttpGet", "game:HttpGetAsync", "game:HttpPost", "WebSocket.connect"],
    ),
    (
        "crypt",
        &[
            "base64encode", "base64decode", "base64_encode", "base64_decode", "lz4compress",
            "lz4decompress", "crypt.base64encode", "crypt.base64decode", "crypt.hash",
            "crypt.hmac", "crypt.encrypt", "crypt.decrypt", "crypt.generatekey",
            "crypt.generatebytes", "crypt.random", "crypt.lz4compress", "crypt.lz4decompress",
        ],
    ),
    (
        "signals",
        &[
            "firesignal", "replicatesignal", "getconnections", "getsignalarguments",
            "getsignalargumentsinfo", "getsignalwhitelist", "cansignalreplicate",
            "getrendersteppedlist", "getcallbackvalue", "getcallbackmember", "fireclickdetector",
            "firetouchinterest", "fireproximityprompt",
        ],
    ),
    (
        "scripts",
        &[
            "getscriptclosure", "getscriptfunction", "getscriptbytecode", "getscripthash",
            "dumpstring", "decompile", "getrunningscripts", "getloadedmodules", "getscripts",
            "getcallingscript", "getscriptfromthread",
        ],
    ),
    (
        "instances",
        &[
            "getinstances", "getnilinstances", "gethui", "get_hidden_gui", "cloneref",
            "clonereference", "gethiddenproperty", "sethiddenproperty", "isscriptable",
            "setscriptable", "getproperties", "getproperty", "setproperty", "getcustomasset",
        ],
    ),
    (
        "console",
        &[
            "rconsoleprint", "rconsoleinfo", "rconsolewarn", "rconsoleerr", "rconsoleclear",
            "rconsolename", "rconsoleinput", "rconsoleshow", "rconsolehide",
        ],
    ),
    (
        "input",
        &[
            "mouse1click", "mouse1press", "mouse1release", "mouse2click", "mouse2press",
            "mouse2release", "mousemoverel", "mousemoveabs", "mousescroll", "keypress",
            "keyrelease", "keyclick", "keytap", "isrbxactive", "iswindowactive", "isgameactive",
        ],
    ),
    (
        "identity",
        &[
            "identifyexecutor", "getexecutorname", "gethwid", "getthreadidentity", "getidentity",
            "getthreadcontext", "setthreadidentity", "setidentity", "setthreadcontext",
            "checkcaller", "getclipboard", "setclipboard", "toclipboard", "setrbxclipboard",
            "executecode", "queueonteleport", "clearteleportqueue", "teleporting", "messagebox",
        ],
    ),
    (
        "misc",
        &["Drawing.new", "getsignalarguments", "getrendersteppedlist", "getconnections", "setclipboard"],
    ),
];

fn list_luau_functions(args: &Value) -> String {
    let group = args.get("group").and_then(Value::as_str).map(|s| s.to_lowercase());
    let query = args.get("query").and_then(Value::as_str).map(|s| s.to_lowercase());
    let mut out = serde_json::Map::new();
    for (name, fns) in LUAU_FUNCTIONS {
        if let Some(g) = &group
            && name != g
        {
            continue;
        }
        let list: Vec<&str> = fns
            .iter()
            .copied()
            .filter(|f| query.as_ref().is_none_or(|q| f.to_lowercase().contains(q)))
            .collect();
        if !list.is_empty() {
            out.insert((*name).into(), json!(list));
        }
    }
    pretty(&Value::Object(out))
}

fn workspace_rel(args: &Value, required: bool) -> Result<String, String> {
    match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Ok(p.trim().to_string()),
        _ if required => Err("missing string argument: path".into()),
        _ => Ok(String::new()),
    }
}

fn list_workspace(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, false)?;
    let dir = if rel.is_empty() {
        cfg.workspace_root.clone()
    } else {
        workspace::resolve_in(&cfg.workspace_root, &rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?
    };
    if !dir.is_dir() {
        return Err(format!("not a folder: {rel}"));
    }
    let recursive = args.get("recursive").and_then(Value::as_bool).unwrap_or(false);
    let limit = arg_limit(args, 200, 2000) as usize;
    let mut rows = Vec::new();
    let mut truncated = false;
    walk_workspace(&dir, &cfg.workspace_root, recursive, limit, &mut rows, &mut truncated);
    Ok(pretty(&json!({
        "root": cfg.workspace_root.display().to_string(),
        "path": rel,
        "entries": rows,
        "truncated": truncated,
    })))
}

fn walk_workspace(dir: &Path, root: &Path, recursive: bool, limit: usize, rows: &mut Vec<Value>, truncated: &mut bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for ent in entries {
        if rows.len() >= limit {
            *truncated = true;
            return;
        }
        let path = ent.path();
        let Ok(ft) = ent.file_type() else { continue };
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        let is_dir = ft.is_dir();
        rows.push(json!({
            "path": rel,
            "is_dir": is_dir,
            "size": if is_dir { 0 } else { ent.metadata().map(|m| m.len()).unwrap_or(0) },
        }));
        if recursive && is_dir {
            walk_workspace(&path, root, recursive, limit, rows, truncated);
            if *truncated {
                return;
            }
        }
    }
}

fn read_workspace_file(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, true)?;
    let path = workspace::resolve_in(&cfg.workspace_root, &rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?;
    let md = std::fs::metadata(&path).map_err(|e| format!("could not read {rel}: {e}"))?;
    if !md.is_file() {
        return Err(format!("not a file: {rel}"));
    }
    if md.len() > MAX_WORKSPACE_READ_BYTES {
        return Err(format!("{rel} is larger than {MAX_WORKSPACE_READ_BYTES} bytes"));
    }
    let data = std::fs::read(&path).map_err(|e| format!("could not read {rel}: {e}"))?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn write_workspace_file(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, true)?;
    let content = args["content"].as_str().ok_or("missing string argument: content")?;
    let append = args.get("append").and_then(Value::as_bool).unwrap_or(false);
    let path = workspace::write_path_in(&cfg.workspace_root, &rel)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not create folder: {e}"))?;
    }
    if append {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("could not open {rel}: {e}"))?;
        f.write_all(content.as_bytes()).map_err(|e| format!("could not write {rel}: {e}"))?;
    } else {
        std::fs::write(&path, content).map_err(|e| format!("could not write {rel}: {e}"))?;
    }
    Ok(format!("Wrote {} bytes to workspace file {rel}.", content.len()))
}

fn delete_workspace_file(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, true)?;
    let path = workspace::resolve_in(&cfg.workspace_root, &rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?;
    if !path.is_file() {
        return Err(format!("not a workspace file: {rel}"));
    }
    std::fs::remove_file(&path).map_err(|e| format!("could not delete {rel}: {e}"))?;
    Ok(format!("Deleted workspace file {rel}."))
}

fn make_workspace_folder(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, true)?;
    let path = workspace::resolve_in(&cfg.workspace_root, &rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?;
    std::fs::create_dir_all(&path).map_err(|e| format!("could not create folder {rel}: {e}"))?;
    Ok(format!("Created workspace folder {rel}."))
}

fn delete_workspace_folder(cfg: &ServerConfig, args: &Value) -> Result<String, String> {
    let rel = workspace_rel(args, true)?;
    let path = workspace::resolve_in(&cfg.workspace_root, &rel).ok_or_else(|| format!("invalid workspace path '{rel}'"))?;
    if path == cfg.workspace_root {
        return Err("refusing to delete the workspace root".into());
    }
    if !path.is_dir() {
        return Err(format!("not a workspace folder: {rel}"));
    }
    std::fs::remove_dir_all(&path).map_err(|e| format!("could not delete folder {rel}: {e}"))?;
    Ok(format!("Deleted workspace folder {rel}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> ServerConfig {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("rakione-mcp-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("scripts")).unwrap();
        std::fs::create_dir_all(base.join("workspace")).unwrap();
        ServerConfig {
            options: McpOptions { enabled: true, ..McpOptions::default() },
            sock: base.join("missing.sock").display().to_string(),
            log: base.join("test.log").display().to_string(),
            scripts_root: base.join("scripts"),
            workspace_root: base.join("workspace"),
        }
    }

    #[test]
    fn initialize_and_notifications() {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2024-11-05" } });
        assert_eq!(handle(&msg).unwrap()["result"]["protocolVersion"], "2024-11-05");
        assert!(handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn unknown_method_and_tool() {
        let cfg = test_config();
        let msg = json!({ "jsonrpc": "2.0", "id": 2, "method": "nope" });
        assert_eq!(handle_with(&msg, &cfg).unwrap()["error"]["code"], -32601);
        let msg = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "nope" } });
        assert_eq!(handle_with(&msg, &cfg).unwrap()["error"]["code"], -32602);
    }

    #[test]
    fn tools_are_filtered_by_settings() {
        let mut opts = McpOptions { enabled: true, ..McpOptions::default() };
        let all = tools(&opts);
        let names: Vec<&str> = all.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"execute_script"));
        assert!(names.contains(&"write_workspace_file"));
        assert!(names.len() >= 18);

        opts.read_only = true;
        let read_only: Vec<String> = tools(&opts)
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert!(!read_only.iter().any(|n| n == "execute_script"));
        assert!(!read_only.iter().any(|n| n == "write_script"));
        assert!(read_only.iter().any(|n| n == "read_script"));
        assert!(read_only.iter().any(|n| n == "connection_status"));

        opts.enabled = false;
        assert_eq!(tools(&opts).as_array().unwrap().len(), 0);

        let msg = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "execute_script", "arguments": { "script": "print(1)" } } });
        let mut off = test_config();
        off.options.enabled = false;
        assert_eq!(handle_with(&msg, &off).unwrap()["error"]["code"], -32602);
    }

    #[test]
    fn tail_returns_last_lines() {
        let path = std::env::temp_dir().join(format!("rakione-mcp-tail-{}", std::process::id()));
        std::fs::write(&path, "a\nb\nc\n").unwrap();
        assert_eq!(tail_lines(path.to_str().unwrap(), 2).unwrap().join("\n"), "b\nc");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn script_tools_roundtrip_and_stay_in_folder() {
        let cfg = test_config();
        let written = write_script(&cfg, &json!({ "path": "sub/hello", "content": "print('hi')\n" })).unwrap();
        assert!(written.contains("sub/hello.luau"));
        assert_eq!(read_script(&cfg, &json!({ "path": "sub/hello.luau" })).unwrap(), "print('hi')\n");
        let listed: Value = serde_json::from_str(&list_scripts(&cfg, &json!({ "query": "hello" })).unwrap()).unwrap();
        assert_eq!(listed["files"][0]["path"], "sub/hello.luau");
        let found: Value = serde_json::from_str(&search_scripts(&cfg, &json!({ "query": "print" })).unwrap()).unwrap();
        assert_eq!(found["matches"][0]["line"], 1);
        assert!(read_script(&cfg, &json!({ "path": "../escape.luau" })).is_err());
        assert!(write_script(&cfg, &json!({ "path": "/tmp/x", "content": "x" })).is_err());
        delete_script(&cfg, &json!({ "path": "sub/hello.luau" })).unwrap();
        assert!(read_script(&cfg, &json!({ "path": "sub/hello.luau" })).is_err());
        let _ = std::fs::remove_dir_all(cfg.scripts_root.parent().unwrap());
    }

    #[test]
    fn workspace_tools_roundtrip_and_guard_escapes() {
        let cfg = test_config();
        make_workspace_folder(&cfg, &json!({ "path": "folder" })).unwrap();
        write_workspace_file(&cfg, &json!({ "path": "folder/a.txt", "content": "one" })).unwrap();
        write_workspace_file(&cfg, &json!({ "path": "folder/a.txt", "content": "two", "append": true })).unwrap();
        assert_eq!(read_workspace_file(&cfg, &json!({ "path": "folder/a.txt" })).unwrap(), "onetwo");
        let listed: Value = serde_json::from_str(
            &list_workspace(&cfg, &json!({ "path": "folder", "recursive": true })).unwrap(),
        )
        .unwrap();
        assert_eq!(listed["entries"][0]["path"], "folder/a.txt");
        assert!(write_workspace_file(&cfg, &json!({ "path": "../x", "content": "x" })).is_err());
        assert!(write_workspace_file(&cfg, &json!({ "path": "run.sh", "content": "x" })).is_err());
        assert!(delete_workspace_folder(&cfg, &json!({ "path": "" })).is_err());
        delete_workspace_file(&cfg, &json!({ "path": "folder/a.txt" })).unwrap();
        delete_workspace_folder(&cfg, &json!({ "path": "folder" })).unwrap();
        let _ = std::fs::remove_dir_all(cfg.workspace_root.parent().unwrap());
    }

    #[test]
    fn log_filters_and_read_between() {
        let cfg = test_config();
        std::fs::write(&cfg.log, "alpha\nbeta\nalpha two\n").unwrap();
        assert_eq!(read_log(&cfg.log, &json!({ "lines": 2 })).unwrap(), "beta\nalpha two");
        assert_eq!(read_log(&cfg.log, &json!({ "lines": 10, "contains": "ALPHA" })).unwrap(), "alpha\nalpha two");
        assert_eq!(read_between(&cfg.log, 6).unwrap(), "beta\nalpha two\n");
        let _ = std::fs::remove_dir_all(cfg.scripts_root.parent().unwrap());
    }

    #[test]
    fn connection_status_reports_missing_socket() {
        let cfg = test_config();
        assert!(connection_status(&cfg.sock).starts_with("missing:"));
        assert!(get_info(&cfg).contains("\"enabled\": true"));
        let funcs: Value = serde_json::from_str(&list_luau_functions(&json!({ "group": "crypt", "query": "base64" }))).unwrap();
        assert!(funcs["crypt"].as_array().unwrap().len() >= 2);
    }
}
