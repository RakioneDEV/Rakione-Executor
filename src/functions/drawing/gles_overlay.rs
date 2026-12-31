// SPDX-License-Identifier: AGPL-3.0-or-later
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::core::logging::log;

const WATCHDOG: Duration = Duration::from_secs(30);
const RESOLVE_WAIT: Duration = Duration::from_secs(60);

type SwapFn = extern "C" fn(usize, usize) -> u32;

static ORIG: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
pub(crate) static GET_PROC: AtomicUsize = AtomicUsize::new(0);

extern "C" fn swap_hook(display: usize, surface: usize) -> u32 {
    let n = CALLS.fetch_add(1, Relaxed) + 1;
    if n == 1 {
        log!(&format!("gles_overlay: eglSwapBuffers hook active (tid {})", unsafe { libc::gettid() }));
    }
    crate::functions::drawing::gles_draw::draw_frame();
    pace();
    let orig: SwapFn = unsafe { std::mem::transmute(ORIG.load(Relaxed)) };
    orig(display, surface)
}

static FRAME_NANOS: AtomicU64 = AtomicU64::new(0);

fn pace() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let interval = Duration::from_nanos(FRAME_NANOS.load(Relaxed));
    if interval.is_zero() {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(wait) = last.and_then(|at| (at + interval).checked_duration_since(Instant::now())) {
        std::thread::sleep(wait);
    }
    *last = Some(Instant::now());
}

pub(crate) extern "C" fn rk_setframecap(l: usize) -> i32 {
    let cap = unsafe { crate::core::luau::stack::lua_arg_u32(l, 1) }.unwrap_or(0);
    FRAME_NANOS.store(1_000_000_000u64.checked_div(u64::from(cap)).unwrap_or(0), Relaxed);
    0
}

pub(crate) unsafe fn write_slot(slot: usize, value: usize) -> Result<(), String> {
    const PAGE: usize = 0x1000;
    let page = slot & !(PAGE - 1);
    if libc::mprotect(page as *mut libc::c_void, PAGE, libc::PROT_READ | libc::PROT_WRITE) != 0 {
        return Err(format!("mprotect RW: {}", std::io::Error::last_os_error()));
    }
    (*(slot as *const AtomicUsize)).store(value, Relaxed);
    libc::mprotect(page as *mut libc::c_void, PAGE, libc::PROT_READ);
    Ok(())
}

unsafe fn imports<const N: usize>(base: usize, names: [&[u8]; N]) -> Option<(usize, [Option<usize>; N])> {
    let ehdr = unsafe { &*(base as *const libc::Elf64_Ehdr) };
    if ehdr.e_ident[..4] != *b"\x7fELF" {
        return None;
    }
    let phdrs = unsafe {
        std::slice::from_raw_parts((base + ehdr.e_phoff as usize) as *const libc::Elf64_Phdr, ehdr.e_phnum as usize)
    };
    let len = phdrs.iter().filter(|p| p.p_type == libc::PT_LOAD).map(|p| (p.p_vaddr + p.p_memsz) as usize).max()?;
    let dynamic = phdrs.iter().find(|p| p.p_type == libc::PT_DYNAMIC)?;
    let mut entry = (base + dynamic.p_vaddr as usize) as *const [u64; 2];
    let (mut strtab, mut symtab, mut jmprel, mut jmprel_len) = (0usize, 0usize, 0usize, 0usize);
    loop {
        let [tag, value] = unsafe { *entry };
        let value = value as usize;
        match tag {
            0 => break,
            2 => jmprel_len = value,
            5 => strtab = value,
            6 => symtab = value,
            23 => jmprel = value,
            _ => {}
        }
        entry = unsafe { entry.add(1) };
    }
    if strtab == 0 || symtab == 0 || jmprel == 0 {
        return None;
    }
    let abs = |v: usize| if v < base { base + v } else { v };
    let (strtab, symtab) = (abs(strtab), abs(symtab));
    let relocs = unsafe { std::slice::from_raw_parts(abs(jmprel) as *const [u64; 3], jmprel_len / 24) };
    let mut slots = [None; N];
    for &[offset, info, _] in relocs {
        let st_name = unsafe { *((symtab + (info >> 32) as usize * 24) as *const u32) };
        let name = unsafe { std::ffi::CStr::from_ptr((strtab + st_name as usize) as *const libc::c_char) };
        if let Some(i) = names.iter().position(|n| *n == name.to_bytes()) {
            slots[i] = Some(base + offset as usize);
        }
    }
    Some((len, slots))
}

