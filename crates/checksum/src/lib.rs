//! # re-honda-checksum
//!
//! Pure, well-tested checksum algorithms for Honda/Acura ECUs.
//!
//! See `docs/05-checksum.md` for the full design.
//!
//! ## SH7058 (1 MB)
//!
//! Used by the 37805-R42 family (and others).
//!
//! - Adjustment byte location : `0x8400`
//! - Coverage range           : `0x8000 ..= 0xFFFFF` (0xF8000 bytes)
//! - Rule                     : sum of all bytes in the range ≡ 0 (mod 256)
//!
//! The single byte at `0x8400` is adjusted so the whole range sums to 0 mod 256.
//! This is the **correct** rule (the original upstream tool used an incorrect mod-255).

#![warn(clippy::all)]

use std::fmt;

/// Checksum-related errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumError {
    /// The data is too short for this algorithm.
    DataTooShort {
        /// Bytes actually present.
        got: usize,
        /// Bytes required.
        need: usize,
    },
    /// The checksum could not be corrected.
    CannotCorrect,
}

impl fmt::Display for ChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataTooShort { got, need } => {
                write!(f, "data too short: got {got} bytes, need at least {need}")
            }
            Self::CannotCorrect => write!(f, "unable to correct checksum"),
        }
    }
}

impl std::error::Error for ChecksumError {}

/// Result type for checksum operations.
pub type Result<T> = std::result::Result<T, ChecksumError>;

/// Trait implemented by every checksum algorithm.
pub trait ChecksumAlgorithm: Send + Sync {
    /// Human-readable name.
    fn name(&self) -> &'static str;

    /// Short identifier used in ecu-db and CLI.
    fn id(&self) -> &'static str;

    /// Minimum data length required by this algorithm.
    fn required_len(&self) -> usize;

    /// Calculate the current residual (should be 0 when valid).
    fn calculate(&self, data: &[u8]) -> Result<u32>;

    /// Verify that the checksum is correct.
    fn verify(&self, data: &[u8]) -> Result<bool> {
        Ok(self.calculate(data)? == 0)
    }

    /// Correct the checksum in-place (modifies the buffer).
    fn correct(&self, data: &mut [u8]) -> Result<()>;

    /// Return the location of the adjustment byte (if applicable).
    fn adjustment_offset(&self) -> Option<usize> {
        None
    }
}

// ---------------------------------------------------------------------------
// SH7058
// ---------------------------------------------------------------------------

/// SH7058 1 MB checksum (37805-R42 family and related).
///
/// Coverage: `0x8000 ..= 0xFFFFF`  
/// Adjustment byte: `0x8400`  
/// Rule: sum ≡ 0 (mod 256)
#[derive(Debug, Default, Clone, Copy)]
pub struct Sh7058Checksum;

impl Sh7058Checksum {
    /// Start of the checksummed region.
    pub const RANGE_START: usize = 0x8000;
    /// End of the checksummed region (inclusive).
    pub const RANGE_END: usize = 0xFFFFF;
    /// Location of the byte that is adjusted to make the sum correct.
    pub const ADJUST_OFFSET: usize = 0x8400;
    /// Required image size.
    pub const REQUIRED_LEN: usize = 0x100000;
}

impl ChecksumAlgorithm for Sh7058Checksum {
    fn name(&self) -> &'static str {
        "SH7058 (1 MB, mod-256 @ 0x8400)"
    }

    fn id(&self) -> &'static str {
        "sh7058_mod256"
    }

    fn required_len(&self) -> usize {
        Self::REQUIRED_LEN
    }

    fn calculate(&self, data: &[u8]) -> Result<u32> {
        if data.len() < Self::REQUIRED_LEN {
            return Err(ChecksumError::DataTooShort {
                got: data.len(),
                need: Self::REQUIRED_LEN,
            });
        }

        let mut sum: u32 = 0;
        // Inclusive range 0x8000 ..= 0xFFFFF
        for &b in &data[Self::RANGE_START..=Self::RANGE_END] {
            sum = sum.wrapping_add(u32::from(b));
        }
        Ok(sum & 0xFF)
    }

    fn correct(&self, data: &mut [u8]) -> Result<()> {
        if data.len() < Self::REQUIRED_LEN {
            return Err(ChecksumError::DataTooShort {
                got: data.len(),
                need: Self::REQUIRED_LEN,
            });
        }

        // Zero the adjustment byte, compute the sum, then set the byte
        // so the total becomes 0 mod 256.
        data[Self::ADJUST_OFFSET] = 0;
        let sum = self.calculate(data)?;
        data[Self::ADJUST_OFFSET] = (0u8).wrapping_sub(sum as u8);

        // Sanity check
        debug_assert_eq!(self.calculate(data).unwrap(), 0);
        Ok(())
    }

    fn adjustment_offset(&self) -> Option<usize> {
        Some(Self::ADJUST_OFFSET)
    }
}


