// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::core::logging::log;
use crate::core::luau::stack::{lua_arg_bytes, lua_arg_string, lua_push_string};
use crate::functions::crypt::api::rand_bytes;

fn aes256_key(key: &str) -> [u8; 32] {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    if let Ok(d) = base64::engine::general_purpose::STANDARD.decode(key.trim()) {
        if d.len() == 32 {
            let mut k = [0u8; 32];
            k.copy_from_slice(&d);
            return k;
        }
    }
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    h.finalize().into()
}

fn aes256_cbc_encrypt(data: &[u8], key: &[u8; 32], iv: &[u8; 16]) -> Vec<u8> {
    use aes::cipher::{BlockEncryptMut, KeyIvInit};
    type Enc = cbc::Encryptor<aes::Aes256>;
    Enc::new(key.into(), iv.into()).encrypt_padded_vec_mut::<aes::cipher::block_padding::Pkcs7>(data)
}

fn aes256_cbc_decrypt(data: &[u8], key: &[u8; 32], iv: &[u8; 16]) -> Option<Vec<u8>> {
    use aes::cipher::{BlockDecryptMut, KeyIvInit};
    type Dec = cbc::Decryptor<aes::Aes256>;
    Dec::new(key.into(), iv.into())
        .decrypt_padded_vec_mut::<aes::cipher::block_padding::Pkcs7>(data)
        .ok()
}

fn aes256_ctr(data: &[u8], key: &[u8; 32], iv: &[u8; 16]) -> Vec<u8> {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
    let c = aes::Aes256::new(key.into());
    let mut ctr = u128::from_be_bytes(*iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut b = GenericArray::clone_from_slice(&ctr.to_be_bytes());
        c.encrypt_block(&mut b);
        out.extend(chunk.iter().zip(b.iter()).map(|(x, k)| x ^ k));
        ctr = ctr.wrapping_add(1);
    }
    out
}

fn is_ctr(mode: &Option<String>) -> bool {
    mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("ctr"))
}

pub(crate) extern "C" fn rk_crypt_encrypt(l: usize) -> i32 {
    use base64::Engine;
    let data = unsafe { lua_arg_bytes(l, 0) }.unwrap_or_default();
    let key_s = unsafe { lua_arg_string(l, 1) }.unwrap_or_default();
    let iv_arg = unsafe { lua_arg_string(l, 2) };
    let mode = unsafe { lua_arg_string(l, 3) };
    let key = aes256_key(&key_s);
    let mut iv = [0u8; 16];
    let iv_generated = iv_arg.is_none();
    if let Some(iv_b64) = iv_arg {
        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(iv_b64) {
            let n = decoded.len().min(16);
            iv[..n].copy_from_slice(&decoded[..n]);
        }
    } else {
        let r = rand_bytes(16);
        iv.copy_from_slice(&r);
    }
    let ct = if is_ctr(&mode) { aes256_ctr(&data, &key, &iv) } else { aes256_cbc_encrypt(&data, &key, &iv) };
    let ct_b64 = base64::engine::general_purpose::STANDARD.encode(ct);
    let iv_b64 = base64::engine::general_purpose::STANDARD.encode(iv);
    log!(&format!(
        "crypt.encrypt: {} bytes -> {} b64 bytes (iv {})",
        data.len(),
        ct_b64.len(),
        if iv_generated { "generated" } else { "given" }
    ));
    unsafe {
        lua_push_string(l, ct_b64.as_bytes());
        lua_push_string(l, iv_b64.as_bytes());
    }
    2
}

pub(crate) extern "C" fn rk_crypt_decrypt(l: usize) -> i32 {
    use base64::Engine;
    let data_b64 = unsafe { lua_arg_string(l, 0) }.unwrap_or_default();
    let key_s = unsafe { lua_arg_string(l, 1) }.unwrap_or_default();
    let iv_b64 = unsafe { lua_arg_string(l, 2) }.unwrap_or_default();
    let mode = unsafe { lua_arg_string(l, 3) };
    let key = aes256_key(&key_s);
    let mut iv = [0u8; 16];
    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(&iv_b64) {
        let n = decoded.len().min(16);
        iv[..n].copy_from_slice(&decoded[..n]);
    }
    let out = base64::engine::general_purpose::STANDARD
        .decode(&data_b64)
        .ok()
        .and_then(|ct| if is_ctr(&mode) { Some(aes256_ctr(&ct, &key, &iv)) } else { aes256_cbc_decrypt(&ct, &key, &iv) })
        .unwrap_or_default();
    log!(&format!("crypt.decrypt: {} b64 bytes -> {} bytes", data_b64.len(), out.len()));
    unsafe { lua_push_string(l, &out) };
    1
}
