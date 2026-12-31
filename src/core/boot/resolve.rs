// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::roblox::sigs::{find, Sig, ALL};
use std::time::Instant;
use crate::core::boot::image::Image;
use crate::core::logging::log;

pub(crate) fn resolve_one(img: &Image, sig: &Sig) -> Result<usize, usize> {
    if let Some(found) = img.found.get(sig.pattern) {
        return *found;
    }
    let mut hits = Vec::new();
    for &(lo, hi) in &img.ranges {
        let hay = unsafe { std::slice::from_raw_parts(lo as *const u8, hi - lo) };
        if let Some(off) = find(hay, sig) {
            hits.push(lo + off);
        }
    }
    match hits.as_slice() {
        [addr] => Ok(*addr),
        n => Err(n.len()),
    }
}

pub(super) fn resolve_all(img: &mut Image) {
    let start = Instant::now();
    for sig in ALL {
        let found = resolve_one(img, sig);
        img.found.insert(sig.pattern, found);
        match found {
            Ok(addr) => {
                let rva = addr - img.base;
                if rva != sig.rva {
                    log!(&format!(
                        "{:<20} {:#x} (rva {rva:#x}, REFERENCE MISMATCH vs {:#x})",
                        sig.name, addr, sig.rva
                    ));
                } else {
                    log!(&format!("{:<20} {:#x} (rva {rva:#x})", sig.name, addr));
                }
            }
            Err(0) => {
                log!(&format!("{:<20} NOT FOUND", sig.name));
            }
            Err(n) => {
                log!(&format!("{:<20} AMBIGUOUS ({n} hits)", sig.name));
            }
        }
    }
    log!(&format!(
        "sigs: {} of {} resolved in {} ms",
        img.found.values().filter(|r| r.is_ok()).count(),
        ALL.len(),
        start.elapsed().as_millis()
    ));
}