impl Sh7058Checksum {
    /// Verify a decrypted RWD payload that starts at `RANGE_START` and has length
    /// `RANGE_END - RANGE_START + 1` (0xF8000 bytes).
    ///
    /// Real Honda RWD files for SH7058 ship exactly this region (bootloader is omitted).
    /// The adjustment byte sits at offset `ADJUST_OFFSET - RANGE_START` inside the payload.
    pub fn verify_payload(&self, payload: &[u8]) -> Result<bool> {
        let expected = Self::RANGE_END - Self::RANGE_START + 1;
        if payload.len() != expected {
            return Err(ChecksumError::DataTooShort {
                got: payload.len(),
                need: expected,
            });
        }
        let sum: u32 = payload.iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
        Ok((sum & 0xFF) == 0)
    }

    /// Correct the checksum of a decrypted RWD payload in-place.
    pub fn correct_payload(&self, payload: &mut [u8]) -> Result<()> {
        let expected = Self::RANGE_END - Self::RANGE_START + 1;
        if payload.len() != expected {
            return Err(ChecksumError::DataTooShort {
                got: payload.len(),
                need: expected,
            });
        }
        let adj = Self::ADJUST_OFFSET - Self::RANGE_START;
        payload[adj] = 0;
        let sum: u32 = payload.iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
        payload[adj] = (0u8).wrapping_sub((sum & 0xFF) as u8);
        debug_assert!(self.verify_payload(payload).unwrap());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Registry helper (for CLI and future multi-algo support)
// ---------------------------------------------------------------------------

/// Look up a checksum algorithm by its short id.
pub fn algorithm_by_id(id: &str) -> Option<Box<dyn ChecksumAlgorithm>> {
    match id {
        "sh7058_mod256" | "sh7058" => Some(Box::new(Sh7058Checksum)),
        _ => None,
    }
}

/// All currently known algorithm ids.
pub fn known_algorithm_ids() -> &'static [&'static str] {
    &["sh7058_mod256"]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------


// ---------------------------------------------------------------------------
// Multi-layout helpers (ported from honda-reflash checksum.rs)
// ---------------------------------------------------------------------------

/// Known ROM image layouts, detected from file length.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RomLayout {
    /// Firmware-only 1 MB payload region style (0xF8000).
    Fw1M,
    /// Full 1 MB ROM.
    Full1M,
    /// Full 2 MB ROM.
    Full2M,
    /// Full 4 MB ROM.
    Full4M,
}

impl RomLayout {
    /// Detect layout from buffer length.
    pub fn detect(len: usize) -> Option<Self> {
        match len {
            0x0F_8000 => Some(Self::Fw1M),
            0x10_0000 => Some(Self::Full1M),
            0x20_0000 => Some(Self::Full2M),
            0x40_0000 => Some(Self::Full4M),
            _ => None,
        }
    }

    /// Default adjustment offset for this layout (SH7058-style @ 0x8400 when full).
    pub fn default_adjust(self) -> Option<usize> {
        match self {
            Self::Fw1M => Some(0x0400), // 0x8400 - 0x8000
            Self::Full1M | Self::Full2M | Self::Full4M => Some(0x8400),
        }
    }
}

/// Classic Honda negative-sum style residual (sum of bytes, low 8 bits).
pub fn byte_sum_residual(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |a, &b| a.wrapping_add(b))
}

