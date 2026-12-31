// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::sigs::build_id;
use crate::core::roblox::sigs::ALL;
use std::fs;
use crate::core::logging::{log, tell};

pub(crate) struct Image {
    pub(crate) base: usize,
    pub(crate) ranges: Vec<(usize, usize)>,
    pub(crate) found: std::collections::BTreeMap<&'static [Option<u8>], Result<usize, usize>>,
}

pub(super) fn locate_libroblox(base: usize) -> Option<Image> {
    let maps = fs::read_to_string("/proc/self/maps").ok()?;
    let mut image_path: Option<String> = None;
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (lo, hi) = it.next()?.split_once('-')?;
        let (lo, hi) = (usize::from_str_radix(lo, 16).ok()?, usize::from_str_radix(hi, 16).ok()?);
        if lo <= base && base < hi {
            image_path = Some(line.split_whitespace().nth(5).unwrap_or("").to_string());
            break;
        }
    }
    let image_path = image_path?;
    let mut ranges = Vec::new();
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (lo, hi) = it.next()?.split_once('-')?;
        let perms = it.next()?;
        let (lo, hi) = (usize::from_str_radix(lo, 16).ok()?, usize::from_str_radix(hi, 16).ok()?);
        let path = line.split_whitespace().nth(5).unwrap_or("");
        if path != image_path || !perms.starts_with('r') {
            continue;
        }
        ranges.push((lo, hi));
    }
    (!ranges.is_empty()).then_some(Image { base, ranges, found: Default::default() })
}

pub(super) fn is_supported(img: &Image) -> bool {
    use crate::core::roblox::sigs::{ROBLOX_BUILD_ID, ROBLOX_VERSION};
    let id = img.ranges.iter().find(|(lo, hi)| (*lo..*hi).contains(&img.base)).and_then(|&(_, hi)| {
        build_id(unsafe { std::slice::from_raw_parts(img.base as *const u8, hi - img.base) })
    });
    if id.as_deref() == Some(ROBLOX_BUILD_ID) {
        return true;
    }
    tell(&format!(
        "ERROR unsupported Roblox version (build {}). This Rakione is for Roblox {ROBLOX_VERSION} \
         (build {ROBLOX_BUILD_ID}). Nothing was hooked and scripts cannot run; Roblox itself is not affected",
        id.as_deref().unwrap_or("unknown")
    ));
    false
}

pub(crate) fn own_path() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(own_path as *const core::ffi::c_void, &mut info) == 0 || info.dli_fname.is_null() {
            return None;
        }
        let name = std::ffi::CStr::from_ptr(info.dli_fname).to_bytes();
        Some(std::ffi::OsStr::from_bytes(name).into())
    }
}

pub(super) fn log_build_identity() {
    if crate::core::logging::PUBLIC {
        return;
    }
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |b: u8| h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    for sig in ALL {
        sig.name.bytes().for_each(&mut feed);
        sig.rva.to_le_bytes().into_iter().for_each(&mut feed);
        for b in sig.pattern {
            feed(b.unwrap_or(0));
            feed(b.is_some() as u8);
        }
    }
    let path = own_path().map_or_else(|| "?".into(), |p| p.to_string_lossy().into_owned());
    log!(&format!(
        "build: commit {} sig-table hash {h:016x} ({} entries) loaded from {path}",
        option_env!("GITHUB_SHA").unwrap_or("local"),
        ALL.len()
    ));
}

#[cfg(test)]
mod build_id_tests {
    use super::build_id;

    fn image() -> Vec<u8> {
        let mut f = vec![0u8; 0x40 + 56];
        f[..5].copy_from_slice(b"\x7fELF\x02");
        f[0x20] = 0x40;
        f[0x36] = 56;
        f[0x38] = 1;
        let mut notes = Vec::new();
        for (name, desc, kind) in [(&b"Android\0"[..], &[9u8; 3][..], 1u32), (&b"GNU\0"[..], &[0x13, 0x37, 0x00, 0xd9][..], 3)] {
            for n in [name.len() as u32, desc.len() as u32, kind] {
                notes.extend(n.to_le_bytes());
            }
            notes.extend(name);
            notes.extend(desc);
            notes.resize(notes.len().next_multiple_of(4), 0);
        }
        f[0x40] = 4;
        f[0x50] = f.len() as u8;
        f[0x68] = notes.len() as u8;
        f.extend(notes);
        f
    }

    #[test]
    fn found_after_another_note() {
        assert_eq!(build_id(&image()).as_deref(), Some("133700d9"));
    }

    #[test]
    fn damaged_images_have_none() {
        let f = image();
        assert_eq!(build_id(&f[..f.len() - 1]), None);
        assert_eq!(build_id(&f[..0x50]), None);
        assert_eq!(build_id(b"\x7fELF\x01"), None);
        assert_eq!(build_id(&[]), None);
        let mut f = image();
        f[0x20..0x28].fill(0xff);
        assert_eq!(build_id(&f), None);
    }
}
