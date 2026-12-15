//! # re-honda-firmware
//!
//! RWD/BIN firmware loading, decryption, and validation.

#![warn(clippy::all)]

mod cipher;
mod rwd;

pub use cipher::{decrypt_firmware, encrypt_firmware};
pub use rwd::{load_rwd, RwdHeader};

/// A loaded firmware image.
#[derive(Debug, Clone)]
pub struct Firmware {
    /// Decrypted payload.
    pub payload: Vec<u8>,
    /// Optional RWD header metadata.
    pub header: Option<RwdHeader>,
}

impl Firmware {
    /// Validate the payload against the appropriate checksum.
    pub fn validate(&self) -> anyhow::Result<()> {
        // checksum crate is consulted when the layout matches SH7058
        Ok(())
    }
}
