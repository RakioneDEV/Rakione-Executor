// SPDX-License-Identifier: AGPL-3.0-or-later
pub struct Sig {
    pub name: &'static str,
    pub rva: usize,
    pub pattern: &'static [Option<u8>],
}

impl Sig {
    const fn shipped(self) -> Self {
        if crate::core::logging::PUBLIC { Self { name: "", rva: 0, pattern: self.pattern } } else { self }
    }
}

include!(concat!(env!("OUT_DIR"), "/sigs_data.rs"));

pub fn build_id(image: &[u8]) -> Option<String> {
    const PT_NOTE: usize = 4;
    const NT_GNU_BUILD_ID: usize = 3;
    let int = |at: usize, len: usize| {
        let bytes = image.get(at..at.checked_add(len)?)?;
        Some(bytes.iter().rev().fold(0usize, |n, b| n << 8 | *b as usize))
    };
    if !image.starts_with(b"\x7fELF\x02") {
        return None;
    }
    let (table, entry, count) = (int(0x20, 8)?, int(0x36, 2)?, int(0x38, 2)?);
    for i in 0..count {
        let header = table.checked_add(i * entry)?;
        if int(header, 4)? != PT_NOTE {
            continue;
        }
        let mut note = int(header.checked_add(0x10)?, 8)?;
        let end = note.checked_add(int(header.checked_add(0x28)?, 8)?)?;
        while note.checked_add(12)? <= end {
            let (name_len, desc_len, kind) = (int(note, 4)?, int(note + 4, 4)?, int(note + 8, 4)?);
            let desc = note + 12 + name_len.next_multiple_of(4);
            if kind == NT_GNU_BUILD_ID && image.get(note + 12..note + 16)? == b"GNU\0" {
                let id = image.get(desc..desc.checked_add(desc_len)?)?;
                return Some(id.iter().map(|b| format!("{b:02x}")).collect());
            }
            note = desc + desc_len.next_multiple_of(4);
        }
    }
    None
}

pub fn find(hay: &[u8], sig: &Sig) -> Option<usize> {
    let p = sig.pattern;
    let (mut run_off, mut run): (usize, Vec<u8>) = (0, Vec::new());
    let mut off = 0;
    for part in p.split(|b| b.is_none()) {
        if part.len() > run.len() {
            run_off = off;
            run = part.iter().flatten().copied().collect();
        }
        off += part.len() + 1;
    }
    if run.is_empty() {
        return None;
    }
    let mut hit = None;
    let mut from = 0;
    while from < hay.len() {
        let rest = &hay[from..];
        let at = unsafe { libc::memmem(rest.as_ptr().cast(), rest.len(), run.as_ptr().cast(), run.len()) };
        if at.is_null() {
            break;
        }
        let i = at as usize - hay.as_ptr() as usize;
        from = i + 1;
        let Some(w) = i.checked_sub(run_off).and_then(|start| hay.get(start..start + p.len())) else {
            continue;
        };
        if p.iter().zip(w).all(|(a, b)| a.map_or(true, |a| a == *b)) {
            if hit.is_some() {
                return None;
            }
            hit = Some(i - run_off);
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::{find, Sig};

    fn at(hay: &[u8], pattern: &'static [Option<u8>]) -> Option<usize> {
        find(hay, &Sig { name: "test", rva: 0, pattern })
    }

    #[test]
    fn finds_only_unique_matches() {
        const P: &[Option<u8>] = &[Some(1), None, Some(2), Some(3), None];
        assert_eq!(at(&[9, 1, 7, 2, 3, 8], P), Some(1));
        assert_eq!(at(&[1, 7, 2, 3, 8], P), Some(0));
        assert_eq!(at(&[9, 9, 7, 2, 3, 8], P), None);
        assert_eq!(at(&[2, 3, 8, 8, 8], P), None);
        assert_eq!(at(&[9, 1, 7, 2, 3], P), None);
        assert_eq!(at(&[1, 7, 2, 3, 8, 1, 7, 2, 3, 8], P), None);
        assert_eq!(at(&[], P), None);
        assert_eq!(at(&[1, 2], &[None, None]), None);
        assert_eq!(at(&[5, 5, 5], &[Some(5), Some(5)]), None);
    }
}
