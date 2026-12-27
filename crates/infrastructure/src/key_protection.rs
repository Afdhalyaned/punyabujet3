//! Protects the key of a profile with the Windows account of the user.
//!
//! Another Windows account, or the same files on another computer, cannot open the profile.

use logic::AppError;

/// Wraps and unwraps keys.
pub trait KeyProtection: Send {
    /// Returns a form of the key that is safe to store.
    ///
    /// # Errors
    /// Fails when the operating system refuses.
    fn protect(&self, key: &[u8]) -> Result<Vec<u8>, AppError>;
    /// Returns the original key.
    ///
    /// # Errors
    /// Fails when the key belongs to another user or computer.
    fn unprotect(&self, stored: &[u8]) -> Result<Vec<u8>, AppError>;
}

/// Uses the data protection built into Windows (DPAPI).
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKeyProtection;

#[cfg(windows)]
#[allow(unsafe_code, reason = "the Windows API can only be called this way")]
mod windows {
    //! The only place that calls Windows directly.

    use super::{AppError, KeyProtection, WindowsKeyProtection};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

    impl KeyProtection for WindowsKeyProtection {
        /// Encrypts the key so that only this Windows account can read it.
        fn protect(&self, key: &[u8]) -> Result<Vec<u8>, AppError> {
            run(key, true)
        }

        /// Decrypts a key that this Windows account protected.
        fn unprotect(&self, stored: &[u8]) -> Result<Vec<u8>, AppError> {
            run(stored, false)
        }
    }

    /// Calls Windows and copies its answer into memory that Rust manages.
    fn run(input: &[u8], is_protecting: bool) -> Result<Vec<u8>, AppError> {
        let source = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: both blobs live for the whole call, and Windows only reads the source.
        let is_done = unsafe {
            if is_protecting {
                CryptProtectData(&source, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                CryptUnprotectData(&source, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            }
        };
        if is_done == 0 || output.pbData.is_null() {
            return Err(AppError::with_hint("key_unavailable", std::io::Error::last_os_error()));
        }
        // SAFETY: Windows reported success, so the pointer holds exactly `cbData` bytes,
        // and the documentation asks the caller to free it with `LocalFree`.
        unsafe {
            let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(result)
        }
    }
}

/// Stores keys as they are. For development and tests on computers without Windows only.
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, Default)]
pub struct DevelopmentKeyProtection;

#[cfg(not(windows))]
impl KeyProtection for DevelopmentKeyProtection {
    /// Returns the key unchanged.
    fn protect(&self, key: &[u8]) -> Result<Vec<u8>, AppError> {
        Ok(key.to_vec())
    }

    /// Returns the key unchanged.
    fn unprotect(&self, stored: &[u8]) -> Result<Vec<u8>, AppError> {
        Ok(stored.to_vec())
    }
}

/// Returns the protection for the computer the app runs on.
pub fn platform_key_protection() -> Box<dyn KeyProtection> {
    #[cfg(windows)]
    return Box::new(WindowsKeyProtection);
    #[cfg(not(windows))]
    return Box::new(DevelopmentKeyProtection);
}
