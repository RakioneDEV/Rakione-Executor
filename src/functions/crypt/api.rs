// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::luau::stack::{lua_arg_bytes, lua_arg_string, lua_push_nil, lua_push_string};
use crate::core::luau::vm;
use crate::functions::compat::{bad_argument, number_arg};

pub(super) fn rand_bytes(n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    }
    buf
}

fn digest(data: &[u8], algo: &str) -> Option<Vec<u8>> {
    use sha2::Digest;
    fn d<H: Digest>(data: &[u8]) -> Vec<u8> {
        H::digest(data).to_vec()
    }
    Some(match algo.to_ascii_lowercase().as_str() {
        "md5" => d::<md5::Md5>(data),
        "sha1" => d::<sha1::Sha1>(data),
        "sha224" => d::<sha2::Sha224>(data),
        "sha256" => d::<sha2::Sha256>(data),
        "sha384" => d::<sha2::Sha384>(data),
        "sha512" => d::<sha2::Sha512>(data),
        "sha3-224" => d::<sha3::Sha3_224>(data),
        "sha3-256" => d::<sha3::Sha3_256>(data),
        "sha3-384" => d::<sha3::Sha3_384>(data),
        "sha3-512" => d::<sha3::Sha3_512>(data),
        _ => return None,
    })
}

fn hmac_digest(key: &[u8], data: &[u8], algo: &str) -> Option<Vec<u8>> {
    use hmac::{Mac, SimpleHmac};
    fn m<H: sha2::Digest + hmac::digest::core_api::BlockSizeUser>(key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
        let mut mac = <SimpleHmac<H> as Mac>::new_from_slice(key).ok()?;
        mac.update(data);
        Some(mac.finalize().into_bytes().to_vec())
    }
    match algo.to_ascii_lowercase().as_str() {
        "md5" => m::<md5::Md5>(key, data),
        "sha1" => m::<sha1::Sha1>(key, data),
        "sha224" => m::<sha2::Sha224>(key, data),
        "sha256" => m::<sha2::Sha256>(key, data),
        "sha384" => m::<sha2::Sha384>(key, data),
        "sha512" => m::<sha2::Sha512>(key, data),
        "sha3-224" => m::<sha3::Sha3_224>(key, data),
        "sha3-256" => m::<sha3::Sha3_256>(key, data),
        "sha3-384" => m::<sha3::Sha3_384>(key, data),
        "sha3-512" => m::<sha3::Sha3_512>(key, data),
        _ => None,
    }
}

pub(crate) fn hash_hex(data: &[u8], algo: &str) -> Option<String> {
    Some(digest(data, algo)?.iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) extern "C" fn rk_crypt_hmac(l: usize) -> i32 {
    use base64::Engine;
    let key = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    let data = unsafe { lua_arg_bytes(l, 1) }.unwrap_or_default();
    let algo = unsafe { lua_arg_string(l, 2) }.unwrap_or_else(|| "sha256".into());
    match hmac_digest(&key, &data, &algo) {
        Some(mac) => {
            let out = base64::engine::general_purpose::STANDARD.encode(mac);
            unsafe { lua_push_string(l, out.as_bytes()) };
        }
        None => unsafe { lua_push_nil(l) },
    }
    1
}

unsafe fn length_arg(l: usize, function: &str) -> Result<usize, String> {
    if matches!(vm::type_tag(l, 1), None | Some(0)) {
        return Ok(16);
    }
    let n = number_arg(l).ok_or_else(|| bad_argument(l, function, "number"))?;
    if n >= 0.0 {
        Ok((n as usize).min(1 << 20))
    } else {
        Err(format!("invalid argument #1 to '{function}' (length must be non-negative)"))
    }
}

pub(crate) extern "C" fn rk_crypt_b64encode(l: usize) -> i32 {
    use base64::Engine;
    let data = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    let out = base64::engine::general_purpose::STANDARD.encode(data);
    unsafe { lua_push_string(l, out.as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_crypt_b64decode(l: usize) -> i32 {
    use base64::Engine;
    let data = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    match base64::engine::general_purpose::STANDARD.decode(data.trim()) {
        Ok(out) => unsafe { lua_push_string(l, &out) },
        Err(_) => unsafe { lua_push_string(l, b"") },
    }
    1
}

pub(crate) extern "C" fn rk_crypt_hash(l: usize) -> i32 {
    let data = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    let algo = unsafe { lua_arg_string(l, 1) }.unwrap_or_else(|| "sha256".into());
    match hash_hex(&data, &algo) {
        Some(h) => unsafe { lua_push_string(l, h.as_bytes()) },
        None => unsafe { lua_push_nil(l) },
    }
    1
}

pub(crate) extern "C" fn rk_crypt_generatebytes(l: usize) -> i32 {
    use base64::Engine;
    let n = match unsafe { length_arg(l, "generatebytes") } {
        Ok(n) => n,
        Err(e) => return unsafe { vm::raise(l, &e) },
    };
    let out = base64::engine::general_purpose::STANDARD.encode(rand_bytes(n));
    unsafe { lua_push_string(l, out.as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_crypt_generatekey(l: usize) -> i32 {
    use base64::Engine;
    let out = base64::engine::general_purpose::STANDARD.encode(rand_bytes(32));
    unsafe { lua_push_string(l, out.as_bytes()) };
    1
}

pub(crate) extern "C" fn rk_crypt_random(l: usize) -> i32 {
    let n = match unsafe { length_arg(l, "random") } {
        Ok(n) => n,
        Err(e) => return unsafe { vm::raise(l, &e) },
    };
    let out = rand_bytes(n);
    unsafe { lua_push_string(l, &out) };
    1
}

pub(crate) extern "C" fn rk_crypt_lz4compress(l: usize) -> i32 {
    let data = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    unsafe { lua_push_string(l, &crate::functions::crypt::lz4::compress(&data)) };
    1
}

pub(crate) extern "C" fn rk_crypt_lz4decompress(l: usize) -> i32 {
    let data = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    match crate::functions::crypt::lz4::decompress(&data) {
        Some(out) => unsafe { lua_push_string(l, &out) },
        None => unsafe { lua_push_string(l, b"") },
    }
    1
}

extern "C" fn rk_crypt_passthrough(l: usize) -> i32 {
    match unsafe { lua_arg_bytes(l, 0) } {
        Some(d) => unsafe { lua_push_string(l, &d) },
        None => unsafe { lua_push_string(l, b"") },
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn hmac_and_hash_vectors() {
        let mac = hmac_digest(b"Jefe", b"what do ya want for nothing?", "sha256").unwrap();
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(mac),
            "W9zBRr9gdU5qBCQmCJV1x1oAPwidJzmDnexYuWTsOEM="
        );
        assert_eq!(hash_hex(b"abc", "sha224").unwrap(), "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7");
        assert_eq!(
            hash_hex(b"abc", "SHA3-256").unwrap(),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
        );
        assert!(hash_hex(b"abc", "debunc").is_none());
    }
}
