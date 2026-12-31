// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::VecDeque;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::Mutex;

use crate::core::logging::{log_script, tell};
use crate::core::logging::logpath::{CONSOLE_CLEAR, CONSOLE_TAG};
use crate::core::luau::stack::{lua_arg_string, lua_push_bool};
use crate::core::luau::thunk::lua_raise;

unsafe fn write(l: usize, name: &str, level: &str) -> i32 {
    let Some(text) = lua_arg_string(l, 0) else {
        return lua_raise(l, &format!("{name}: string expected"));
    };
    for line in text.trim_end_matches('\n').split('\n') {
        log_script(&format!("{CONSOLE_TAG}{level}{line}"));
        console().add(format!("{level}{line}"));
    }
    0
}

pub(crate) extern "C" fn rk_rconsoleprint(l: usize) -> i32 {
    unsafe { write(l, "rconsoleprint", "") }
}

pub(crate) extern "C" fn rk_rconsoleinfo(l: usize) -> i32 {
    unsafe { write(l, "rconsoleinfo", "Info: ") }
}

pub(crate) extern "C" fn rk_rconsolewarn(l: usize) -> i32 {
    unsafe { write(l, "rconsolewarn", "Warning: ") }
}

pub(crate) extern "C" fn rk_rconsoleerr(l: usize) -> i32 {
    unsafe { write(l, "rconsoleerr", "Error: ") }
}

pub(crate) extern "C" fn rk_rconsolename(l: usize) -> i32 {
    let Some(title) = (unsafe { lua_arg_string(l, 0) }) else {
        return unsafe { lua_raise(l, "rconsolesettitle: string expected") };
    };
    let mut console = console();
    console.title = title;
    if console.window.is_some() {
        console.open();
    }
    0
}

pub(crate) extern "C" fn rk_rconsoleclear(_l: usize) -> i32 {
    log_script(CONSOLE_CLEAR);
    let mut console = console();
    console.lines.clear();
    if console.window.is_some() {
        console.open();
    }
    0
}

pub(crate) extern "C" fn rk_rconsoleshow(_l: usize) -> i32 {
    let mut console = console();
    if !console.is_open() {
        console.open();
    }
    0
}

pub(crate) extern "C" fn rk_rconsolehide(_l: usize) -> i32 {
    console().close();
    0
}

pub(crate) extern "C" fn rk_rconsolehidden(l: usize) -> i32 {
    let hidden = !console().is_open();
    unsafe { lua_push_bool(l, hidden) };
    1
}

const KEPT_LINES: usize = 1000;

struct Window {
    child: Child,
    lines: Sender<String>,
}

struct Console {
    title: String,
    lines: VecDeque<String>,
    window: Option<Window>,
}

impl Console {
    fn add(&mut self, line: String) {
        if let Some(window) = &self.window {
            let _ = window.lines.send(line.clone());
        }
        if self.lines.len() == KEPT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    fn is_open(&mut self) -> bool {
        self.window.as_mut().is_some_and(|w| matches!(w.child.try_wait(), Ok(None)))
    }

    fn open(&mut self) {
        self.close();
        let title = if self.title.is_empty() { "Rakione console" } else { &self.title };
        let spawned = Command::new("zenity")
            .args(["--text-info", "--auto-scroll", "--width=720", "--height=420"])
            .arg(format!("--title={title}"))
            .env_remove("LD_PRELOAD")
            .env_remove("LD_LIBRARY_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => return tell(&format!("rconsole: no window, zenity could not start: {e}")),
        };
        let Some(mut input) = child.stdin.take() else { return };
        let (lines, received) = std::sync::mpsc::channel::<String>();
        for line in &self.lines {
            let _ = lines.send(line.clone());
        }
        std::thread::spawn(move || {
            for line in received {
                if writeln!(input, "{line}").is_err() {
                    break;
                }
            }
        });
        self.window = Some(Window { child, lines });
    }

    fn close(&mut self) {
        if let Some(mut window) = self.window.take() {
            let _ = window.child.kill();
            let _ = window.child.wait();
        }
    }
}

fn console() -> std::sync::MutexGuard<'static, Console> {
    static CONSOLE: Mutex<Console> = Mutex::new(Console { title: String::new(), lines: VecDeque::new(), window: None });
    CONSOLE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) extern "C" fn rk_rconsoleinput(l: usize) -> i32 {
    unsafe { lua_raise(l, "rconsoleinput: the Rakione console does not take input") }
}
