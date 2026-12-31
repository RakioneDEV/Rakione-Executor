// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{RVA_PROBE_DESCRIPTOR_VTABLE_0, RVA_PROBE_DESCRIPTOR_VTABLE_1, RVA_PROBE_DESCRIPTOR_VTABLE_2, RVA_PROBE_DESCRIPTOR_VTABLE_3, RVA_PROBE_DESCRIPTOR_VTABLE_4, RVA_PROBE_DESCRIPTOR_VTABLE_5, RVA_PROBE_LUA_SLOT_VTABLE, RVA_PROBE_NODE_DESTROY_CB, RVA_PROBE_RELRO_END, RVA_PROBE_RELRO_START, RVA_PROBE_TI_INSTANCE, RVA_PROBE_TI_PROPERTY_DESCRIPTOR};
use crate::core::logging::log;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const TI_INSTANCE: u64 = RVA_PROBE_TI_INSTANCE as u64;
const TI_PROPERTY_DESCRIPTOR: u64 = RVA_PROBE_TI_PROPERTY_DESCRIPTOR as u64;
const RELRO: (u64, u64) = (RVA_PROBE_RELRO_START as u64, RVA_PROBE_RELRO_END as u64);
const MAX_PER_KIND: usize = 40;
const NODE_DESTROY_CB: u64 = RVA_PROBE_NODE_DESTROY_CB as u64;
const DESC_VPTRS: [u64; 6] = [RVA_PROBE_DESCRIPTOR_VTABLE_0 as u64, RVA_PROBE_DESCRIPTOR_VTABLE_1 as u64, RVA_PROBE_DESCRIPTOR_VTABLE_2 as u64, RVA_PROBE_DESCRIPTOR_VTABLE_3 as u64, RVA_PROBE_DESCRIPTOR_VTABLE_4 as u64, RVA_PROBE_DESCRIPTOR_VTABLE_5 as u64];

struct Mem;

fn read_at(a: u64, buf: &mut [u8]) -> bool {
    let local = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: buf.len() };
    let remote = libc::iovec { iov_base: a as *mut libc::c_void, iov_len: buf.len() };
    let n = unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) };
    n == buf.len() as isize
}

impl Mem {
    fn rd(&self, a: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        read_at(a, &mut b).then(|| u64::from_le_bytes(b))
    }
    fn bytes(&self, a: u64, n: usize) -> Option<Vec<u8>> {
        let mut v = vec![0u8; n];
        read_at(a, &mut v).then_some(v)
    }
}

fn hexline(b: &[u8], base: u64) -> String {
    let mut s = String::new();
    for (i, c) in b.chunks(8).enumerate() {
        if c.len() == 8 {
            let v = u64::from_le_bytes(c.try_into().unwrap());
            s.push_str(&format!(" +{:x}={:x}", i * 8, if (base..base + 0x8000000).contains(&v) { v - base } else { v }));
        }
    }
    s
}

fn ascii(b: &[u8]) -> String {
    b.iter().map(|&c| if (32..127).contains(&c) { c as char } else { '.' }).collect()
}

fn reaches(m: &Mem, base: u64, mut ti: u64, target: u64) -> bool {
    let in_relro = |p: u64| p >= base + RELRO.0 && p < base + RELRO.1;
    for _ in 0..10 {
        if ti == base + target {
            return true;
        }
        if !in_relro(ti) {
            return false;
        }
        let at16 = match m.rd(ti + 16) { Some(v) => v, None => return false };
        if in_relro(at16) && m.rd(at16 + 8).is_some_and(in_relro) {
            ti = at16;
            continue;
        }
        let (Some(b0), Some(of)) = (m.rd(ti + 24), m.rd(ti + 32)) else { return false };
        if in_relro(b0) && (of >> 8) == 0 {
            ti = b0;
        } else {
            return false;
        }
    }
    false
}

pub fn spawn(base: usize) {
    if crate::core::logging::dev_var("RAKIONE_PROBE").as_deref() != Some("1") {
        return;
    }
    let _ = std::thread::Builder::new().name("rakione-probe".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(45));
        run(base as u64);
        std::thread::sleep(Duration::from_secs(40));
        run(base as u64);
    });
}

