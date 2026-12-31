// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

pub type Function = extern "C" fn(usize) -> i32;

#[derive(Clone, Copy)]
pub struct Host {
    pub describe: fn(usize, i32) -> String,
    pub log: fn(&str),
}

const SLOTS: usize = 256;
const NOISE: [&str; 3] = ["__rk_dialog_poll", "__rk_http_poll", "__rk_decompile_poll"];

static HOST: OnceLock<Host> = OnceLock::new();
static FUNCTIONS: Mutex<Vec<(Function, String)>> = Mutex::new(Vec::new());
static CALLS: Mutex<Calls> = Mutex::new(Calls { last: VecDeque::new(), left_out: 0 });

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Calls {
    last: VecDeque<(String, usize)>,
    left_out: usize,
}

impl Calls {
    const KEPT: usize = 60;

    fn add(&mut self, call: String) {
        match self.last.back_mut() {
            Some((last, times)) if *last == call => *times += 1,
            _ => self.last.push_back((call, 1)),
        }
        if self.last.len() > Self::KEPT {
            self.left_out += self.last.pop_front().map_or(0, |(_, times)| times);
        }
    }

    fn take(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.left_out > 0 {
            lines.push(format!("call: ({} earlier calls left out)", self.left_out));
        }
        self.left_out = 0;
        lines.extend(self.last.drain(..).map(|(call, times)| match times {
            1 => format!("call: {call}"),
            _ => format!("call: {call} ({times} times)"),
        }));
        lines
    }
}

fn slot(f: Function) -> Option<usize> {
    let mut functions = lock(&FUNCTIONS);
    let known = functions.iter().position(|(g, _)| *g as usize == f as usize);
    known.or_else(|| {
        (functions.len() < SLOTS).then(|| {
            functions.push((f, String::new()));
            functions.len() - 1
        })
    })
}

pub fn name(f: Function, name: &str) {
    if let Some(i) = slot(f) {
        let known = &mut lock(&FUNCTIONS)[i].1;
        if known.is_empty() {
            *known = name.to_owned();
        }
    }
}

pub fn wrap(f: Function, host: Host) -> Function {
    HOST.get_or_init(|| {
        let _ = std::thread::Builder::new().name("rk-trace".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            let lines = lock(&CALLS).take();
            lines.iter().for_each(|line| (host.log)(line));
        });
        host
    });
    slot(f).map_or(f, |i| WRAPPERS[i / 16][i % 16])
}

extern "C" fn traced<const A: usize, const B: usize>(l: usize) -> i32 {
    let (f, name) = lock(&FUNCTIONS)[A * 16 + B].clone();
    let result = f(l);
    if let Some(host) = HOST.get().filter(|_| !NOISE.contains(&name.as_str())) {
        let name = if name.is_empty() { format!("function {}", A * 16 + B) } else { name };
        let call = format!("{name} -> {}", (host.describe)(l, result));
        lock(&CALLS).add(call);
    }
    result
}

macro_rules! row {
    ($a:literal) => {
        [
            traced::<$a, 0>, traced::<$a, 1>, traced::<$a, 2>, traced::<$a, 3>, traced::<$a, 4>, traced::<$a, 5>,
            traced::<$a, 6>, traced::<$a, 7>, traced::<$a, 8>, traced::<$a, 9>, traced::<$a, 10>, traced::<$a, 11>,
            traced::<$a, 12>, traced::<$a, 13>, traced::<$a, 14>, traced::<$a, 15>,
        ]
    };
}

static WRAPPERS: [[Function; 16]; 16] = [
    row!(0), row!(1), row!(2), row!(3), row!(4), row!(5), row!(6), row!(7),
    row!(8), row!(9), row!(10), row!(11), row!(12), row!(13), row!(14), row!(15),
];

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn double(l: usize) -> i32 {
        l as i32 * 2
    }
    extern "C" fn negate(l: usize) -> i32 {
        -(l as i32)
    }

    #[test]
    fn wrapped_functions_are_recorded() {
        static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let host = Host { describe: |l, n| format!("{l}:{n}"), log: |line| lock(&LOG).push(line.to_owned()) };
        name(double, "double");
        name(double, "alias");
        let (d, n) = (wrap(double, host), wrap(negate, host));
        assert_eq!(d as usize, wrap(double, host) as usize);
        assert_ne!(d as usize, n as usize);
        assert_eq!((d(4), d(4), n(3)), (8, 8, -3));
        std::thread::sleep(Duration::from_millis(700));
        let log = lock(&LOG).join("\n");
        assert!(log.contains("call: double -> 4:8") && log.contains("call: function 1 -> 3:-3"), "{log}");
    }

    #[test]
    fn only_the_last_calls_are_kept() {
        let mut calls = Calls { last: VecDeque::new(), left_out: 0 };
        (0..Calls::KEPT + 5).for_each(|i| calls.add(format!("f{i}")));
        (0..3).for_each(|_| calls.add("same".into()));
        let lines = calls.take();
        assert_eq!(lines.len(), Calls::KEPT + 1);
        assert_eq!(lines[0], "call: (6 earlier calls left out)");
        assert_eq!(lines.last().unwrap(), "call: same (3 times)");
        assert!(calls.take().is_empty());
    }
}
