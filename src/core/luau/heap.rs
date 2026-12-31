// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{CL_IS_C};
use std::sync::atomic::{AtomicUsize, Ordering};
use crate::core::roblox::state::LuaState;
use crate::core::exec::owned::TT_THREAD;
use crate::core::logging::log;
use crate::core::luau::addrs::{GC_BUDGET_SITE_ADDR, GC_STEPMUL_SITE_ADDR, LUA_CREATETABLE_ADDR, LUA_RAWSETI_ADDR};
use crate::core::luau::offsets::{
    CL_PRELOAD, MAX_GC_RESULTS, OP_DUPTABLE, P_CODE, P_K, P_SIZECODE, P_SIZEK, TT_FUNCTION,
    TT_PROTO, TT_TABLE,
};
use crate::core::luau::stack::lua_rawseti;
use crate::core::luau::types::CreateTableFn;
use crate::core::luau::values::{RawValue, is_dead, lua_push_raw, read_value};

unsafe fn walk_gc_page_list(
    mut page: *mut crate::core::roblox::state::Page,
    pages_budget: &mut u32,
    blocks_budget: &mut u32,
    only_size: usize,
    visit: &mut dyn FnMut(usize, u8, usize),
) {
    while !page.is_null() && *pages_budget > 0 {
        *pages_budget -= 1;
        let p = page as usize;
        if p < 0x1000 {
            break;
        }
        let page_size = (*page).page_size;
        let block_size = (*page).block_size;
        let free_next = (*page).free_next;
        let external_data = (*page).external_data;
        let next = (*page).list_next;
        if block_size <= 0 || (page_size as i64 - size_of::<crate::core::roblox::state::Page>() as i64) < block_size as i64 {
            break;
        }
        let block_size_u = block_size as usize;
        if only_size != 0 && block_size_u != only_size {
            page = next;
            continue;
        }
        let data: usize = if external_data == 1 {
            let dp = *((p + size_of::<crate::core::roblox::state::Page>()) as *const usize);
            if dp < 0x1000 {
                page = next;
                continue;
            }
            dp
        } else {
            p + size_of::<crate::core::roblox::state::Page>()
        };
        let span = (page_size as i64 - size_of::<crate::core::roblox::state::Page>() as i64) / block_size as i64;
        let end = data + (span as usize) * block_size_u;
        let start_i = data as i64 + free_next as i64 + block_size as i64;
        if start_i < data as i64 || start_i as usize > end {
            page = next;
            continue;
        }
        let mut addr = start_i as usize;
        while addr < end && *blocks_budget > 0 {
            *blocks_budget -= 1;
            let tt = *((addr + 1) as *const u8);
            if tt != 0 {
                visit(addr, tt, block_size_u);
            }
            addr += block_size_u;
        }
        page = next;
    }
}

pub(crate) unsafe fn walk_gc_heap(global: *mut crate::core::roblox::state::GlobalState, mut visit: impl FnMut(usize, u8)) {
    walk_gc_blocks(global, 0, |addr, tt, _| visit(addr, tt));
}

pub(crate) unsafe fn walk_threads(global: *mut crate::core::roblox::state::GlobalState, mut visit: impl FnMut(usize)) {
    use std::sync::atomic::Ordering::Relaxed;
    static THREAD_BLOCK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let known = THREAD_BLOCK.load(Relaxed);
    let (mut size, mut uniform) = (known, true);
    walk_gc_blocks(global, known, |addr, tt, block| {
        if tt == TT_THREAD {
            uniform &= size == 0 || size == block;
            size = block;
            visit(addr);
        }
    });
    if known == 0 && uniform {
        THREAD_BLOCK.store(size, Relaxed);
    }
}

unsafe fn walk_gc_blocks(global: *mut crate::core::roblox::state::GlobalState, only_size: usize, mut visit: impl FnMut(usize, u8, usize)) {
    if global.is_null() || (global as usize) < 0x1000 {
        return;
    }
    let mut pages_budget: u32 = 200_000;
    let mut blocks_budget: u32 = 64_000_000;
    walk_gc_page_list(
        (*global).allgcopages,
        &mut pages_budget,
        &mut blocks_budget,
        only_size,
        &mut visit,
    );
    walk_gc_page_list(
        (*global).gcopages_1544,
        &mut pages_budget,
        &mut blocks_budget,
        only_size,
        &mut visit,
    );
    for heap in (*global).heaps.iter() {
        walk_gc_page_list(
            heap.allgcopages,
            &mut pages_budget,
            &mut blocks_budget,
            only_size,
            &mut visit,
        );
    }
}

