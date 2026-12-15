//! Honda RWD firmware byte-substitution cipher.
//!
//! plain = (((cipher ^ k2) - k0) + k1) & 0xFF

/// Build decrypt and encrypt translation tables for the given key.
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

/// Decrypt a firmware payload in-place.
pub fn decrypt_firmware(data: &mut [u8], key: &[u8; 3]) {
    let (decrypt, _) = build_cipher_tables(key);
    for b in data.iter_mut() {
        *b = decrypt[*b as usize];
    }
}

/// Encrypt a firmware payload in-place.
pub fn encrypt_firmware(data: &mut [u8], key: &[u8; 3]) {
    let (_, encrypt) = build_cipher_tables(key);
    for b in data.iter_mut() {
        *b = encrypt[*b as usize];
    }
}