fn run(base: u64) {
    let m = Mem;
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else { return };
    log!(&format!("probe: start base={base:#x} maps={}", maps.lines().count()));
    let mut class: HashMap<u64, u8> = HashMap::new();
    let mut seen_vptr: HashSet<u64> = HashSet::new();
    let (mut n_inst, mut n_prop, mut n_desc) = (0usize, 0usize, 0usize);
    let mut nodes: Vec<u64> = Vec::new();
    let (mut scanned, mut raw_cb, mut unread, mut slot_hits) = (0u64, 0usize, 0usize, 0usize);
    let (mut inst_total, mut prop_total) = (0usize, 0usize);
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (Some(range), Some(perms)) = (it.next(), it.next()) else { continue };
        let path = it.nth(3).unwrap_or("");
        if !perms.starts_with("rw") || !(path.is_empty() || path.contains("libroblox") || !path.ends_with(".so")) {
            continue;
        }
        let Some((lo, hi)) = range.split_once('-') else { continue };
        let (Ok(lo), Ok(hi)) = (u64::from_str_radix(lo, 16), u64::from_str_radix(hi, 16)) else { continue };
        if hi - lo > (1 << 30) {
            continue;
        }
        let mut a = lo;
        while a < hi {
            let n = ((hi - a) as usize).min(4 << 20);
            let mut buf = vec![0u8; n];
            scanned += n as u64;
            if !read_at(a, &mut buf) {
                unread += 1;
                for off in (0..n).step_by(4096) {
                    let end = (off + 4096).min(n);
                    let _ = read_at(a + off as u64, &mut buf[off..end]);
                }
            }
            for (i, c) in buf.chunks_exact(8).enumerate() {
                let v = u64::from_le_bytes(c.try_into().unwrap());
                if v == base + NODE_DESTROY_CB {
                    raw_cb += 1;
                    if raw_cb <= 6 {
                        let n = a + (i as u64) * 8;
                        let ctx = m.bytes(n - 40, 0x48).map(|b| hexline(&b, base)).unwrap_or_default();
                        log!(&format!("probe: CBHIT at={n:#x} img_off={:#x} ctx(-40):{ctx}", n.wrapping_sub(base)));
                    }
                    let n = a + (i as u64) * 8;
                    let node = n - 40;
                    if !(node >= base && node < base + 0x7800000) {
                        nodes.push(node);
                    }
                }
                if v == base + RVA_PROBE_LUA_SLOT_VTABLE as u64 + 16 || v == base + RVA_PROBE_LUA_SLOT_VTABLE as u64 {
                    slot_hits += 1;
                    if slot_hits <= 6 {
                        let n = a + (i as u64) * 8;
                        let ctx = m.bytes(n, 0x40).map(|b| hexline(&b, base)).unwrap_or_default();
                        log!(&format!("probe: LUASLOT at={n:#x} in_image={} {ctx}", n >= base && n < base + 0x7800000));
                    }
                }
                if v < base + RELRO.0 || v >= base + RELRO.1 {
                    continue;
                }
                if DESC_VPTRS.contains(&(v - base)) && n_desc < 12 {
                    n_desc += 1;
                    dump_prop(&m, base, a + (i as u64) * 8, v);
                }
                let k = *class.entry(v).or_insert_with(|| {
                    let Some(ti) = m.rd(v - 8) else { return 0 };
                    if reaches(&m, base, ti, TI_INSTANCE) {
                        1
                    } else if reaches(&m, base, ti, TI_PROPERTY_DESCRIPTOR) {
                        2
                    } else {
                        0
                    }
                });
                let obj = a + (i as u64) * 8;
                if obj >= base + RELRO.0 && obj < base + RELRO.1 {
                    continue;
                }
                let in_image = obj >= base && obj < base + 0x7800000;
                match k {
                    1 if in_image => {}
                    1 => {
                        inst_total += 1;
                        if n_inst < MAX_PER_KIND && seen_vptr.insert(v) {
                            n_inst += 1;
                            dump_instance(&m, base, obj, v);
                        }
                    }
                    2 => {
                        prop_total += 1;
                        if n_prop < MAX_PER_KIND && seen_vptr.insert(v) {
                            n_prop += 1;
                            dump_prop(&m, base, obj, v);
                        }
                    }
                    _ => {}
                }
            }
            a += n as u64;
        }
    }
    log!(&format!("probe: scanned={scanned} bytes unread_chunks={unread} raw_cb_matches={raw_cb} candidate_nodes={}", nodes.len()));
    probe_signals(&m, base, &nodes);
    probe_heads(&m, base, &nodes);
    log!(&format!("probe: done instance_hits={inst_total} prop_hits={prop_total} distinct_vptrs={}", seen_vptr.len()));
}