pub(crate) unsafe fn is_preload_closure(c: usize) -> bool {
    *((c + CL_IS_C) as *const u8) == 0 && *((c + CL_PRELOAD) as *const u8) != 0
}

pub(crate) unsafe fn proto_templates(proto: usize, out: &mut std::collections::HashSet<usize>) {
    let k = *((proto + P_K) as *const usize);
    let code = *((proto + P_CODE) as *const usize);
    let sizek = *((proto + P_SIZEK) as *const i32);
    let sizecode = *((proto + P_SIZECODE) as *const i32);
    if k == 0 || code == 0 || sizek <= 0 || sizecode <= 0 {
        return;
    }
    for pc in 0..sizecode as usize {
        let insn = *((code + 4 * pc) as *const u32);
        if insn & 0xff != OP_DUPTABLE {
            continue;
        }
        let d = (insn as i32) >> 16;
        if d >= 0 && d < sizek {
            let constant = read_value(k + 16 * d as usize);
            if constant.tt == TT_TABLE {
                out.insert(constant.value);
            }
        }
    }
}

pub(crate) unsafe fn collect_gc_objects(
    global: *mut crate::core::roblox::state::GlobalState,
    keep: impl Fn(u32) -> bool,
) -> Vec<(usize, u32)> {
    let mut out: Vec<(usize, u32)> = Vec::new();
    let mut templates = std::collections::HashSet::new();
    walk_gc_heap(global, |addr, tt| {
        let tt = u32::from(tt);
        if is_dead(global, addr) {
            return;
        }
        if tt == TT_PROTO {
            proto_templates(addr, &mut templates);
        } else if keep(tt) && !(tt == TT_FUNCTION && is_preload_closure(addr)) {
            out.push((addr, tt));
        }
    });
    out.retain(|(addr, _)| !templates.contains(addr));
    out
}

pub(crate) unsafe fn push_gc_array(l: usize, objs: &[(usize, u32)]) {
    let ct = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed);
    let create: CreateTableFn = std::mem::transmute(ct);
    let n = objs.len().min(MAX_GC_RESULTS);
    if n < objs.len() {
        log!(&format!("getgc: result capped at {n}, {} objects omitted", objs.len() - n));
    }
    create(l, n as u32, 0);
    fill_gc_array(l, objs);
}

pub(crate) unsafe fn fill_gc_array(l: usize, objs: &[(usize, u32)]) {
    for (i, &(addr, tt)) in objs.iter().take(MAX_GC_RESULTS).enumerate() {
        lua_push_raw(l, RawValue { value: addr, extra: 0, tt });
        lua_rawseti(l, -2, (i + 1) as i32);
    }
}

pub(crate) unsafe fn speed_up_gc(l: usize) {
    raise_gc_var(&GC_STEPMUL_SITE_ADDR, 2, 100, 1000, "step multiplier");
    raise_gc_var(&GC_BUDGET_SITE_ADDR, 4, 1, 4, "budget multiplier");

    let global = (*(l as *const LuaState)).global;
    if global.is_null() {
        return;
    }
    let goal = global as *mut i32;
    let old = goal.read();
    if (101..=200).contains(&old) {
        goal.write(100);
        log!(&format!("gc: goal {old} -> 100"));
    }
}

unsafe fn raise_gc_var(site: &AtomicUsize, disp: usize, min: i32, new: i32, what: &str) {
    let site = site.load(Ordering::Relaxed);
    if site == 0 {
        return;
    }
    let rel = ((site + disp) as *const i32).read_unaligned();
    let var = (site + disp + 4).wrapping_add_signed(rel as isize) as *mut i32;
    let old = var.read();
    if (min..new).contains(&old) {
        var.write(new);
        log!(&format!("gc: {what} {old} -> {new}"));
    }
}

pub(crate) unsafe fn gc_global(l: usize) -> Option<*mut crate::core::roblox::state::GlobalState> {
    let ready = LUA_CREATETABLE_ADDR.load(std::sync::atomic::Ordering::Relaxed) != 0
        && LUA_RAWSETI_ADDR.load(std::sync::atomic::Ordering::Relaxed) != 0;
    let global = (*(l as *const LuaState)).global;
    (ready && !global.is_null()).then_some(global)
}
