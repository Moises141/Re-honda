//! # re-honda-firmware
//!
//! Firmware file handling for Re:Honda.
//!
//! - Parse `.rwd` / `.rwd.gz` (Honda 0x5A / "Z" container)
//! - Decrypt / encrypt the payload
//! - Convert between RWD and BIN
//! - Strict validation before any flash is allowed
//!
//! Format reverse-engineered from public tools and verified against
//! real files from bouletmarc/HondaCalibFiles (SH7058 family).
//!
//! See `docs/04-firmware.md` for the full design.

#![warn(clippy::all)]

mod cipher;
mod rwd;

pub use cipher::{build_cipher_tables, decrypt_firmware, encrypt_firmware};
pub use rwd::{parse_rwd, Calibration, Rwd, RwdError};

use std::fmt;
use std::path::Path;

/// High-level firmware errors.
#[derive(Debug)]
pub enum FirmwareError {
    /// The file failed validation.
    Validation(String),
    /// Unsupported format.
    UnsupportedFormat(String),
    /// RWD container error.
    Rwd(RwdError),
    /// I/O error.
    Io(String),
    /// Other error.
    Other(String),
}

impl fmt::Display for FirmwareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(msg) => write!(f, "validation failed: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported format: {msg}"),
            Self::Rwd(e) => write!(f, "rwd error: {e}"),
            Self::Io(msg) => write!(f, "io error: {msg}"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for FirmwareError {}

impl From<RwdError> for FirmwareError {
    fn from(e: RwdError) -> Self {
        Self::Rwd(e)
    }
}

impl From<std::io::Error> for FirmwareError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

/// Result type for firmware operations.
pub type Result<T> = std::result::Result<T, FirmwareError>;

/// Supported firmware formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareFormat {
    /// Modern Honda RWD (0x5A / "Z" container).
    Rwd5A,
    /// Older RWD format (0x31) — not yet supported.
    Rwd31,
    /// Raw binary ROM image.
    Bin,
}

/// A parsed and (if necessary) decrypted firmware image.
#[derive(Debug, Clone)]
pub struct Firmware {
    /// Original format.
    pub format: FirmwareFormat,
    /// Primary part number / calibration version (first entry when multiple).
    pub part_number: String,
    /// All compatible calibration versions from the container.
    pub calibrations: Vec<String>,
    /// Start address in ECU memory.
    pub start_address: u32,
    /// Size of the payload.
    pub size: u32,
    /// The actual payload bytes (decrypted).
    pub data: Vec<u8>,
    /// ECU CAN address byte (e.g. 0x10 → 0x18DA10F1).
    pub ecu_address: u8,
    /// 32-bit calibration verification number (CVN / DID 0xF806).
    pub cvn: u32,
}

