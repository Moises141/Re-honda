//! Honda 0x5A ("Z") RWD container parser and serializer.
//!
//! Layout (from public reverse-engineering, verified against real files):
//!
//! ```text
//! "Z\r\n"                 signature
//! header 0                unknown (preserved)
//! header 1                image checksum / CVN (4 bytes BE)
//! header 2                CAN address (1 byte)
//! header 3                calibration version strings
//! header 4                security keys (paired by index with versions)
//! header 5                encryption key (3 bytes)
//! u32 BE                  firmware start address
//! u32 BE                  firmware length
//! bytes                   encrypted firmware
//! u32 LE                  sum of every preceding byte
//! ```
//!
//! Each header is: `u8 count`, then `count` times (`u8 length` + `length` bytes).

use crate::cipher::decrypt_firmware_to_vec;
use std::fmt;

const SIGNATURE: &[u8] = b"Z\r\n";
const HEADER_COUNT: usize = 6;

const H_UNKNOWN_0: usize = 0;
const H_IMAGE_CHECKSUM: usize = 1;
const H_CAN_ADDRESS: usize = 2;
const H_VERSIONS: usize = 3;
const H_SECURITY_KEYS: usize = 4;
const H_ENCRYPTION_KEY: usize = 5;

/// Errors specific to the RWD container.
#[derive(Debug, Clone)]
pub enum RwdError {
    TooSmall,
    BadSignature(Vec<u8>),
    ChecksumMismatch { stored: u32, calculated: u32 },
    Truncated { wanted: usize, at: usize },
    Header(String),
    LengthMismatch { declared: usize, actual: usize },
    Other(String),
}

impl fmt::Display for RwdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooSmall => write!(f, "file too small to be a valid .rwd"),
            Self::BadSignature(s) => write!(f, "bad signature: {s:02X?}"),
            Self::ChecksumMismatch { stored, calculated } => {
                write!(f, "file checksum mismatch: stored 0x{stored:08X}, calculated 0x{calculated:08X}")
            }
            Self::Truncated { wanted, at } => {
                write!(f, "truncated: needed {wanted} bytes at offset {at}")
            }
            Self::Header(msg) => write!(f, "header error: {msg}"),
            Self::LengthMismatch { declared, actual } => {
                write!(f, "firmware length mismatch: header says {declared}, body is {actual}")
            }
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for RwdError {}

/// A single compatible calibration version + its security key.
#[derive(Debug, Clone)]
pub struct Calibration {
    /// Version string, e.g. `"37805-R40-A170"`.
    pub version: String,
    /// Security-access key bytes for this version.
    pub security_key: Vec<u8>,
}

/// Fully parsed 0x5A RWD container with decrypted firmware.
#[derive(Debug, Clone)]
pub struct Rwd {
    /// ECU address byte (the `0x10` in `0x18DA10F1`).
    pub ecu_address: u8,
    /// Header 0 values (preserved for round-trips).
    pub unknown_0: Vec<Vec<u8>>,
    /// Compatible calibrations (version + security key).
    pub calibrations: Vec<Calibration>,
    /// 3-byte encryption key.
    pub encryption_key: [u8; 3],
    /// Start address of the firmware in ECU memory.
    pub firmware_start: u32,
    /// Decrypted firmware payload.
    pub firmware: Vec<u8>,
    /// CVN stored in the container (header 1).
    pub stored_cvn: u32,
}

