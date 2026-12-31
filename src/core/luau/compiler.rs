// SPDX-License-Identifier: AGPL-3.0-or-later
#[repr(C)]
struct CompileOptions {
    optimization_level: i32,
    debug_level: i32,
    type_info_level: i32,
    coverage_level: i32,
    vector_lib: *const core::ffi::c_char,
    vector_ctor: *const core::ffi::c_char,
    vector_type: *const core::ffi::c_char,
    vector_precision: i32,
    mutable_globals: *const *const core::ffi::c_char,
    userdata_types: *const *const core::ffi::c_char,
    libraries_with_known_members: *const *const core::ffi::c_char,
    library_member_type_cb: Option<unsafe extern "C" fn()>,
    library_member_constant_cb: Option<unsafe extern "C" fn()>,
    disabled_builtins: *const *const core::ffi::c_char,
}

unsafe extern "C" {
    fn rakione_luau_compile(
        source: *const core::ffi::c_char,
        size: usize,
        options: *const CompileOptions,
        outsize: *mut usize,
    ) -> *mut core::ffi::c_char;
}

pub fn compile(source: &str) -> Result<Vec<u8>, String> {
    compile_verbatim(with_elevate(source.as_bytes()))
}

fn elevate_prefix() -> String {
    let name = crate::functions::compat::elevate_name();
    format!("if {name} then {name}() end; ")
}

fn with_elevate(source: &[u8]) -> Vec<u8> {
    let mut at = 0;
    for line in source.split_inclusive(|&b| b == b'\n') {
        let text = line.trim_ascii();
        let comment = text.starts_with(b"--") && !text.starts_with(b"--[");
        if !line.ends_with(b"\n") || !(text.is_empty() || comment) {
            break;
        }
        at += line.len();
    }
    let (header, body) = source.split_at(at);
    [header, elevate_prefix().as_bytes(), body].concat()
}

pub fn compile_bytes(source: &[u8]) -> Result<Vec<u8>, String> {
    match std::str::from_utf8(source) {
        Ok(text) => compile(text),
        Err(_) => compile_verbatim(with_elevate(source)),
    }
}

pub fn compile_verbatim(source: impl AsRef<[u8]>) -> Result<Vec<u8>, String> {
    let source = source.as_ref();
    let opts = CompileOptions {
        optimization_level: 1,
        debug_level: 1,
        type_info_level: 0,
        coverage_level: 0,
        vector_lib: std::ptr::null(),
        vector_ctor: std::ptr::null(),
        vector_type: std::ptr::null(),
        vector_precision: 0,
        mutable_globals: std::ptr::null(),
        userdata_types: std::ptr::null(),
        libraries_with_known_members: std::ptr::null(),
        library_member_type_cb: None,
        library_member_constant_cb: None,
        disabled_builtins: std::ptr::null(),
    };
    let mut out_size: usize = 0;
    let blob = unsafe {
        rakione_luau_compile(
            source.as_ptr().cast(),
            source.len(),
            &opts,
            &mut out_size,
        )
    };
    if blob.is_null() || out_size == 0 {
        return Err("rakione_luau_compile returned no data".into());
    }
    let out = unsafe { std::slice::from_raw_parts(blob.cast::<u8>(), out_size) }.to_vec();
    unsafe { libc::free(blob.cast()) };
    if out[0] == 0 {
        let msg = String::from_utf8_lossy(&out[1..]).into_owned();
        return Err(msg);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn prefix_follows_header_comments() {
        let out = super::with_elevate(b"--!optimize 2\n\nreturn 1");
        assert!(out.starts_with(b"--!optimize 2\n\nif "));
        assert!(out.ends_with(b"end; return 1"));
    }

    #[test]
    fn compile_bytes_keeps_high_bytes_in_string_literals() {
        let blob = super::compile_bytes(b"return '\x01\x7f\x80\xff'").unwrap();
        assert!(blob.windows(4).any(|w| w == [1, 127, 128, 255]));
    }
}
