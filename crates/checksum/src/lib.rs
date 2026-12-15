//! # re-honda-checksum
//!
//! ECU-specific checksum algorithms.

#![warn(clippy::all)]

/// SH7058 mod-256 checksum.
///
/// Adjustment byte lives at 0x8400. Sum of the range 0x8000..=0xFFFFF must be 0.
pub fn sh7058_mod256(data: &[u8]) -> Option<u8> {
    if data.len() < 0x100000 {
        return None;
    }
    let mut sum: u16 = 0;
    for &b in &data[0x8000..=0xFFFFF] {
        sum = sum.wrapping_add(b as u16);
    }
    Some((sum & 0xFF) as u8)
}

/// Correct the SH7058 checksum in place.
pub fn correct_sh7058(data: &mut [u8]) -> Option<()> {
    let residual = sh7058_mod256(data)?;
    if residual == 0 {
        return Some(());
    }
    let adj = data.get_mut(0x8400)?;
    *adj = adj.wrapping_sub(residual);
    Some(())
}