pub(crate) fn install(base: usize) {
    if let Ok(b) = std::env::var("MOCKTAIL_GRAPHICS_BACKEND") {
        if b != "opengl" {
            log!(&format!(
                "gles_overlay: MOCKTAIL_GRAPHICS_BACKEND={b}, not opengl: overlay inactive"
            ));
            return;
        }
    }
    let found = unsafe { imports(base, [b"eglSwapBuffers", b"eglGetProcAddress"]) };
    let Some((len, [Some(slot), getproc_slot])) = found else {
        log!("gles_overlay: eglSwapBuffers import not found: overlay inactive");
        return;
    };
    let image = base..base + len;
    if hook_swap(slot, getproc_slot, &image) {
        return;
    }
    log!("gles_overlay: eglSwapBuffers is not resolved yet, waiting");
    std::thread::spawn(move || {
        let t0 = Instant::now();
        while t0.elapsed() < RESOLVE_WAIT {
            std::thread::sleep(Duration::from_millis(100));
            if hook_swap(slot, getproc_slot, &image) {
                return;
            }
        }
        log!("gles_overlay: eglSwapBuffers was never resolved: overlay inactive");
    });
}

fn hook_swap(slot: usize, getproc_slot: Option<usize>, image: &std::ops::Range<usize>) -> bool {
    let old = unsafe { (*(slot as *const AtomicUsize)).load(Relaxed) };
    if old == 0 || image.contains(&old) {
        return false;
    }
    if crate::core::logging::dev_var("RAKIONE_DRAW_SELFTEST").is_some() {
        selftest_objects();
    }
    let getproc = getproc_slot.map_or(0, |s| unsafe { (*(s as *const AtomicUsize)).load(Relaxed) });
    if getproc != 0 && !image.contains(&getproc) {
        GET_PROC.store(getproc, Relaxed);
    }
    ORIG.store(old, Relaxed);
    match unsafe { write_slot(slot, swap_hook as usize) } {
        Ok(()) => log!(&format!(
            "gles_overlay: hooked eglSwapBuffers slot {slot:#x} (was {old:#x})"
        )),
        Err(e) => {
            ORIG.store(0, Relaxed);
            log!(&format!("gles_overlay: cannot write slot {slot:#x}: {e}: overlay inactive"));
            return true;
        }
    }
    std::thread::spawn(|| {
        let t0 = Instant::now();
        std::thread::sleep(WATCHDOG);
        let n = CALLS.load(Relaxed);
        if n == 0 {
            log!(&format!(
                "gles_overlay: eglSwapBuffers never called in {}s: the active backend is not OpenGL ES, overlay inactive",
                t0.elapsed().as_secs()
            ));
        }
    });
    true
}

fn selftest_objects() {
    use crate::functions::drawing::drawing::{Kind, Value};
    crate::functions::drawing::drawing::with(|s| {
        let sq = s.create(Kind::Square);
        let _ = s.set(sq, "Visible", Value::Bool(true));
        let _ = s.set(sq, "Position", Value::Vec2(100.0, 100.0));
        let _ = s.set(sq, "Size", Value::Vec2(200.0, 200.0));
        let _ = s.set(sq, "Color", Value::Color(1.0, 0.0, 0.0));
        let _ = s.set(sq, "Filled", Value::Bool(true));
        let t = s.create(Kind::Text);
        let _ = s.set(t, "Visible", Value::Bool(true));
        let _ = s.set(t, "Text", Value::Str("RAKIONE DRAWING".into()));
        let _ = s.set(t, "Position", Value::Vec2(320.0, 100.0));
        let _ = s.set(t, "Size", Value::Num(28.0));
        let _ = s.set(t, "Color", Value::Color(1.0, 1.0, 1.0));
        let _ = s.set(t, "Outline", Value::Bool(true));
    });
    log!("gles_overlay: RAKIONE_DRAW_SELFTEST: created test Square + Text");
}
