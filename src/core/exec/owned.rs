// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::logging::RateLimit;
use crate::core::luau::heap::walk_gc_heap;
use crate::core::luau::values::GcPause;
use crate::functions::metatable::namecall::gs_of;

struct Owned {
    global: usize,
    seq: u64,
}

static OWNED_THREADS: std::sync::RwLock<std::collections::BTreeMap<usize, Owned>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

static OWNED_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

static PRUNE_AT: std::sync::Mutex<std::collections::BTreeMap<usize, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

const OWNED_PRUNE_MIN_ENTRIES: usize = 512;

const OWNED_PRUNE_MIN_INSERTS: usize = 256;

const OWNED_HARD_MAX: usize = 4096;

const OWNED_HARD_LOW: usize = 3072;

pub(crate) const TT_THREAD: u8 = crate::core::luau::offsets::TT_THREAD as u8;

pub(crate) fn own_thread(t: usize) {
    if t == 0 {
        return;
    }
    let global = unsafe { gs_of(t) };
    let seq = OWNED_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut evicted = 0usize;
    let mut total = 0usize;
    if let Ok(mut m) = OWNED_THREADS.write() {
        m.insert(t, Owned { global, seq });
        if m.len() > OWNED_HARD_MAX {
            let mut order: Vec<(u64, usize)> = m.iter().map(|(k, o)| (o.seq, *k)).collect();
            order.sort_unstable();
            let n = m.len() - OWNED_HARD_LOW;
            for (_, k) in order.into_iter().take(n) {
                m.remove(&k);
            }
            evicted = n;
            total = m.len();
        }
    }
    if evicted > 0 {
        static RL: RateLimit = RateLimit::new();
        RL.log(|| format!("owned_threads: BACKSTOP evicted {evicted} oldest entries, total={total}"));
    }
}

pub(crate) fn is_owned(t: usize) -> bool {
    OWNED_THREADS.read().map(|m| m.contains_key(&t)).unwrap_or(false)
}

pub(crate) fn owned_len() -> usize {
    OWNED_THREADS.read().map(|m| m.len()).unwrap_or(0)
}

fn prune_removals(
    cands: &[(usize, u64)],
    live: &std::collections::HashSet<usize>,
    main_thread: usize,
    global: usize,
    current: &std::collections::BTreeMap<usize, Owned>,
) -> Vec<usize> {
    cands
        .iter()
        .filter(|(t, _)| *t != main_thread && !live.contains(t))
        .filter(|(t, seq)| {
            current.get(t).is_some_and(|o| o.global == global && o.seq == *seq)
        })
        .map(|(t, _)| *t)
        .collect()
}

pub(crate) unsafe fn maybe_prune(l: usize) {
    let g = gs_of(l);
    if g < 0x1000 {
        return;
    }
    let cands: Vec<(usize, u64)> = match OWNED_THREADS.read() {
        Ok(m) => m.iter().filter(|(_, o)| o.global == g).map(|(k, o)| (*k, o.seq)).collect(),
        Err(_) => return,
    };
    if cands.len() < OWNED_PRUNE_MIN_ENTRIES {
        return;
    }
    let last = match PRUNE_AT.lock() {
        Ok(p) => p.get(&g).copied().unwrap_or(0),
        Err(_) => return,
    };
    if cands.iter().filter(|(_, s)| *s > last).count() < OWNED_PRUNE_MIN_INSERTS {
        return;
    }
    if let Ok(mut p) = PRUNE_AT.lock() {
        p.insert(g, OWNED_SEQ.load(std::sync::atomic::Ordering::Relaxed));
    }
    static RL: RateLimit = RateLimit::new();
    let t0 = std::time::Instant::now();
    let mut live: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut walked = 0usize;
    {
        let _pause = GcPause::new(g as *mut crate::core::roblox::state::GlobalState);
        walk_gc_heap(g as *mut crate::core::roblox::state::GlobalState, |addr, tt| {
            walked += 1;
            if tt == TT_THREAD {
                live.insert(addr);
            }
        });
    }
    if walked < 1000 || live.is_empty() {
        RL.log(|| format!("owned_threads: vm={g:#x} prune refused (walked={walked} live_threads={}), keeping all", live.len()));
        return;
    }
    let main_thread = g - 0x90;
    let (pruned, total) = match OWNED_THREADS.write() {
        Ok(mut m) => {
            let rm = prune_removals(&cands, &live, main_thread, g, &m);
            for k in &rm {
                m.remove(k);
            }
            (rm.len(), m.len())
        }
        Err(_) => return,
    };
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let kept = cands.len() - pruned;
    RL.log(|| format!("owned_threads: vm={g:#x} pruned={pruned} kept={kept} total={total} walked={walked} in {ms:.1} ms"));
}

#[cfg(test)]
mod owned_tests {
    use crate::functions::filesystem::ws_write_path;
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn blocked_extensions_are_refused() {
        for p in [
            "a.pif",
            "a.PiF",
            "dir/a.exe",
            "a.txt.bat",
            ".exe",
            "a.pif.",
            "a.pif . ",
            "a.pif/",
            "a.pif/.",
            "a.pif/x/..",
        ] {
            assert!(ws_write_path(p).is_err(), "{p:?} was allowed");
        }
        for p in [
            "a.txt",
            "a.lua",
            "a.json",
            "exe",
            "a.exe.txt",
            "a.exe/b.txt",
        ] {
            assert!(ws_write_path(p).is_ok(), "{p:?} was refused");
        }
    }

    #[test]
    fn prune_removals_logic() {
        let mut cur = BTreeMap::new();
        for (t, g, s) in [(1usize, 7usize, 1u64), (2, 7, 2), (3, 7, 3), (4, 7, 4), (5, 8, 5)] {
            cur.insert(t, Owned { global: g, seq: s });
        }
        let cands = [(1, 1), (2, 2), (3, 3), (4, 4)];
        cur.get_mut(&4).unwrap().seq = 9;
        let live: HashSet<usize> = [2usize].into_iter().collect();
        let mut rm = prune_removals(&cands, &live, 3, 7, &cur);
        rm.sort();
        assert_eq!(rm, vec![1]);
    }
}
