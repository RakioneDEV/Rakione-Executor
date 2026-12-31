// SPDX-License-Identifier: AGPL-3.0-or-later
use std::path::PathBuf;

fn main() {
    generate_offsets();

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

fn generate_offsets() {
    println!("cargo:rerun-if-changed=offsets.json");
    let text = std::fs::read_to_string("offsets.json").expect("can't read offsets.json");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("offsets.json is not valid JSON");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    for (file, code) in [("sigs_data.rs", sigs(&doc)), ("structs.rs", structs(&doc)), ("values.rs", values(&doc))] {
        std::fs::write(out.join(file), code).expect("can't write generated offsets");
    }
}

fn text<'a>(v: &'a serde_json::Value, what: &str) -> &'a str {
    v.as_str().unwrap_or_else(|| panic!("offsets.json: {what} must be a string"))
}

fn object<'a>(v: &'a serde_json::Value, what: &str) -> &'a serde_json::Map<String, serde_json::Value> {
    v.as_object().unwrap_or_else(|| panic!("offsets.json: {what} must be an object"))
}

fn array<'a>(v: &'a serde_json::Value, what: &str) -> &'a [serde_json::Value] {
    v.as_array().unwrap_or_else(|| panic!("offsets.json: {what} must be a list"))
}

fn hex(v: &serde_json::Value, what: &str) -> u64 {
    let s = text(v, what);
    s.strip_prefix("0x")
        .and_then(|d| u64::from_str_radix(d, 16).ok())
        .unwrap_or_else(|| panic!("offsets.json: {what} must look like \"0x1f\", not \"{s}\""))
}

fn sigs(doc: &serde_json::Value) -> String {
    let inlined: Vec<&str> = array(&doc["inlined"], "inlined").iter().map(|v| text(v, "inlined")).collect();
    let mut code = format!(
        "pub const ROBLOX_VERSION: &str = {:?};\npub const ROBLOX_BUILD_ID: &str = {:?};\npub const INLINED: &[&str] = &{inlined:?};\n",
        text(&doc["version"], "version"),
        text(&doc["build_id"], "build_id"),
    );
    let mut all = String::new();
    for (id, sig) in object(&doc["sigs"], "sigs") {
        let pattern: String = text(&sig["pattern"], id)
            .split_whitespace()
            .map(|t| match t {
                "_" | "??" => "None, ".to_string(),
                t => format!("Some(0x{:02X}), ", u8::from_str_radix(t, 16).unwrap_or_else(|_| panic!("offsets.json: {id}: bad byte {t}"))),
            })
            .collect();
        code += &format!(
            "pub const {id}: Sig = Sig {{ name: {:?}, rva: {:#x}, pattern: &[{pattern}] }}.shipped();\n",
            text(&sig["name"], id),
            hex(&sig["rva"], id),
        );
        all += &format!("&{id}, ");
    }
    code + &format!("pub const ALL: &[&Sig] = &[{all}];\n")
}

fn size_and_align(ty: &str, sizes: &serde_json::Map<String, serde_json::Value>) -> (u64, u64) {
    if ty.starts_with('*') {
        return (8, 8);
    }
    if let Some((item, count)) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')).and_then(|t| t.rsplit_once("; ")) {
        let (size, align) = size_and_align(item, sizes);
        return (size * count.parse::<u64>().expect("offsets.json: bad array length"), align);
    }
    match ty {
        "u8" => (1, 1),
        "u16" => (2, 2),
        "u32" | "i32" => (4, 4),
        "usize" => (8, 8),
        "TValue" => (16, 1),
        "GcHeap" => (sizes["GcHeap"]["size"].as_u64().expect("offsets.json: GcHeap has no size"), 8),
        _ => panic!("offsets.json: unknown field type {ty}"),
    }
}

fn structs(doc: &serde_json::Value) -> String {
    let all = object(&doc["structs"], "structs");
    let (mut code, mut checks) = (String::new(), String::new());
    for (name, def) in all {
        let size = def["size"].as_u64().unwrap_or_else(|| panic!("offsets.json: {name} has no size"));
        let mut fields: Vec<(u64, &str, &str)> = array(&def["fields"], name)
            .iter()
            .map(|f| {
                let at = f[2].as_u64().unwrap_or_else(|| panic!("offsets.json: {name}: a field has no offset"));
                (at, text(&f[0], name), text(&f[1], name))
            })
            .collect();
        fields.sort_by_key(|f| f.0);
        code += &format!("#[repr(C)]\npub struct {name} {{\n");
        let (mut end, mut pads) = (0, 0);
        for (at, field, ty) in fields {
            let (len, align) = size_and_align(ty, all);
            assert!(at >= end, "offsets.json: {name}.{field} at {at} overlaps the field before it");
            assert!(at % align == 0, "offsets.json: {name}.{field} at {at} is not aligned to {align}");
            if at > end {
                code += &format!("    pub _pad{pads}: [u8; {}],\n", at - end);
                pads += 1;
            }
            code += &format!("    pub {field}: {ty},\n");
            checks += &format!("    assert!(core::mem::offset_of!({name}, {field}) == {at});\n");
            end = at + len;
        }
        assert!(size >= end, "offsets.json: {name} is {size} bytes but its fields need {end}");
        if size > end {
            code += &format!("    pub _pad{pads}: [u8; {}],\n", size - end);
        }
        code += "}\n";
        checks += &format!("    assert!(core::mem::size_of::<{name}>() == {size});\n");
    }
    code + &format!("const _: () = {{\n{checks}}};\n")
}

fn values(doc: &serde_json::Value) -> String {
    let mut code = String::new();
    for (name, v) in object(&doc["rvas"], "rvas") {
        code += &format!("pub const RVA_{}: usize = {:#x};\n", name.to_uppercase(), hex(v, name));
    }
    for (name, v) in object(&doc["values"], "values") {
        let upper = name.to_uppercase();
        let ty = if name.starts_with("op_") || name.starts_with("tt_") || name.starts_with("type_id_") || name.starts_with("slot_cache") { "u32" } else { "usize" };
        if name.ends_with("_bytes") {
            let items: Vec<String> = text(v, name)
                .split_whitespace()
                .map(|t| format!("0x{:02X}", u8::from_str_radix(t, 16).unwrap_or_else(|_| panic!("offsets.json: {name}: bad byte {t}"))))
                .collect();
            code += &format!("pub const {upper}: [u8; {}] = [{}];\n", items.len(), items.join(", "));
            continue;
        }
        match v.as_array() {
            Some(list) => {
                let items: Vec<String> = list.iter().map(|i| format!("{:#x}", hex(i, name))).collect();
                code += &format!("pub const {upper}: [{ty}; {}] = [{}];\n", items.len(), items.join(", "));
            }
            None => code += &format!("pub const {upper}: {ty} = {:#x};\n", hex(v, name)),
        }
    }
    code
}