fn pointee(m: &Mem, base: u64, label: &str, p: u64, n: usize) {
    if p < 0x10000 {
        return;
    }
    if let Some(b) = m.bytes(p, n) {
        log!(&format!("probe:   {label} @{p:#x}:{} |{}|", hexline(&b, base), ascii(&b)));
    }
}

fn dump_instance(m: &Mem, base: u64, obj: u64, vptr: u64) {
    let Some(b) = m.bytes(obj, 0x90) else { return };
    log!(&format!("probe: INST obj={obj:#x} vptr_rva={:#x}:{}", vptr - base, hexline(&b, base)));
    let q = |off: usize| u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
    pointee(m, base, "+18 ClassDescriptor", q(0x18), 0x30);
    if let Some(cd8) = m.rd(q(0x18) + 8) {
        pointee(m, base, "CD+8 Name*", cd8, 0x40);
    }
    pointee(m, base, "+58", q(0x58), 0x30);
    pointee(m, base, "+60 parent", q(0x60), 0x20);
    pointee(m, base, "+68", q(0x68), 0x40);
    pointee(m, base, "+70 childlist", q(0x70), 0x20);
    if let (Some(lb), Some(le)) = (m.rd(q(0x70)), m.rd(q(0x70) + 8)) {
        let n = (le.wrapping_sub(lb) / 16).min(4);
        for k in 0..n {
            if let (Some(ch), Some(cb)) = (m.rd(lb + 16 * k), m.rd(lb + 16 * k + 8)) {
                let vp = m.rd(ch).map(|v| v.wrapping_sub(base));
                let par = m.rd(ch + 0x60);
                log!(&format!("probe:   child[{k}] ptr={ch:#x} cb={cb:#x} vptr_rva={vp:x?} its+60={par:x?} (this obj={obj:#x})"));
            }
        }
    }
    pointee(m, base, "+78", q(0x78), 0x20);
}

fn dump_prop(m: &Mem, base: u64, obj: u64, vptr: u64) {
    let Some(b) = m.bytes(obj, 0xe0) else { return };
    log!(&format!("probe: PROP obj={obj:#x} vptr_rva={:#x}:{}", vptr - base, hexline(&b, base)));
    let q = |off: usize| u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
    for off in [0xb8usize, 0xc0, 0xc8] {
        let p = q(off);
        if let Some(ivp) = m.rd(p) {
            log!(&format!("probe:   +{off:x} holder vptr_rva={:#x}", ivp.wrapping_sub(base)));
        }
        pointee(m, base, &format!("+{off:x} holder"), p, 0x50);
    }
}

