//! Honda RWD firmware byte-substitution cipher.
//!
//! The payload is obscured with a simple reversible permutation built from
//! three key bytes:
//!
//! ```text
//! plain  = (((cipher ^ k2) - k0) + k1) & 0xFF
//! ```
//!
//! Because XOR and addition mod 256 are both permutations of 0..255, the
//! mapping is bijective for every possible key.

/// Build decrypt and encrypt translation tables (256 bytes each) for the given key.
pub fn build_cipher_tables(key: &[u8; 3]) -> ([u8; 256], [u8; 256]) {
    let [k0, k1, k2] = *key;

    let mut decrypt = [0u8; 256];
    for c in 0u16..256 {
        decrypt[c as usize] = ((((c as u8) ^ k2).wrapping_sub(k0)).wrapping_add(k1)) as u8;
    }

    let mut encrypt = [0u8; 256];
    for (cipher_byte, &plain_byte) in decrypt.iter().enumerate() {
        encrypt[plain_byte as usize] = cipher_byte as u8;
    }

    (decrypt, encrypt)
}

/// Decrypt a firmware payload in-place using the 3-byte key.
pub fn decrypt_firmware(data: &mut [u8], key: &[u8; 3]) {
    let (decrypt, _) = build_cipher_tables(key);
    for b in data.iter_mut() {
        *b = decrypt[*b as usize];
    }
}

/// Encrypt a firmware payload in-place using the 3-byte key.
pub fn encrypt_firmware(data: &mut [u8], key: &[u8; 3]) {
    let (_, encrypt) = build_cipher_tables(key);
    for b in data.iter_mut() {
        *b = encrypt[*b as usize];
    }
}

/// Decrypt a firmware payload, returning a new buffer.
pub fn decrypt_firmware_to_vec(data: &[u8], key: &[u8; 3]) -> Vec<u8> {
    let (decrypt, _) = build_cipher_tables(key);
    data.iter().map(|&b| decrypt[b as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let key = [0x12, 0x34, 0x56];
        let original: Vec<u8> = (0u8..=255).collect();
        let mut data = original.clone();

        encrypt_firmware(&mut data, &key);
        assert_ne!(data, original, "encryption should change the data");

        decrypt_firmware(&mut data, &key);
        assert_eq!(data, original, "decrypt(encrypt(x)) must equal x");
    }

    #[test]
    fn tables_are_permutations() {
        let key = [0xAB, 0xCD, 0xEF];
        let (decrypt, encrypt) = build_cipher_tables(&key);

        // Every value 0..255 must appear exactly once in each table
        let mut seen_d = [false; 256];
        let mut seen_e = [false; 256];
        for i in 0..256 {
            seen_d[decrypt[i] as usize] = true;
            seen_e[encrypt[i] as usize] = true;
        }
        assert!(seen_d.iter().all(|&x| x));
        assert!(seen_e.iter().all(|&x| x));
    }
}
