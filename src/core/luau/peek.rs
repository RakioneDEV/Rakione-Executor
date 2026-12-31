// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::offsets::{SIGNAL_HEADER_FIRST, SIGNAL_HEADER_MAGIC, SIGNAL_MAGIC, SIGNAL_NODE_VTABLE_SLOT};
use crate::core::luau::offsets::{RVA_SIGNAL_HEADER_VFUNC};
pub(crate) fn std_string(string: usize) -> Option<Vec<u8>> {
    let head = read_bytes(string, 24)?;
    if head[0] & 1 == 0 {
        return head.get(1..1 + usize::from(head[0] >> 1)).map(<[u8]>::to_vec);
    }
    let word = |r: std::ops::Range<usize>| usize::from_le_bytes(head[r].try_into().unwrap_or_default());
    match word(8..16) {
        0 => Some(Vec::new()),
        n if n < word(0..8) => read_bytes(word(16..24), n),
        _ => None,
    }
}

pub(crate) fn read_bytes(a: usize, len: usize) -> Option<Vec<u8>> {
    if a < 0x10000 {
        return None;
    }
    let mut out = vec![0u8; len];
    let local = libc::iovec { iov_base: out.as_mut_ptr().cast(), iov_len: len };
    let remote = libc::iovec { iov_base: a as *mut libc::c_void, iov_len: len };
    let n = unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) };
    (n == len as isize).then_some(out)
}

pub(crate) fn sig_rd(a: usize) -> Option<usize> {
    if a < 0x10000 {
        return None;
    }
    let mut b = [0u8; 8];
    let local = libc::iovec { iov_base: b.as_mut_ptr().cast(), iov_len: 8 };
    let remote = libc::iovec { iov_base: a as *mut libc::c_void, iov_len: 8 };
    let n = unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) };
    (n == 8).then(|| usize::from_le_bytes(b))
}

pub(crate) fn sig_is_header(h: usize, base: usize) -> bool {
    let (Some(w), Some(head)) = (sig_rd(h + SIGNAL_HEADER_MAGIC), sig_rd(h + SIGNAL_HEADER_FIRST)) else { return false };
    if (w as u32) != SIGNAL_MAGIC as u32 {
        return false;
    }
    sig_rd(head + SIGNAL_NODE_VTABLE_SLOT) == Some(base + RVA_SIGNAL_HEADER_VFUNC)
}