fn probe_signals(m: &Mem, base: u64, nodes: &[u64]) {
    use std::collections::{BTreeMap, HashSet};
    let set: HashSet<u64> = nodes.iter().copied().collect();
    let rva = |v: u64| v.wrapping_sub(base);
    let mut hits = [0usize; 8];
    let mut thunks: BTreeMap<u64, usize> = BTreeMap::new();
    let mut states: BTreeMap<u64, usize> = BTreeMap::new();
    for &n in nodes {
        for k in 0..8u64 {
            if m.rd(n + 8 * k).is_some_and(|v| set.contains(&(v & !7))) { hits[k as usize] += 1; }
        }
        if let Some(t) = m.rd(n + 8) { *thunks.entry(rva(t)).or_default() += 1; }
        if let Some(s) = m.rd(n + 0x20) { *states.entry(s).or_default() += 1; }
    }
    log!(&format!("probe: SIG nodes={} ptr-to-node counts by offset +0..+38: {hits:?}", nodes.len()));
    for (t, c) in thunks.iter().take(30) { log!(&format!("probe: SIG thunk rva={t:#x} count={c}")); }
    let mut shown = 0;
    for (&st, &cnt) in states.iter().filter(|(s, _)| **s > 0x10000).take(10) {
        if shown >= 10 { break; }
        shown += 1;
        let raw = m.bytes(st, 0x40).map(|b| hexline(&b, base)).unwrap_or_default();
        log!(&format!("probe: SIG state={st:#x} nodes_with_it_at+20={cnt} raw:{raw}"));
    }
    let (mut f_ok, mut f_bad, mut r_ok, mut r_bad) = (0, 0, 0, 0);
    let mut heads: Vec<u64> = Vec::new();
    for &n in nodes {
        let (Some(x10), Some(x18)) = (m.rd(n + 0x10), m.rd(n + 0x18)) else { continue };
        if set.contains(&x10) {
            if m.rd(x10 + 0x18).is_some_and(|p| p & !7 == n) { f_ok += 1 } else { f_bad += 1 }
        }
        if set.contains(&(x18 & !7)) {
            if m.rd((x18 & !7) + 0x10) == Some(n) { r_ok += 1 } else { r_bad += 1 }
        }
        if x18 & !7 != 0 && !set.contains(&(x18 & !7)) && !set.contains(&x10) { heads.push(n); }
    }
    log!(&format!("probe: SIG recip next=+10,prev=+18: fwd_ok={f_ok} fwd_bad={f_bad} | via +18 back: ok={r_ok} bad={r_bad} | lone/edge nodes={}", heads.len()));
    let inbound: HashSet<u64> = nodes.iter().filter_map(|&n| m.rd(n + 0x10)).filter(|v| set.contains(v)).collect();
    let mut lens: BTreeMap<usize, usize> = BTreeMap::new();
    let mut shown = 0;
    for &n in nodes.iter().filter(|n| !inbound.contains(n)) {
        let (mut cur, mut len, mut last) = (n, 0usize, n);
        while set.contains(&cur) && len < 1000 { last = cur; cur = m.rd(cur + 0x10).unwrap_or(0); len += 1; }
        *lens.entry(len).or_default() += 1;
        if len >= 2 && shown < 6 {
            shown += 1;
            let first_prev = m.rd(n + 0x18).unwrap_or(0);
            let owner = first_prev & !7;
            let ob = m.bytes(owner, 0x30).map(|b| hexline(&b, base)).unwrap_or_default();
            log!(&format!("probe: SIG chain first={n:#x} len={len} last={last:#x} last.+10={cur:#x} first.+18={first_prev:#x} owner{ob}"));
            let lb = m.bytes(last, 0x40).map(|b| hexline(&b, base)).unwrap_or_default();
            log!(&format!("probe: SIG chain last-node{lb}"));
        }
    }
    log!(&format!("probe: SIG chain-length histogram (by +0x10 walk from nodes with no inbound): {lens:?}"));
}