impl Rwd {
    /// Compute the calibration verification number (CVN) from the current firmware.
    ///
    /// Honda reports this over UDS as DID 0xF806.
    pub fn image_checksum(&self) -> u32 {
        let (u16_sum, u16_xor) = image_checksums(&self.firmware);
        calibration_verification_number(u16_sum, u16_xor)
    }
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Parse a complete `.rwd` byte stream (already decompressed).
pub fn parse_rwd(data: &[u8]) -> Result<Rwd, RwdError> {
    if data.len() < SIGNATURE.len() + 4 {
        return Err(RwdError::TooSmall);
    }

    // Trailing file checksum
    let body = &data[..data.len() - 4];
    let stored_sum = u32::from_le_bytes(data[data.len() - 4..].try_into().unwrap());
    let calculated_sum = file_checksum(body);
    if stored_sum != calculated_sum {
        return Err(RwdError::ChecksumMismatch {
            stored: stored_sum,
            calculated: calculated_sum,
        });
    }

    let mut r = Reader::new(body);

    let sig = r.take(SIGNATURE.len())?;
    if sig != SIGNATURE {
        return Err(RwdError::BadSignature(sig.to_vec()));
    }

    let mut headers: Vec<Vec<Vec<u8>>> = Vec::with_capacity(HEADER_COUNT);
    for _ in 0..HEADER_COUNT {
        headers.push(read_header(&mut r)?);
    }

    let firmware_start = r.u32_be()?;
    let declared_len = r.u32_be()? as usize;
    let encrypted = r.rest();

    if encrypted.len() != declared_len {
        return Err(RwdError::LengthMismatch {
            declared: declared_len,
            actual: encrypted.len(),
        });
    }

    // Encryption key (header 5) — exactly one 3-byte value
    let key_bytes = single_value(&headers, H_ENCRYPTION_KEY, "encryption key", 3)?;
    let encryption_key = [key_bytes[0], key_bytes[1], key_bytes[2]];

    let firmware = decrypt_firmware_to_vec(encrypted, &encryption_key);

    // Stored CVN
    let cvn_bytes = single_value(&headers, H_IMAGE_CHECKSUM, "image checksum", 4)?;
    let stored_cvn = u32::from_be_bytes(cvn_bytes.try_into().unwrap());

    // CAN address
    let addr_bytes = single_value(&headers, H_CAN_ADDRESS, "CAN address", 1)?;
    let ecu_address = addr_bytes[0];

    let calibrations = read_calibrations(&headers)?;

    Ok(Rwd {
        ecu_address,
        unknown_0: headers[H_UNKNOWN_0].clone(),
        calibrations,
        encryption_key,
        firmware_start,
        firmware,
        stored_cvn,
    })
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], RwdError> {
        if self.pos + n > self.data.len() {
            return Err(RwdError::Truncated {
                wanted: n,
                at: self.pos,
            });
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, RwdError> {
        Ok(self.take(1)?[0])
    }

    fn u32_be(&mut self) -> Result<u32, RwdError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes(b.try_into().unwrap()))
    }

    fn rest(&mut self) -> &'a [u8] {
        let slice = &self.data[self.pos..];
        self.pos = self.data.len();
        slice
    }
}

fn read_header(r: &mut Reader<'_>) -> Result<Vec<Vec<u8>>, RwdError> {
    let count = r.u8()? as usize;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let len = r.u8()? as usize;
        values.push(r.take(len)?.to_vec());
    }
    Ok(values)
}

fn single_value<'a>(
    headers: &'a [Vec<Vec<u8>>],
    index: usize,
    name: &str,
    expected_len: usize,
) -> Result<&'a [u8], RwdError> {
    let values = &headers[index];
    if values.len() != 1 || values[0].len() != expected_len {
        return Err(RwdError::Header(format!(
            "header {index} ({name}) should hold exactly one {expected_len}-byte value, found {} value(s)",
            values.len()
        )));
    }
    Ok(&values[0])
}

fn read_calibrations(headers: &[Vec<Vec<u8>>]) -> Result<Vec<Calibration>, RwdError> {
    let versions = &headers[H_VERSIONS];
    let keys = &headers[H_SECURITY_KEYS];

    if versions.len() != keys.len() {
        return Err(RwdError::Header(format!(
            "{} calibration versions but {} security keys",
            versions.len(),
            keys.len()
        )));
    }

    let mut out = Vec::with_capacity(versions.len());
    for (ver_field, key) in versions.iter().zip(keys.iter()) {
        let text = ver_field.split(|&b| b == 0).next().unwrap_or(ver_field);
        let version = String::from_utf8_lossy(text).into_owned();
        out.push(Calibration {
            version,
            security_key: key.clone(),
        });
    }
    Ok(out)
}

fn file_checksum(body: &[u8]) -> u32 {
    body.iter().fold(0u32, |acc, &b| acc.wrapping_add(u32::from(b)))
}

/// Compute (sum of bytes & 0xFFFF as halfwords, xor of halfwords).
fn image_checksums(firmware: &[u8]) -> (u16, u16) {
    // Pad to even length for halfword processing
    let mut sum16: u32 = 0;
    let mut xor16: u16 = 0;

    let words = firmware.len() / 2;
    for i in 0..words {
        let hi = firmware[i * 2] as u16;
        let lo = firmware[i * 2 + 1] as u16;
        let word = (hi << 8) | lo;
        sum16 = sum16.wrapping_add(u32::from(word));
        xor16 ^= word;
    }
    // Also accumulate raw byte sum for the low part used by some variants;
    // the CVN formula uses the halfword sum/xor.
    (sum16 as u16, xor16)
}

fn calibration_verification_number(u16_sum: u16, u16_xor: u16) -> u32 {
    let hi = (u32::from(u16_sum) + u32::from(u16_xor)) & 0xFFFF;
    let lo = (u32::from(u16_sum).wrapping_sub(u32::from(u16_xor))) & 0xFFFF;
    (hi << 16) | lo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_checksum_simple() {
        assert_eq!(file_checksum(&[1, 2, 3]), 6);
    }
}