/// Correct a single adjustment byte so the region sums to 0 mod 256.
pub fn correct_byte_sum(data: &mut [u8], adjust: usize) -> Result<()> {
    if adjust >= data.len() {
        return Err(ChecksumError::DataTooShort {
            got: data.len(),
            need: adjust + 1,
        });
    }
    data[adjust] = 0;
    let sum = byte_sum_residual(data);
    data[adjust] = (0u8).wrapping_sub(sum);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal 1 MB buffer with a predictable pattern.
    fn make_image(fill: u8) -> Vec<u8> {
        let mut data = vec![fill; Sh7058Checksum::REQUIRED_LEN];
        // Put something distinctive at the adjustment location
        data[Sh7058Checksum::ADJUST_OFFSET] = 0xAA;
        data
    }

    #[test]
    fn name_and_id() {
        let algo = Sh7058Checksum;
        assert!(algo.name().contains("SH7058"));
        assert_eq!(algo.id(), "sh7058_mod256");
        assert_eq!(algo.required_len(), 0x100000);
        assert_eq!(algo.adjustment_offset(), Some(0x8400));
    }

    #[test]
    fn too_short_is_rejected() {
        let algo = Sh7058Checksum;
        let short = vec![0u8; 100];
        assert!(matches!(
            algo.calculate(&short),
            Err(ChecksumError::DataTooShort { .. })
        ));
    }

    #[test]
    fn correct_makes_sum_zero() {
        let algo = Sh7058Checksum;
        let mut data = make_image(0x11);

        // Before correction it should almost certainly be invalid
        let before = algo.calculate(&data).unwrap();
        assert_ne!(before, 0, "pre-condition: residual should not already be 0");

        algo.correct(&mut data).unwrap();

        let after = algo.calculate(&data).unwrap();
        assert_eq!(after, 0, "after correct() residual must be 0");
        assert!(algo.verify(&data).unwrap());
    }

    #[test]
    fn correct_is_idempotent() {
        let algo = Sh7058Checksum;
        let mut data = make_image(0x5A);

        algo.correct(&mut data).unwrap();
        let first_byte = data[Sh7058Checksum::ADJUST_OFFSET];

        // Running correct again must leave the byte unchanged
        algo.correct(&mut data).unwrap();
        assert_eq!(data[Sh7058Checksum::ADJUST_OFFSET], first_byte);
        assert!(algo.verify(&data).unwrap());
    }

    #[test]
    fn known_zero_image() {
        // All zeros → sum is already 0, adjustment byte stays 0
        let algo = Sh7058Checksum;
        let mut data = vec![0u8; Sh7058Checksum::REQUIRED_LEN];
        assert!(algo.verify(&data).unwrap());

        algo.correct(&mut data).unwrap();
        assert_eq!(data[Sh7058Checksum::ADJUST_OFFSET], 0);
        assert!(algo.verify(&data).unwrap());
    }

    #[test]
    fn registry_lookup() {
        assert!(algorithm_by_id("sh7058_mod256").is_some());
        assert!(algorithm_by_id("sh7058").is_some());
        assert!(algorithm_by_id("nonexistent").is_none());
    }

    #[test]
    fn residual_is_only_low_byte() {
        let algo = Sh7058Checksum;
        let data = make_image(0xFF);
        let residual = algo.calculate(&data).unwrap();
        assert!(residual < 256);
    }

    /// Build a full 1 MB image from an RWD payload (bootloader filled with 0xFF).
    fn image_from_payload(payload: &[u8]) -> Vec<u8> {
        assert_eq!(payload.len(), 0xF8000);
        let mut data = vec![0xFFu8; Sh7058Checksum::REQUIRED_LEN];
        data[Sh7058Checksum::RANGE_START..=Sh7058Checksum::RANGE_END].copy_from_slice(payload);
        data
    }

    #[test]
    fn correct_then_verify_payload_idempotent() {
        let algo = Sh7058Checksum;
        let mut payload = vec![0x5Au8; 0xF8000];
        algo.correct_payload(&mut payload).unwrap();
        assert!(algo.verify_payload(&payload).unwrap());
        let before = payload.clone();
        algo.correct_payload(&mut payload).unwrap();
        assert_eq!(payload, before);
    }

    #[test]
    fn payload_and_full_image_agree() {
        let algo = Sh7058Checksum;
        let mut payload = vec![0x3Cu8; 0xF8000];
        algo.correct_payload(&mut payload).unwrap();
        assert!(algo.verify_payload(&payload).unwrap());

        let image = image_from_payload(&payload);
        assert!(algo.verify(&image).unwrap());
        assert_eq!(algo.calculate(&image).unwrap(), 0);
    }

    /// Offline check documenting that public R40 images sum to 0 mod 256.
    /// (Full file load lives in the firmware crate; this records the expected property.)
    #[test]
    fn documented_r40_adjustment_offsets() {
        // 0x8400 in full ROM → 0x400 inside an RWD payload that starts at 0x8000
        assert_eq!(Sh7058Checksum::ADJUST_OFFSET - Sh7058Checksum::RANGE_START, 0x400);
        assert_eq!(Sh7058Checksum::RANGE_END - Sh7058Checksum::RANGE_START + 1, 0xF8000);
    }
}
