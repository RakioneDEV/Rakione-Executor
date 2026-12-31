// SPDX-License-Identifier: AGPL-3.0-or-later
use std::fs;

pub(crate) unsafe fn alloc_trampoline() -> Option<usize> {
    let p = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            4096,
            libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    (p as isize != -1).then_some(p as usize)
}

pub(crate) fn write_jmp_rax(dst: usize, out: &mut [u8]) {
    out[0] = 0x48;
    out[1] = 0xB8;
    out[2..10].copy_from_slice(&(dst as u64).to_le_bytes());
    out[10] = 0xFF;
    out[11] = 0xE0;
}

pub(crate) const JMP_R11_LEN: usize = 13;

pub(crate) fn write_jmp_r11(dst: usize, out: &mut [u8]) {
    out[0] = 0x49;
    out[1] = 0xBB;
    out[2..10].copy_from_slice(&(dst as u64).to_le_bytes());
    out[10] = 0x41;
    out[11] = 0xFF;
    out[12] = 0xE3;
}

struct MappingInfo {
    start: usize,
    end: usize,
    file_offset: u64,
}

fn find_mapping_for(addr: usize) -> Option<MappingInfo> {
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let range = it.next()?;
        let (lo, hi) = range.split_once('-')?;
        let (lo, hi) = (usize::from_str_radix(lo, 16).ok()?, usize::from_str_radix(hi, 16).ok()?);
        if !(lo <= addr && addr < hi) {
            continue;
        }
        let _perms = it.next()?;
        let offset = u64::from_str_radix(it.next()?, 16).ok()?;
        return Some(MappingInfo { start: lo, end: hi, file_offset: offset });
    }
    None
}

fn reopen_mapping_fd(m: &MappingInfo) -> Result<std::fs::File, String> {
    let path = format!("/proc/self/map_files/{:x}-{:x}", m.start, m.end);
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("open({path}) failed: {e}"))
}

pub(crate) unsafe fn patch_via_shared_alias(addr: usize, patch: &[u8]) -> Result<(), String> {
    use std::os::fd::AsRawFd;

    const PAGE: usize = 0x1000;
    let addr_page = addr & !(PAGE - 1);
    let page_len = (addr + patch.len() + PAGE - 1) & !(PAGE - 1);
    let page_len = page_len - addr_page;
    let mprotect_ok = unsafe {
        libc::mprotect(addr_page as *mut libc::c_void, page_len, libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC) == 0
    };
    if mprotect_ok {
        unsafe { std::ptr::copy_nonoverlapping(patch.as_ptr(), addr as *mut u8, patch.len()) };
        return Ok(());
    }

    let m = find_mapping_for(addr).ok_or("no mapping found covering addr")?;
    let file = reopen_mapping_fd(&m)?;
    let fd = file.as_raw_fd();

    let intra_page = addr - addr_page;
    let page_off_in_mapping = (addr_page - m.start) as u64;
    let file_off = m.file_offset + page_off_in_mapping;

    let alias = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            PAGE,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            file_off as libc::off_t,
        )
    };
    if alias == libc::MAP_FAILED {
        return Err(format!("mmap(MAP_SHARED) alias failed: {}", std::io::Error::last_os_error()));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(patch.as_ptr(), (alias as usize + intra_page) as *mut u8, patch.len());
        libc::munmap(alias, PAGE);
    }
    Ok(())
}

const PROLOGUE: [u8; 13] = [0x55, 0x48, 0x89, 0xe5, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x53];

pub(crate) unsafe fn detour(addr: usize, hook: usize, original: &std::sync::atomic::AtomicUsize) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if std::slice::from_raw_parts(addr as *const u8, PROLOGUE.len()) != PROLOGUE {
        return Err("the function is already patched or changed".into());
    }
    let trampoline = alloc_trampoline().ok_or("mmap failed")?;
    let code = std::slice::from_raw_parts_mut(trampoline as *mut u8, 64);
    code[..PROLOGUE.len()].copy_from_slice(&PROLOGUE);
    write_jmp_r11(addr + PROLOGUE.len(), &mut code[PROLOGUE.len()..PROLOGUE.len() + JMP_R11_LEN]);
    original.store(trampoline, Ordering::Release);
    let mut patch = [0u8; 12];
    write_jmp_rax(hook, &mut patch);
    patch_via_shared_alias(addr, &patch).map_err(|e| {
        original.store(0, Ordering::Release);
        format!("patch failed: {e}")
    })
}
