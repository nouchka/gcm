//! Password encryption compatible with the original GCM (`pyAES.py`).
//!
//! Scheme (format version 1 of `gcm.conf`):
//! - key   = SHA-256(password)                       (AES-256)
//! - input = UTF-8 bytes, PKCS-like padding: n = 16 - len % 16 bytes of value n
//! - mode  = OFB with a random 16-byte IV: K0 = E(IV), Ki = E(K(i-1)), C = P xor K
//! - output = base64(IV || C)

use crate::legacy_aes::encrypt_block;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};
use thiserror::Error;

const BLOCK: usize = 16;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("invalid base64 payload")]
    Base64,
    #[error("ciphertext too short or not block-aligned")]
    Length,
    #[error("padding is invalid")]
    Padding,
    #[error("decrypted text is not valid UTF-8")]
    Utf8,
}

fn password_to_key(password: &str) -> [u8; 32] {
    Sha256::digest(password.as_bytes()).into()
}

/// Keystream generator for OFB mode.
struct Ofb {
    key: [u8; 32],
    state: [u8; BLOCK],
}

impl Ofb {
    fn new(key: [u8; 32], iv: [u8; BLOCK]) -> Self {
        Ofb { key, state: iv }
    }

    /// Advances the keystream and returns the next 16-byte keystream block.
    fn next_block(&mut self) -> [u8; BLOCK] {
        self.state = encrypt_block(&self.state, &self.key);
        self.state
    }
}

/// Encrypts `text` with `password` using a fresh random IV.
pub fn encrypt(password: &str, text: &str) -> String {
    let mut iv = [0u8; BLOCK];
    rand::thread_rng().fill_bytes(&mut iv);
    encrypt_with_iv(password, text, iv)
}

fn encrypt_with_iv(password: &str, text: &str, iv: [u8; BLOCK]) -> String {
    let cipher = password_to_key(password);
    let mut data = text.as_bytes().to_vec();
    let pad = BLOCK - data.len() % BLOCK;
    data.extend(std::iter::repeat(pad as u8).take(pad));

    let mut out = Vec::with_capacity(BLOCK + data.len());
    out.extend_from_slice(&iv);
    let mut ofb = Ofb::new(cipher, iv);
    for chunk in data.chunks(BLOCK) {
        let ks = ofb.next_block();
        out.extend(chunk.iter().zip(ks.iter()).map(|(p, k)| p ^ k));
    }
    B64.encode(out)
}

/// Decrypts a value produced by [`encrypt`] (or by the original GCM).
pub fn decrypt(password: &str, payload: &str) -> Result<String, CryptoError> {
    let raw = B64.decode(payload.trim()).map_err(|_| CryptoError::Base64)?;
    if raw.len() < 2 * BLOCK || raw.len() % BLOCK != 0 {
        return Err(CryptoError::Length);
    }
    let cipher = password_to_key(password);
    let mut iv = [0u8; BLOCK];
    iv.copy_from_slice(&raw[..BLOCK]);

    let mut ofb = Ofb::new(cipher, iv);
    let mut plain = Vec::with_capacity(raw.len() - BLOCK);
    for chunk in raw[BLOCK..].chunks(BLOCK) {
        let ks = ofb.next_block();
        plain.extend(chunk.iter().zip(ks.iter()).map(|(c, k)| c ^ k));
    }

    let pad = *plain.last().ok_or(CryptoError::Length)? as usize;
    if pad == 0 || pad > BLOCK {
        return Err(CryptoError::Padding);
    }
    plain.truncate(plain.len() - pad);
    String::from_utf8(plain).map_err(|_| CryptoError::Utf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Vector {
        key: String,
        plaintext: String,
        ciphertext: String,
    }

    fn vectors() -> Vec<Vector> {
        serde_json::from_str(include_str!("../tests/data/aes_vectors.json")).unwrap()
    }

    #[test]
    fn decrypts_values_produced_by_python_gcm() {
        for v in vectors() {
            assert_eq!(decrypt(&v.key, &v.ciphertext).unwrap(), v.plaintext);
        }
    }

    #[test]
    fn encrypt_roundtrip_and_python_compatible_layout() {
        for v in vectors() {
            let ct = encrypt(&v.key, &v.plaintext);
            assert_eq!(decrypt(&v.key, &ct).unwrap(), v.plaintext);
            // IV (16) + ciphertext padded to a multiple of 16, never less than one block.
            let raw = B64.decode(&ct).unwrap();
            assert_eq!(raw.len(), BLOCK + (v.plaintext.len() / BLOCK + 1) * BLOCK);
        }
    }

    #[test]
    fn wrong_password_does_not_yield_original_text() {
        let ct = encrypt("right", "top secret");
        if let Ok(s) = decrypt("wrong", &ct) {
            assert_ne!(s, "top secret");
        }
    }

    #[test]
    fn rejects_malformed_payloads() {
        assert_eq!(decrypt("k", "not base64!!"), Err(CryptoError::Base64));
        assert_eq!(decrypt("k", &B64.encode([0u8; 10])), Err(CryptoError::Length));
    }
}

