// SPDX-License-Identifier: AGPL-3.0-or-later
use serde_json::{Value, json};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "1403430126364135516";
const LARGE_IMAGE: &str = "logo";
const RETRY_INTERVAL: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(500);
const STATUS_INTERVAL: Duration = Duration::from_secs(15);

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Presence {
    details: String,
    state: String,
    small_text: String,
}

impl Presence {
    fn idle() -> Self {
        Self {
            details: "Idle".into(),
            state: format!("Waiting for Roblox • v{}", env!("CARGO_PKG_VERSION")),
            small_text: "Not injected".into(),
        }
    }

    fn injected() -> Self {
        Self {
            details: "In Roblox".into(),
            state: format!("Injected • v{}", env!("CARGO_PKG_VERSION")),
            small_text: "Connected".into(),
        }
    }
}

pub fn start(enabled: Arc<AtomicBool>) {
    let start_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    std::thread::Builder::new()
        .name("rakione-discord-rpc".into())
        .spawn(move || run(start_ts, enabled))
        .ok();
}

fn run(start_ts: u64, enabled: Arc<AtomicBool>) {
    let pid = std::process::id();
    let nonce = format!("rk-{pid}");
    loop {
        if !enabled.load(Ordering::Relaxed) {
            std::thread::sleep(POLL_INTERVAL);
            continue;
        }
        let Some(mut stream) = connect() else {
            std::thread::sleep(RETRY_INTERVAL);
            continue;
        };
        let _ = stream.set_read_timeout(Some(POLL_INTERVAL));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

        let handshake = json!({ "v": 1, "client_id": CLIENT_ID });
        if send_frame(&mut stream, OP_HANDSHAKE, &handshake.to_string()).is_err() {
            std::thread::sleep(RETRY_INTERVAL);
            continue;
        }
        if read_frame(&mut stream).is_err() {
            std::thread::sleep(RETRY_INTERVAL);
            continue;
        }

        let mut last_sent: Option<Presence> = None;
        let mut last_probe = std::time::Instant::now() - STATUS_INTERVAL;
        while enabled.load(Ordering::Relaxed) {
            if last_probe.elapsed() >= STATUS_INTERVAL {
                last_probe = std::time::Instant::now();
                let current = fetch_presence();
                if last_sent.as_ref() != Some(&current) {
                    let activity = json!({
                        "cmd": "SET_ACTIVITY",
                        "args": {
                            "pid": pid,
                            "activity": {
                                "details": current.details,
                                "state": current.state,
                                "timestamps": { "start": start_ts },
                                "assets": {
                                    "large_image": LARGE_IMAGE,
                                    "large_text": format!("Rakione Executor v{}", env!("CARGO_PKG_VERSION")),
                                },
                            },
                        },
                        "nonce": nonce,
                    });
                    if send_frame(&mut stream, OP_FRAME, &activity.to_string()).is_err() {
                        break;
                    }
                    last_sent = Some(current);
                }
            }
            match read_frame(&mut stream) {
                Ok(_) => {}
                Err(ref e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::TimedOut => {}
                Err(_) => break,
            }
        }
        if !enabled.load(Ordering::Relaxed) {
            let clear = json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": pid },
                "nonce": nonce,
            });
            let _ = send_frame(&mut stream, OP_FRAME, &clear.to_string());
        } else {
            std::thread::sleep(RETRY_INTERVAL);
        }
    }
}

fn fetch_presence() -> Presence {
    let sock = rakione::core::ipc::sockpath::from_env();
    if !Path::new(&sock).exists() {
        return Presence::idle();
    }
    if UnixStream::connect(&sock).is_err() {
        return Presence::idle();
    }
    let Some(log_path) = std::env::var("RAKIONE_LOG")
        .ok()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(rakione::core::logging::logpath::latest_in_env_dir)
    else {
        return Presence::injected();
    };
    probe_game(&sock, &log_path).unwrap_or_else(Presence::injected)
}

fn probe_game(sock: &str, log_path: &Path) -> Option<Presence> {
    let tag = format!("RKRPC_{}", std::process::id());
    let done = format!("[{tag}:DONE]");
    let out = format!("[{tag}:OUT]");
    let script = format!(
        "task.spawn(function()\n\
         local ok, res = pcall(function()\n\
           local p = game:GetService('Players')\n\
           local ms = game:GetService('MarketplaceService')\n\
           local name = 'Roblox Game'\n\
           if game.PlaceId and game.PlaceId > 0 then\n\
             local okN, info = pcall(function() return ms:GetProductInfo(game.PlaceId) end)\n\
             if okN and info and info.Name then name = tostring(info.Name) end\n\
           end\n\
           local hs = game:GetService('HttpService')\n\
           return hs:JSONEncode({{ name = name, players = #p:GetPlayers(), maxPlayers = p.MaxPlayers, placeId = game.PlaceId }})\n\
         end)\n\
         if ok and res then print('{out} ' .. tostring(res)) print('{done}') end\n\
         end)\n"
    );

    let before = std::fs::metadata(log_path).map(|m| m.len()).unwrap_or(0);
    let mut stream = UnixStream::connect(sock).ok()?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream.write_all(&(script.len() as u32).to_le_bytes()).ok()?;
    stream.write_all(script.as_bytes()).ok()?;

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(120));
        let mut f = std::fs::File::open(log_path).ok()?;
        let len = f.metadata().ok()?.len();
        if len <= before {
            continue;
        }
        f.seek(SeekFrom::Start(before)).ok()?;
        let mut buf = Vec::new();
        f.take(64 * 1024).read_to_end(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf);
        if !text.contains(&done) {
            continue;
        }
        for line in text.lines() {
            if let Some(pos) = line.find(&out) {
                let raw = line[pos + out.len()..].trim();
                let v: Value = serde_json::from_str(raw).ok()?;
                let name = v["name"].as_str().unwrap_or("Roblox Game");
                let players = v["players"].as_u64().unwrap_or(0);
                let max = v["maxPlayers"].as_u64().unwrap_or(0);
                let state = if max > 0 {
                    format!("{players}/{max} players • v{}", env!("CARGO_PKG_VERSION"))
                } else {
                    format!("In game • v{}", env!("CARGO_PKG_VERSION"))
                };
                return Some(Presence {
                    details: name.to_string(),
                    state,
                    small_text: "Connected".into(),
                });
            }
        }
        break;
    }
    None
}

fn connect() -> Option<UnixStream> {
    for base in socket_dirs() {
        for i in 0..10 {
            let path = base.join(format!("discord-ipc-{i}"));
            if path.exists()
                && let Ok(stream) = UnixStream::connect(&path)
            {
                return Some(stream);
            }
        }
    }
    None
}

fn socket_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(val) = std::env::var(var)
            && !val.is_empty()
        {
            let p = PathBuf::from(val);
            dirs.push(p.clone());
            dirs.push(p.join("app/com.discordapp.Discord"));
            dirs.push(p.join("snap.discord"));
        }
    }
    dirs.push(PathBuf::from("/tmp"));
    dirs
}

fn send_frame(stream: &mut UnixStream, opcode: u32, payload: &str) -> io::Result<()> {
    let bytes = payload.as_bytes();
    let mut header = [0u8; 8];
    header[..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(bytes)?;
    stream.flush()
}

fn read_frame(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut header = [0u8; 8];
    stream.read_exact(&mut header)?;
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}
