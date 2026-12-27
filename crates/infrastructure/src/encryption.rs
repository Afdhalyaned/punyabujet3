//! Encrypts a whole database with XChaCha20-Poly1305.
//!
//! The file starts with a signature and a random nonce. The profile id is part of the seal,
//! so a file copied into another profile's folder is refused.

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use logic::AppError;

/// Length of a key in bytes.
pub const KEY_LENGTH: usize = 32;
/// Marks the file type and its version.
const SIGNATURE: &[u8] = b"PB3\x01";
/// Length of the nonce in bytes. Long enough to be random for every save.
const NONCE_LENGTH: usize = 24;

/// Creates a new random key.
///
/// # Errors
/// Fails when the operating system has no random source.
pub fn create_key() -> Result<Vec<u8>, AppError> {
    let mut key = vec![0; KEY_LENGTH];
    getrandom::fill(&mut key).map_err(|error| AppError::with_hint("random_unavailable", error))?;
    Ok(key)
}

/// Encrypts data for one profile.
///
/// # Errors
/// Fails when the key has a wrong length or no random source exists.
pub fn encrypt(key: &[u8], profile_id: &str, data: &[u8]) -> Result<Vec<u8>, AppError> {
    let mut nonce = [0; NONCE_LENGTH];
    getrandom::fill(&mut nonce).map_err(|error| AppError::with_hint("random_unavailable", error))?;
    let payload = Payload { msg: data, aad: profile_id.as_bytes() };
    let sealed = open_cipher(key)?.encrypt(&XNonce::from(nonce), payload).map_err(|_| AppError::new("encryption_failed"))?;
    Ok([SIGNATURE, nonce.as_slice(), sealed.as_slice()].concat())
}

/// Decrypts data of one profile.
///
/// # Errors
/// Fails when the file is damaged, was changed, or belongs to another profile or key.
pub fn decrypt(key: &[u8], profile_id: &str, stored: &[u8]) -> Result<Vec<u8>, AppError> {
    let damaged = || AppError::new("database_damaged");
    let rest = stored.strip_prefix(SIGNATURE).ok_or_else(damaged)?;
    let (nonce, sealed) = rest.split_first_chunk::<NONCE_LENGTH>().ok_or_else(damaged)?;
    open_cipher(key)?.decrypt(&XNonce::from(*nonce), Payload { msg: sealed, aad: profile_id.as_bytes() }).map_err(|_| damaged())
}

/// Prepares the cipher for a key.
fn open_cipher(key: &[u8]) -> Result<XChaCha20Poly1305, AppError> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| AppError::new("key_unavailable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the right key, profile and unchanged content open a file.
    #[test]
    fn refuses_anything_but_the_original() {
        let (key, other_key) = (create_key().unwrap(), create_key().unwrap());
        let mut stored = encrypt(&key, "a", b"content").unwrap();
        assert_eq!(decrypt(&key, "a", &stored).unwrap(), b"content");
        assert!(!stored.windows(7).any(|part| part == b"content"));
        assert!(decrypt(&other_key, "a", &stored).is_err());
        assert!(decrypt(&key, "b", &stored).is_err());
        *stored.last_mut().unwrap() ^= 1;
        assert!(decrypt(&key, "a", &stored).is_err());
    }
}
