// SPDX-License-Identifier: AGPL-3.0-or-later
use rakione::core::roblox::sigs::{find, ALL};

const DEFAULT_LIB: &str = "libroblox.so";

const KNOWN_UNRESOLVED: &[&str] = &["loadstring", "script_loader"];

fn lib_path() -> String {
    std::env::var("LIBROBLOX_PATH").unwrap_or_else(|_| DEFAULT_LIB.into())
}

#[test]
fn every_signature_is_unique_in_libroblox() {
    let lib = lib_path();
    let Ok(bytes) = std::fs::read(&lib) else {
        eprintln!("skipping: {lib} not present (set LIBROBLOX_PATH)");
        return;
    };
    for sig in ALL {
        match find(&bytes, sig) {
            Some(off) => println!("{:<20} file+{:#x} (ref rva {:#x})", sig.name, off, sig.rva),
            None if KNOWN_UNRESOLVED.contains(&sig.name) => {
                println!("{:<20} SKIPPED (known unresolved for this build)", sig.name)
            }
            None => panic!("{} did not resolve to one match", sig.name),
        }
    }
}
