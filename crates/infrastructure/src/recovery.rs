//! Writes the key of a profile as text a person can copy onto paper, and reads it back.

use crate::encryption::KEY_LENGTH;
use sha2::{Digest, Sha256};

/// Letters of the code. Those that look alike (I, L, O, U) are left out.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Bytes of the checksum, which catch a typing mistake.
const CHECKSUM_LENGTH: usize = 3;
/// Letters per block.
const BLOCK_LENGTH: usize = 4;
/// Bits one letter stands for.
const BITS_PER_LETTER: u32 = 5;

/// Writes a key as blocks of four letters. (FSD 10.2, `get_recovery_code`)
pub fn write_recovery_code(key: &[u8]) -> String {
    let checksum = Sha256::digest(key);
    let (mut buffer, mut bits, mut letters) = (0u32, 0u32, Vec::new());
    for byte in key.iter().chain(&checksum[..CHECKSUM_LENGTH]) {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= BITS_PER_LETTER {
            bits -= BITS_PER_LETTER;
            letters.push(ALPHABET[(buffer >> bits & 31) as usize]);
            buffer &= (1 << bits) - 1;
        }
    }
    letters.chunks(BLOCK_LENGTH).map(|block| String::from_utf8_lossy(block).into_owned()).collect::<Vec<_>>().join("-")
}

/// Reads a code back, or `None` when a letter is wrong or missing.
///
/// Rules: spaces, dashes and letter case do not matter, and look-alikes are taken for the digit.
pub fn read_recovery_code(text: &str) -> Option<Vec<u8>> {
    let (mut buffer, mut bits, mut bytes) = (0u32, 0u32, Vec::new());
    for letter in text.chars().filter(|letter| !letter.is_whitespace() && *letter != '-') {
        let letter = match letter.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        let value = ALPHABET.iter().position(|known| char::from(*known) == letter)?;
        buffer = (buffer << BITS_PER_LETTER) | value as u32;
        bits += BITS_PER_LETTER;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits & 255) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    let (key, checksum) = bytes.split_at_checked(KEY_LENGTH)?;
    (checksum == &Sha256::digest(key)[..CHECKSUM_LENGTH]).then(|| key.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A code survives sloppy typing, but not a wrong letter.
    #[test]
    fn reads_its_own_codes_only() {
        let key: Vec<u8> = (0..32).map(|number| number * 7).collect();
        let code = write_recovery_code(&key);
        assert_eq!((code.len(), read_recovery_code(&code)), (69, Some(key.clone())));
        assert_eq!(read_recovery_code(&code.to_lowercase().replace('-', " ")), Some(key));
        let wrong = if code.starts_with('0') { code.replacen('0', "1", 1) } else { format!("0{}", &code[1..]) };
        assert_eq!(read_recovery_code(&wrong), None);
        assert_eq!(read_recovery_code("ABCD"), None);
    }
}
