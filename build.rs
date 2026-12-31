// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::PathBuf;

fn main() {
    let artifacts = luau0_src::Build::new().build();
    artifacts.print_cargo_metadata();

    let luau_dir = find_luau0_src_luau_dir();
    println!("cargo:rerun-if-changed=src/core/luau/encoder_shim.cpp");
    println!("cargo:rerun-if-changed=src/core/luau/raise_shim.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .warnings(false)
        .include(luau_dir.join("Common/include"))
        .include(luau_dir.join("Bytecode/include"))
        .include(luau_dir.join("Compiler/include"))
        .include(luau_dir.join("Ast/include"))
        .define("LUA_API", "extern \"C\"")
        .file("src/core/luau/encoder_shim.cpp")
        .file("src/core/luau/raise_shim.cpp")
        .compile("rakione_encoder_shim");
}

fn find_luau0_src_luau_dir() -> PathBuf {
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").expect("HOME not set");
            PathBuf::from(home).join(".cargo")
        });
    let registry_src = cargo_home.join("registry").join("src");
    println!("cargo:rerun-if-changed=Cargo.lock");
    let lock = std::fs::read_to_string("Cargo.lock").expect("can't read Cargo.lock");
    let version = lock
        .split_once("name = \"luau0-src\"\nversion = \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .expect("luau0-src is not in Cargo.lock")
        .0;
    let wanted = format!("luau0-src-{version}");
    for registry_dir in std::fs::read_dir(&registry_src)
        .unwrap_or_else(|e| panic!("can't read {}: {e}", registry_src.display()))
        .flatten()
    {
        for crate_dir in std::fs::read_dir(registry_dir.path()).into_iter().flatten().flatten() {
            let name = crate_dir.file_name();
            let name = name.to_string_lossy();
            if name == wanted.as_str() {
                let luau_dir = crate_dir.path().join("luau");
                if luau_dir.is_dir() {
                    return luau_dir;
                }
            }
        }
    }
    panic!("couldn't find {wanted}'s vendored luau/ directory under {}", registry_src.display());
}
