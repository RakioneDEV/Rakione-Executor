<div align="center">
  <img src="assets/logo.png" alt="Rakione logo" width="128">

# Rakione

**A Luau script executor for Roblox on Linux. Alpha.**

[![license](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue)](LICENSE)
</div>

> [!WARNING]
> Rakione is currently **detected** and the cause is not known yet. I heavily recommend using an ALT
> account, never your main. Running an executor breaks Roblox's Terms of Use and can
> get the account banned. Use it at your own risk.

## Contents

- [What it is](#what-it-is)
- [Features](#features)
- [Install](#install)
- [Using it](#use)
- [Update and uninstall](#update-and-uninstall)
- [Troubleshooting](#troubleshooting)
- [Spoofer](#spoofer)
- [Functions](#functions)
- [MCP server](#mcp-server)
- [How it works](#how-it-works)
- [Security, privacy and releases](#security-privacy-and-releases)
- [Building](#building)
- [Repository layout](#repository-layout)
- [Who made it, and AI usage](#who-made-it-and-ai-usage)
- [Credits](#credits)
- [License](#license)

## What it is

Rakione runs your Luau scripts inside the Android `x86_64` Roblox client on Linux.
It is a native library (`librakione.so`, written in Rust) loaded by our fork of
[Nightcap](https://github.com/RakioneDEV/Rakione-Nightcap), plus a desktop app to write and
run scripts, an installer command, and an MCP server.

It currently targets Roblox **2.750.2046**. On any other build it hooks nothing and
says so.

## Features

**App**

- Script editor with tabs, syntax highlighting, completion, find, command palette
- Script library, and search on [ScriptBlox](https://scriptblox.com) and [rscripts](https://rscripts.net)
- Console with timestamps and follow mode; run results and script replies
- Stop button for running scripts
- One-click **Launch Nightcap**, automatic updates, Discord Rich Presence (can be turned off)
- MCP client setup from Settings

**Executor**

- Closures, hooks, metatables, the `debug` library, garbage collector access
- Instances, signals, hidden properties, script introspection, local decompiler
- Sandboxed filesystem, HTTP, WebSocket, crypto, LZ4
- Drawing API, input simulation, rconsole, dialogs
- Actors and communication channels, `saveinstance`, `raknet`, FFlags
- Spoofer with optional HTTP proxy
- Blocks script HTTP requests to Roblox web hosts, so scripts cannot act on your account through them

Compatibility was developed against the sUNC, debUNC & Myriad test suites.

## Install

You need 64-bit x86 Linux with glibc 2.39 or newer (Ubuntu 24.04, Debian 13,
Fedora 40, or any later or rolling distribution), OpenGL ES 3, and about 1.5 GB of
free space. No root:

```sh
curl -fsSL https://rakione.ryvione.dev/download/install.sh | sh
```

This installs Rakione and its own Nightcap in `~/.local/share/Rakione`, a launcher
entry, and the `rakione` command in `~/.local/bin`. A Nightcap you already have is
not changed. Both share the same Roblox and login, and only one can run at a time.

On Ubuntu, setup asks for your password once. It adds a rule in `/etc/apparmor.d` that
lets the window for Roblox profiles and the server list open. Uninstall removes it.

## Use

1. Open **Rakione** from your app launcher and click **Launch Nightcap**. The first
   launch downloads Roblox if you have none. To start both together, turn on
   Settings > General > Launch Nightcap with Rakione.
2. Log in with your throwaway account and join a game.
3. When Rakione says it is connected, write a script and click **Execute**.

Roblox started any other way, for example from your own Nightcap, runs without
Rakione.

`decompile` runs on your PC, nothing is uploaded. Turn it off under Settings >
General.

## Update and uninstall

Rakione looks for a new version each time you open it and installs it in the
background. A running game is not touched, and the new version is used after you
restart Rakione. The request says only which Rakione version you have. Turn it off
under Settings > General > Automatic updates. You can also update by hand:

```sh
rakione update      # keeps the old version if anything goes wrong
rakione uninstall   # asks before deleting scripts, workspace and settings
```

If your shell does not find `rakione`, use `~/.local/bin/rakione`.

## Troubleshooting

| Problem | What to do |
|---|---|
| "Unsupported Roblox version" | Roblox was updated. Rakione turns itself off until it supports the new version: run `rakione update`, or wait for a release. |
| "Running without Rakione" | Close Nightcap, then launch it from Rakione. |
| "Nightcap stopped with an error" | Open the console in Rakione; it shows the last output. |
| Drawings do not show | They need OpenGL, which the Launch button selects. |
| A script says "HWID header contains invalid data" or `INVALID_EXECUTOR` | Luarmor does not support Rakione yet. Until it does, keep Settings > Advanced > Luarmor workaround on (the default). |
| Anything else | Look at the newest file in `~/.local/share/Rakione/logs`. It can contain script output and addresses your scripts opened (without the part after `?`, where keys usually are), so read it before you share it. |

## Spoofer

Settings > Advanced > Spoofer lets scripts see other values than your real ones.
Each value has its own toggle: HWID, IP, UserId and game id.

| Value | What scripts and servers get |
| --- | --- |
| HWID | A random fingerprint, from `gethwid()` and the request header |
| Game id | A random UUID in `Roblox-Game-Id` and `Roblox-Session-Id` |
| UserId | A saved fake `LocalPlayer.UserId`, on your client only. The server still sees your account |
| IP | Without a proxy, only claimed headers (`X-Forwarded-For`, `X-Real-IP`, `Client-IP`): your real IP still reaches the server. With an `http://` or `socks5://` proxy, Rakione's HTTP goes through it and fails instead of going direct |

The values are kept in `spoof.conf` next to `settings.conf` (mode 0600), so key
systems bound to them keep working. **Rotate spoof** makes new ones. The proxy
covers only Rakione's HTTP, not Roblox game traffic.

## Functions

Common aliases are provided too. How complete each function is can differ; the test suites above are the best check.

**Environment**

`getgenv` `getrenv` `getfenv` `setfenv` `getsenv` `getmenv` `getmoduleenvironment` `gettenv` `getthreadenvironment` `get_original_env` `_G` `shared`

**Closures**

`newcclosure` `newlclosure` `clonefunction` `hookfunction` `replaceclosure` `restorefunction` `isfunctionhooked` `iscclosure` `islclosure` `isexecutorclosure` `checkclosure` `isourclosure` `isnewcclosure` `checkcaller` `getfunctionhash` `hookproto` `isprotohooked` `trampoline_call` `dofile` `loadstring`

**Metatables**

`getrawmetatable` `setrawmetatable` `hookmetamethod` `getnamecallmethod` `setnamecallmethod` `setreadonly` `makereadonly` `makewriteable` `isreadonly`

**Debug and GC**

`debug.getconstant(s)` `debug.setconstant` `debug.getupvalue(s)` `debug.setupvalue` `debug.getproto(s)` `debug.getstack` `debug.setstack` `debug.getinfo` `getgc` `filtergc` `getreg`

**Scripts**

`getscripts` `getrunningscripts` `getloadedmodules` `getcallingscript` `getscriptfromthread` `getscriptthread` `getscriptclosure` `getscriptbytecode` `getscripthash` `getfunctionbytecode` `dumpstring` `decompile`

**Instances**

`getinstances` `getnilinstances` `gethui` `cloneref` `compareinstances` `cache.invalidate` `cache.iscached` `cache.replace` `gethiddenproperty` `sethiddenproperty` `isscriptable` `setscriptable` `getproperties` `is_network_owner` `iscorescript` `saveinstance`

**Signals**

`firesignal` `replicatesignal` `cansignalreplicate` `getconnections` `hooksignal` `restoresignal` `issignalhooked` `getsignalarguments` `getsignalargumentsinfo` `getsignalwhitelist` `getcallbackvalue` `getcallbackmember` `getrendersteppedlist` `fireclickdetector` `firetouchinterest` `fireproximityprompt`

**Actors**

`getactors` `getactorthreads` `run_on_actor` `run_on_thread` `getactorfromthread` `isparallel` `checkparallel` `create_comm_channel` `get_comm_channel`

**Filesystem**

`readfile` `writefile` `appendfile` `loadfile` `listfiles` `isfile` `isfolder` `makefolder` `delfile` `delfolder` `movefile` `renamefile` `getcustomasset` `writecustomasset` `DirectoryWatcher`

**Network**

`request` `http_request` `game:HttpGet` `game:HttpPost` `WebSocket.connect` `raknet`

**Crypto**

`base64encode` `base64decode` `lz4compress` `lz4decompress` `crypt.encrypt` `crypt.decrypt` `crypt.hash` `crypt.hmac` `crypt.random` `crypt.generatekey` `crypt.generatebytes`

**Drawing**

`Drawing.new` `Drawing.Fonts` `cleardrawcache` `isrenderobj` `getrenderproperty`

**Input**

`mouse1click` `mouse1press` `mouse1release` `mouse2click` `mouse2press` `mouse2release` `mousemoverel` `mousemoveabs` `mousescroll` `keypress` `keyrelease` `keyclick` `keytap` `isrbxactive`

**Console and dialogs**

`rconsoleprint` `rconsoleinfo` `rconsolewarn` `rconsoleerr` `rconsoleclear` `rconsoleinput` `rconsolename` `rconsoleshow` `rconsolehide` `messagebox` `openfiledialog` `openfilesdialog` `openfolderdialog` `savefiledialog`

**Identity and misc**

`identifyexecutor` `getexecutorname` `gethwid` `getthreadidentity` `setthreadidentity` `setclipboard` `getclipboard` `queue_on_teleport` `clearteleportqueue` `getfflag` `setfpscap` `getfpscap` `Regex` `Signal`

## MCP server

`rakione-mcp` (installed with Rakione) lets MCP clients use the
executor over stdio. It reads the UI's `settings.conf`, so it uses the socket,
log and scripts paths from Settings > Paths, and it honours `RAKIONE_SOCK`,
`RAKIONE_LOG` and `RAKIONE_WORKSPACE` as overrides.

Tools:

- **Execute**: `execute_script`, `execute_file`
- **Script library**: `list_scripts`, `read_script`, `write_script`, `delete_script`, `search_scripts`
- **Game**: `get_game_info`, `list_players`, `get_workspace_tree`, `find_instances`, `get_instance_properties`, `decompile_script`, `get_loaded_modules`, `get_running_scripts`, `fire_remote`, `spy_remotes`
- **Logs**: `read_log`, `list_logs`
- **Workspace files**: `list_workspace`, `read_workspace_file`, `write_workspace_file`, `delete_workspace_file`, `make_workspace_folder`, `delete_workspace_folder`
- **Status and API**: `connection_status`, `get_info`, `list_luau_functions`

Settings > MCP can disable the server, turn on read-only mode (which hides
execute and every write/delete tool), toggle each tool group, choose the server
binary path, and detect installed clients (Claude Code, Codex, Antigravity,
OpenCode, Cursor, Windsurf, Gemini CLI and VS Code) to connect or disconnect
Rakione by updating their config in place. The path can also be registered
manually, for example:

```sh
chmod +x /path/to/rakione-mcp
claude mcp add rakione -- /path/to/rakione-mcp
```

There is no authentication or confirmation step: any client you register it with
can run scripts in the game. Read-only mode and disabling tool groups limit what
clients can do through this server.

## How it works

1. The app (or you) starts Nightcap with `RAKIONE_LOAD` set to the path of
   `librakione.so`. Without that variable the fork is a normal Nightcap.
2. Once `libroblox.so` is mapped, Nightcap calls `rakione_init(handle, base)`.
3. A worker thread compares Roblox's build ID with `ROBLOX_BUILD_ID`
   (`src/core/roblox/sigs.rs`). On a mismatch it stops there.
4. It finds engine functions by byte signature, hooks `lua_resume` to get onto
   the engine's Lua threads, and installs the executor functions.
5. The app and the MCP server send scripts over a Unix socket
   (`$XDG_RUNTIME_DIR/rakione/rakione.sock`). Scripts are compiled in-process with
   the Luau compiler.

### Environment variables

| Variable | Default | Meaning |
| --- | --- | --- |
| `RAKIONE_LOAD` | unset | Full path of the library Nightcap loads |
| `RAKIONE_LIB`, `NIGHTCAP_DIR` | beside the app | Where the app finds the library and Nightcap |
| `RAKIONE_HTTPGET_HOOK` | `1` when launched from the app | Makes `game:HttpGet` work |
| `RAKIONE_STRICT` | on | `getfenv` and `loadstring` reject the same arguments as Roblox's. `0` turns it off |
| `RAKIONE_LOG` | `~/.local/share/Rakione/logs/` | Log file path |
| `RAKIONE_SOCK` | `$XDG_RUNTIME_DIR/rakione/rakione.sock` | Socket path |
| `RAKIONE_WORKSPACE` | `~/.rakione/workspace` | Folder for the filesystem functions |
| `RAKIONE_DECOMPILER` | beside the library | Decompiler program |

## Security, privacy and releases

- [AUDIT.md](AUDIT.md) lists every endpoint, file path, started program and system
  call found in the source, including what you might not expect: Discord Rich
  Presence, clipboard access by scripts, and an AppArmor rule on Ubuntu.
- HTTP requests made by scripts carry a hashed machine id unless the Spoofer is on.
- `decompile` runs on your PC.
- Releases are built twice in GitHub Actions and published only if both builds are
  identical. They are approved by the maintainer, signed with Ed25519 (public key:
  `src/bin/release.pub`) and attested:

```sh
gh attestation verify rakione-*-x86_64.tar.gz -R RakioneDEV/Rakione-Executor
```

## Building

The toolchain is pinned in `rust-toolchain.toml`. You need the GTK 3, X11, Wayland,
xkbcommon, OpenGL and ALSA development packages (the exact Ubuntu names are in
[`build-rakione.yml`](.github/workflows/build-rakione.yml)).

```sh
cargo build --release --features public --bins --lib
cargo test --release --lib --features public -- clean_tests:: ws:: ws_lua:: instance_cache:: drawing:: overlay_geom::
```

Tests that need a live game are not run by CI. `resig_check <libroblox.so>` reports
which signatures still match a Roblox build.

## Repository layout

| Path | Contents |
| --- | --- |
| `src/core/boot/` | Entry point, image discovery, signature resolution |
| `src/core/hooks/` | `lua_resume` hook, memory patching |
| `src/core/luau/` | Engine primitives, offsets, compiler |
| `src/core/exec/` | Running and stopping scripts, Luau preludes |
| `src/core/ui/` | Desktop app |
| `src/core/ipc/`, `src/core/mcp/` | Socket and MCP client setup |
| `src/core/roblox/` | Signatures and VM layout for one Roblox build |
| `src/functions/` | The functions scripts can call |
| `src/bin/` | `rakione` installer, `rakione-mcp`, `resig_check` |
| `packaging/` | Packaging, signing and audit scripts |

## Who made it, and AI usage

Rakione is made by **Ryvione** ([RakioneDEV](https://github.com/RakioneDEV)).

**AI was used in this project.** Anthropic's Claude models (Claude Sonnet 5.5, 5.6,
Claude Opus 5.5, 5.6 and Claude Fable 5.2) helped with writing code, reverse
engineering, debugging, review and documentation, including this README. Everything was tested in game. Report any bugs in our Discord Server.

## Credits

- [Nightcap](https://github.com/CoderDayton/nightcap) by CoderDayton (vii), Apache-2.0, the runtime Rakione loads into
- [Mocktail](https://github.com/komaruworld/mocktail) by komaruworld, which Nightcap is forked from
- [Luau](https://github.com/luau-lang/luau), the language and compiler
- [Tovek](https://github.com/Kiet1308/Tovek), the decompiler
- [egui](https://github.com/emilk/egui), the app's interface library
- [Inter](https://rsms.me/inter/), the font (OFL-1.1)
- The sUNC, debUNC & Myriad authors, for their test suites

Rakione is not affiliated with Roblox Corporation.

## License

Copyright (C) 2025-2026 RakioneDEV.

[GNU AGPL-3.0-or-later](LICENSE). If you distribute Rakione or work based on it, or
let users interact with a modified version over a network, you must offer them the
source under the same license. An additional attribution term is in
[NOTICE](NOTICE): credit **"Based on Rakione
(https://github.com/RakioneDEV/Rakione-Executor)"**. Bundled third-party software
keeps its own license.