fn probe_heads(m: &Mem, base: u64, nodes: &[u64]) {
    use std::collections::BTreeMap;
    let (mut ok, mut bad, mut noh, mut lenmis) = (0usize, 0usize, 0usize, 0usize);
    let mut h10: BTreeMap<u64, usize> = BTreeMap::new();
    let mut hs: BTreeMap<u64, (u64, usize)> = BTreeMap::new();
    let mut shown = 0;
    for &n in nodes {
        let Some(h) = m.rd(n + 0x20) else { noh += 1; continue };
        let (mut cur, mut steps) = (n, 0usize);
        while let Some(p) = m.rd(cur + 0x18) {
            let q = p & !7;
            if q == 0 || steps > 5000 { break; }
            cur = q;
            steps += 1;
        }
        let head = m.rd(h + 8).unwrap_or(1);
        if head == cur { ok += 1 } else {
            bad += 1;
            if shown < 5 {
                shown += 1;
                let raw = m.bytes(h, 0x18).map(|b| hexline(&b, base)).unwrap_or_default();
                log!(&format!("probe: HEAD mismatch node={n:#x} H={h:#x} walked_first={cur:#x} H.+8={head:#x} Hraw{raw}"));
            }
        }
        *h10.entry(m.rd(h + 0x10).unwrap_or(0)).or_default() += 1;
        let e = hs.entry(h).or_insert((0, 0));
        e.0 = head;
        e.1 += 1;
        let _ = &mut lenmis;
    }
    log!(&format!("probe: HEAD nodes={} head==walked_first ok={ok} bad={bad} noH={noh} distinctH={}", nodes.len(), hs.len()));
    log!(&format!("probe: HEAD H.+0x10 values: {h10:x?}"));
    for (h, (head, c)) in hs.iter().take(6) {
        let raw = m.bytes(*h, 0x18).map(|b| hexline(&b, base)).unwrap_or_default();
        log!(&format!("probe: HEAD sample H={h:#x} head={head:#x} nodes_seen={c} raw{raw}"));
    }
    let hset: std::collections::HashSet<u64> = hs.keys().copied().filter(|&h| h > 0x10000).collect();
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else { return };
    let (mut holders, mut shown2) = (0usize, 0usize);
    let mut ctx_ok = 0usize;
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (Some(range), Some(perms)) = (it.next(), it.next()) else { continue };
        let path = it.nth(3).unwrap_or("");
        if !perms.starts_with("rw") || !(path.is_empty() || !path.ends_with(".so")) { continue; }
        let Some((lo, hi)) = range.split_once('-') else { continue };
        let (Ok(lo), Ok(hi)) = (u64::from_str_radix(lo, 16), u64::from_str_radix(hi, 16)) else { continue };
        if hi - lo > (1 << 30) { continue; }
        let mut a = lo;
        while a < hi {
            let n = ((hi - a) as usize).min(1 << 20);
            let mut buf = vec![0u8; n];
            if read_at(a, &mut buf) {
                for (i, c) in buf.chunks_exact(8).enumerate() {
                    let v = u64::from_le_bytes(c.try_into().unwrap());
                    if hset.contains(&v) {
                        holders += 1;
                        let at = a + (i as u64) * 8;
                        let vt = m.rd(at.wrapping_sub(24)).unwrap_or(0);
                        if vt.wrapping_sub(base) == 0x6c995e0 + 16 || vt.wrapping_sub(base) == 0x6c995e0 { ctx_ok += 1; }
                        if shown2 < 8 {
                            shown2 += 1;
                            let raw = m.bytes(at - 24, 0x40).map(|b| hexline(&b, base)).unwrap_or_default();
                            log!(&format!("probe: HEAD holder at={at:#x} ->H={v:#x} ctx(-24){raw}"));
                        }
                    }
                }
            }
            a += n as u64;
        }
    }
    log!(&format!("probe: HEAD holders(non-node) qwords==H: {holders} of which at-24 vtable==off_6C995E0: {ctx_ok}"));
}

fn rd_u64(a: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    read_at(a, &mut b).then(|| u64::from_le_bytes(b))
}

pub fn cap_chain(label: &str, l: usize) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| crate::core::logging::dev_var("RAKIONE_CAPPROBE").as_deref() == Some("1")) {
        return;
    }
    let Some(tc) = rd_u64(l as u64 + std::mem::offset_of!(crate::core::roblox::state::LuaState, extra) as u64) else {
        return log!(&format!("capprobe {label}: L={l:#x} unreadable"));
    };
    let Some(obj) = rd_u64(tc.wrapping_add(0x30)) else {
        return log!(&format!("capprobe {label}: L={l:#x} TC={tc:#x} TC+0x30 unreadable"));
    };
    let mut words = String::new();
    for off in (0x180u64..=0x1b8).step_by(8) {
        match rd_u64(obj.wrapping_add(off)) {
            Some(v) => words.push_str(&format!(" +{off:#x}={v:#x}")),
            None => words.push_str(&format!(" +{off:#x}=??")),
        }
    }
    log!(&format!("capprobe {label}: L={l:#x} TC={tc:#x} obj={obj:#x}{words}"));
}
