//! Encrypted configuration export/import.
//!
//! Format (all integers little-endian):
//!   magic "MIMONCFG" (8) | version (1) | kdf id (1) |
//!   m_cost KiB (4) | t_cost (4) | p_cost (4) |
//!   salt (16) | nonce (24) | ciphertext + tag
//!
//! Key derivation: Argon2id (memory-hard). Encryption: XChaCha20-Poly1305
//! (192-bit random nonce, 256-bit key). The whole header is authenticated as
//! AEAD associated data, so parameters/salt/nonce cannot be tampered with.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use getrandom::getrandom;
use zeroize::Zeroize;

const MAGIC: &[u8; 8] = b"MIMONCFG";
const VERSION: u8 = 1;
const KDF_ARGON2ID: u8 = 1;
const M_COST_KIB: u32 = 64 * 1024; // 64 MiB
const T_COST: u32 = 3;
const P_COST: u32 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 8 + 1 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;

/// Minimum passphrase length enforced by the UI and the backend.
pub const MIN_PASSPHRASE_LEN: usize = 12;

fn derive_key(
    passphrase: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<[u8; 32], String> {
    let params = Params::new(m_cost, t_cost, p_cost, Some(32))
        .map_err(|e| format!("KDF 参数错误: {e}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| format!("密钥派生失败: {e}"))?;
    Ok(key)
}

pub fn validate_passphrase(passphrase: &str) -> Result<(), String> {
    if passphrase.chars().count() < MIN_PASSPHRASE_LEN {
        return Err(format!("口令至少需要 {MIN_PASSPHRASE_LEN} 位"));
    }
    Ok(())
}

pub fn encrypt(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    validate_passphrase(passphrase)?;
    encrypt_with_params(plaintext, passphrase, M_COST_KIB, T_COST)
}

/// Same container format as `encrypt`, with caller-chosen Argon2id cost
/// parameters (used by short-lived offline QR payloads with 6-digit PINs).
pub fn encrypt_with_params(
    plaintext: &[u8],
    passphrase: &str,
    m_cost_kib: u32,
    t_cost: u32,
) -> Result<Vec<u8>, String> {
    if !(8 * 1024..=256 * 1024).contains(&m_cost_kib) || !(1..=10).contains(&t_cost) {
        return Err("KDF 参数超出允许范围".to_string());
    }
    let mut salt = [0u8; SALT_LEN];
    getrandom(&mut salt).map_err(|e| format!("随机数生成失败: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom(&mut nonce_bytes).map_err(|e| format!("随机数生成失败: {e}"))?;
    let nonce = *XNonce::from_slice(&nonce_bytes);

    let mut key = derive_key(passphrase, &salt, m_cost_kib, t_cost, P_COST)?;
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&key));

    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(VERSION);
    header.push(KDF_ARGON2ID);
    header.extend_from_slice(&m_cost_kib.to_le_bytes());
    header.extend_from_slice(&t_cost.to_le_bytes());
    header.extend_from_slice(&P_COST.to_le_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);

    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .map_err(|_| "加密失败".to_string())?;

    key.zeroize();

    let mut out = header;
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if blob.len() < HEADER_LEN + 16 {
        return Err("文件不完整或格式不正确".to_string());
    }
    if &blob[0..8] != MAGIC {
        return Err("不是 mi-monitor 加密配置文件".to_string());
    }
    if blob[8] != VERSION {
        return Err(format!("不支持的文件版本: {}", blob[8]));
    }
    if blob[9] != KDF_ARGON2ID {
        return Err("不支持的密钥派生算法".to_string());
    }

    let m_cost = u32::from_le_bytes(blob[10..14].try_into().unwrap());
    let t_cost = u32::from_le_bytes(blob[14..18].try_into().unwrap());
    let p_cost = u32::from_le_bytes(blob[18..22].try_into().unwrap());

    // Bound KDF parameters so a crafted file cannot exhaust memory/CPU.
    if !(8 * 1024..=256 * 1024).contains(&m_cost)
        || !(1..=10).contains(&t_cost)
        || !(1..=4).contains(&p_cost)
    {
        return Err("文件中的 KDF 参数不合法".to_string());
    }

    let salt = &blob[22..22 + SALT_LEN];
    let nonce_bytes = &blob[22 + SALT_LEN..HEADER_LEN];
    let header = &blob[..HEADER_LEN];
    let ciphertext = &blob[HEADER_LEN..];

    let mut key = derive_key(passphrase, salt, m_cost, t_cost, p_cost)?;
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&key));
    let nonce = XNonce::from_slice(nonce_bytes);

    let plaintext = cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad: header,
            },
        )
        .map_err(|_| "解密失败：口令错误或文件已被篡改".to_string());

    key.zeroize();
    plaintext
}