impl Firmware {
    /// Load and parse a firmware file from disk.
    ///
    /// Supports:
    /// - `.rwd` (0x5A container)
    /// - `.rwd.gz` / `.RWD.gz` (gzip-compressed)
    /// - raw `.bin` (treated as already-decrypted image; limited metadata)
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read(path)?;
        Self::from_bytes(&raw, path)
    }

    /// Parse firmware from an in-memory buffer.
    ///
    /// `path_hint` is only used for extension detection and error messages.
    pub fn from_bytes(data: &[u8], path_hint: &Path) -> Result<Self> {
        let name = path_hint
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Handle gzip
        let data = if name.ends_with(".gz") || is_gzip(data) {
            decompress_gzip(data)?
        } else {
            data.to_vec()
        };

        if data.starts_with(b"Z\r\n") {
            let rwd = parse_rwd(&data)?;
            Ok(Self::from_rwd(rwd))
        } else if name.ends_with(".bin") || data.len() >= 0x10000 {
            Ok(Self {
                format: FirmwareFormat::Bin,
                part_number: path_hint
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown")
                    .to_string(),
                calibrations: vec![],
                start_address: 0x8000,
                size: data.len() as u32,
                data,
                ecu_address: 0x10,
                cvn: 0,
            })
        } else {
            Err(FirmwareError::UnsupportedFormat(format!(
                "unrecognised firmware (first bytes: {:02X?})",
                &data[..data.len().min(8)]
            )))
        }
    }

    fn from_rwd(rwd: Rwd) -> Self {
        let part_number = rwd
            .calibrations
            .first()
            .map(|c| c.version.clone())
            .unwrap_or_else(|| "unknown".into());

        let calibrations: Vec<String> = rwd.calibrations.iter().map(|c| c.version.clone()).collect();
        let size = rwd.firmware.len() as u32;
        // CVN must be computed before moving `firmware` out of `rwd`.
        let cvn = rwd.image_checksum();
        let start_address = rwd.firmware_start;
        let ecu_address = rwd.ecu_address;
        let data = rwd.firmware;

        Self {
            format: FirmwareFormat::Rwd5A,
            part_number,
            calibrations,
            start_address,
            size,
            data,
            ecu_address,
            cvn,
        }
    }

    /// Validate that this firmware is safe to flash.
    ///
    /// For SH7058-style payloads (start=0x8000, size=0xF8000) the mod-256
    /// checksum is verified against the decrypted data.
    pub fn validate(&self) -> Result<()> {
        if self.data.is_empty() {
            return Err(FirmwareError::Validation("empty payload".into()));
        }

        if self.format == FirmwareFormat::Rwd5A {
            if self.start_address == 0 {
                return Err(FirmwareError::Validation(
                    "firmware start address is zero".into(),
                ));
            }
            if self.calibrations.is_empty() {
                return Err(FirmwareError::Validation(
                    "no compatible calibration versions in container".into(),
                ));
            }
        }

        // SH7058 payload checksum (covers the exact region shipped in RWD)
        if self.start_address == 0x8000 && self.data.len() == 0xF8000 {
            use re_honda_checksum::Sh7058Checksum;
            let algo = Sh7058Checksum;
            match algo.verify_payload(&self.data) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(FirmwareError::Validation(
                        "SH7058 checksum invalid (sum of payload != 0 mod 256)".into(),
                    ));
                }
                Err(e) => {
                    return Err(FirmwareError::Validation(format!("checksum error: {e}")));
                }
            }
        }

        Ok(())
    }

    /// Run SH7058 checksum verification explicitly (returns residual).
    pub fn sh7058_residual(&self) -> Option<u8> {
        if self.start_address != 0x8000 || self.data.len() != 0xF8000 {
            return None;
        }
        let sum = self.data.iter().fold(0u8, |a, &b| a.wrapping_add(b));
        Some(sum)
    }

    /// Human-readable summary.
    pub fn summary(&self) -> String {
        format!(
            "format={:?}  part={}  start=0x{:X}  size=0x{:X} ({} bytes)  ecu_addr=0x{:02X}  cvn=0x{:08X}  versions={}",
            self.format,
            self.part_number,
            self.start_address,
            self.size,
            self.size,
            self.ecu_address,
            self.cvn,
            self.calibrations.len()
        )
    }
}

fn is_gzip(data: &[u8]) -> bool {
    data.len() >= 2 && data[0] == 0x1F && data[1] == 0x8B
}

fn decompress_gzip(data: &[u8]) -> Result<Vec<u8>> {
    use flate2::read::GzDecoder;
    use std::io::Read;

    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| FirmwareError::Io(format!("gzip decompress failed: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn testdata(name: &str) -> PathBuf {
        let candidates = [
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(name),
            PathBuf::from("testdata").join(name),
            PathBuf::from("../testdata").join(name),
            PathBuf::from("../../testdata").join(name),
        ];
        for p in &candidates {
            if p.exists() {
                return p.clone();
            }
        }
        PathBuf::from("testdata").join(name)
    }

    #[test]
    fn load_real_r40_a170_gz() {
        let path = testdata("37805-R40-A170-M1.rwd.gz");
        if !path.exists() {
            eprintln!("skipping: {} not found", path.display());
            return;
        }

        let fw = Firmware::load(&path).expect("parse failed");
        println!("{}", fw.summary());

        assert_eq!(fw.format, FirmwareFormat::Rwd5A);
        assert!(fw.part_number.contains("37805-R40"));
        assert!(!fw.calibrations.is_empty());
        assert!(fw.start_address > 0);
        assert!(!fw.data.is_empty());
        fw.validate().expect("validation failed");
    }

    #[test]
    fn load_real_r40_a220_gz() {
        let path = testdata("37805-R40-A220-M1.rwd.gz");
        if !path.exists() {
            eprintln!("skipping: {} not found", path.display());
            return;
        }

        let fw = Firmware::load(&path).expect("parse failed");
        println!("{}", fw.summary());

        assert_eq!(fw.format, FirmwareFormat::Rwd5A);
        assert!(fw.part_number.contains("37805-R40"));
        fw.validate().expect("validation failed");
    }

    #[test]
    fn reject_empty() {
        let fw = Firmware {
            format: FirmwareFormat::Bin,
            part_number: "TEST".into(),
            calibrations: vec![],
            start_address: 0x8000,
            size: 0,
            data: vec![],
            ecu_address: 0x10,
            cvn: 0,
        };
        assert!(fw.validate().is_err());
    }
}
