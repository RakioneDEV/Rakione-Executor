// SPDX-License-Identifier: AGPL-3.0-or-later
use rakione::core::roblox::sigs::{build_id, find, ALL, INLINED, ROBLOX_BUILD_ID};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: resig_check <libroblox.so> [--json]");
        return ExitCode::FAILURE;
    };
    let json = args.any(|a| a == "--json");

    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("failed to read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };

    let build = build_id(&bytes);
    let same_build = build.as_deref() == Some(ROBLOX_BUILD_ID);
    if !json {
        let found = build.as_deref().unwrap_or("unknown");
        let note = if same_build { "the supported build" } else { "not the supported build" };
        println!("build ID {found}: {note}\n");
    }

    let mut rows = Vec::new();
    let mut all_ok = true;
    for sig in ALL {
        let status = match find(&bytes, sig) {
            Some(off) if off == sig.rva => Status::Ok(off),
            Some(off) => Status::Moved(off),
            None => Status::Missing,
        };
        all_ok &= match status {
            Status::Ok(_) => true,
            Status::Moved(_) => !same_build,
            Status::Missing => INLINED.contains(&sig.name),
        };
        rows.push((sig.name, sig.rva, status));
    }

    if json {
        print_json(&rows);
    } else {
        print_table(&rows, INLINED);
    }

    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

enum Status {
    Ok(usize),
    Moved(usize),
    Missing,
}

fn print_table(rows: &[(&str, usize, Status)], inlined: &[&str]) {
    let mut missing = Vec::new();
    for (name, rva, status) in rows {
        match status {
            Status::Ok(off) => println!("{name:<24} OK           {off:#x}"),
            Status::Moved(off) => println!("{name:<24} MOVED        {off:#x} (was {rva:#x})"),
            Status::Missing if inlined.contains(name) => println!("{name:<24} INLINED      (expected)"),
            Status::Missing => {
                println!("{name:<24} NOT_FOUND / AMBIGUOUS  (reference rva {rva:#x})");
                missing.push(*name);
            }
        }
    }
    println!();
    if missing.is_empty() {
        println!("no signature needs re-derivation ({} checked).", rows.len());
    } else {
        println!(
            "{}/{} signatures need re-derivation: {}",
            missing.len(),
            rows.len(),
            missing.join(", ")
        );
    }
}

fn print_json(rows: &[(&str, usize, Status)]) {
    print!("[");
    for (i, (name, rva, status)) in rows.iter().enumerate() {
        if i > 0 {
            print!(",");
        }
        let (state, off) = match status {
            Status::Ok(o) => ("ok", *o as i64),
            Status::Moved(o) => ("moved", *o as i64),
            Status::Missing => ("missing", -1),
        };
        print!(r#"{{"name":"{name}","reference_rva":{rva},"status":"{state}","offset":{off}}}"#);
    }
    println!("]");
}