/// Raw-key container magic (no KDF; key is a 256-bit random secret shared out of band).
const RAW_MAGIC: &[u8; 8] = b"MIMONK01";

/// Encrypt with a raw 32-byte key (XChaCha20-Poly1305). Layout:
/// "MIMONK01" (8) | nonce (24) | ciphertext + tag. Header is AEAD associated data.
pub fn encrypt_raw_key(plaintext: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom(&mut nonce_bytes).map_err(|e| format!("随机数生成失败: {e}"))?;
    let nonce = *XNonce::from_slice(&nonce_bytes);
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));

    let mut header = Vec::with_capacity(NONCE_LEN + 8);
    header.extend_from_slice(RAW_MAGIC);
    header.extend_from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .map_err(|_| "加密失败".to_string())?;

    header.extend_from_slice(&ciphertext);
    Ok(header)
}

pub fn decrypt_raw_key(blob: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    if blob.len() < 8 + NONCE_LEN + 16 || &blob[0..8] != RAW_MAGIC {
        return Err("不是有效的局域网配置数据包".to_string());
    }
    let nonce_bytes = &blob[8..8 + NONCE_LEN];
    let nonce = XNonce::from_slice(nonce_bytes);
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &blob[8 + NONCE_LEN..],
                aad: &blob[..8 + NONCE_LEN],
            },
        )
        .map_err(|_| "解密失败：数据被篡改或链接密钥不匹配".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASS: &str = "correct horse battery staple";

    #[test]
    fn round_trip() {
        let plaintext = br#"{"ak":"abc","sk":"def","region":"cn-hangzhou"}"#;
        let blob = encrypt(plaintext, PASS).unwrap();
        assert_eq!(&blob[..8], MAGIC);
        let out = decrypt(&blob, PASS).unwrap();
        assert_eq!(out, plaintext);
    }

    #[test]
    fn wrong_passphrase_fails() {
        let blob = encrypt(b"secret", PASS).unwrap();
        assert!(decrypt(&blob, "wrong password 123").is_err());
    }

    #[test]
    fn tampering_fails() {
        let mut blob = encrypt(b"secret", PASS).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;
        assert!(decrypt(&blob, PASS).is_err());
    }

    #[test]
    fn header_tampering_fails() {
        let mut blob = encrypt(b"secret", PASS).unwrap();
        blob[12] ^= 0x01; // m_cost
        assert!(decrypt(&blob, PASS).is_err());
    }

#[test]
    fn raw_key_round_trip_and_tamper() {
        let key = [7u8; 32];
        let blob = encrypt_raw_key(b"secret payload", &key).unwrap();
        assert_eq!(&blob[..8], RAW_MAGIC);
        assert_eq!(decrypt_raw_key(&blob, &key).unwrap(), b"secret payload");
        let wrong = [8u8; 32];
        assert!(decrypt_raw_key(&blob, &wrong).is_err());
        let mut tampered = blob.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x40;
        assert!(decrypt_raw_key(&tampered, &key).is_err());
        let mut bad_magic = blob.clone();
        bad_magic[0] = b'X';
        assert!(decrypt_raw_key(&bad_magic, &key).is_err());
    }

    #[test]
    fn custom_cost_encrypt_decrypt_round_trip() {
        let blob = encrypt_with_params(b"pin protected", "482910", 32 * 1024, 3).unwrap();
        assert_eq!(decrypt(&blob, "482910").unwrap(), b"pin protected");
        assert!(decrypt(&blob, "482911").is_err());
        assert!(encrypt_with_params(b"x", "pw", 1024, 1).is_err());
    }

    #[test]
    fn short_passphrase_rejected() {
        assert!(encrypt(b"secret", "short").is_err());
    }
}
