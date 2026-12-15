//! Security Access (UDS service 0x27) types and traits.

use super::{ProtocolError, Result};

/// Security access levels used by Honda ECUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SecurityLevel {
    /// Most common level for .rwd firmware updates (request 0x01 / key 0x02).
    Level01 = 0x01,
    /// Higher privilege on some ECUs — full ROM read/write (0x41 / 0x42).
    Level41 = 0x41,
}

impl SecurityLevel {
    /// The request-seed sub-function byte.
    pub fn request_seed_subfn(self) -> u8 {
        self as u8
    }

    /// The send-key sub-function byte (request + 1).
    pub fn send_key_subfn(self) -> u8 {
        (self as u8).wrapping_add(1)
    }
}

/// Trait for seed/key algorithms.
///
/// Different ECU families use different algorithms.
/// Concrete implementations will live in `ecu-db` or a dedicated helper.
pub trait SeedKeyAlgorithm: Send + Sync {
    /// Compute the key from a seed for the given security level.
    fn compute_key(&self, seed: &[u8], level: SecurityLevel) -> Result<Vec<u8>>;

    /// Human-readable name of this algorithm.
    fn name(&self) -> &str;
}

/// Placeholder algorithm that always fails — useful until real algos are wired.
pub struct UnsupportedAlgorithm;

impl SeedKeyAlgorithm for UnsupportedAlgorithm {
    fn compute_key(&self, _seed: &[u8], _level: SecurityLevel) -> Result<Vec<u8>> {
        Err(ProtocolError::SecurityFailed(
            "no seed/key algorithm configured for this ECU".into(),
        ))
    }

    fn name(&self) -> &str {
        "unsupported"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_algo_always_fails() {
        let algo = UnsupportedAlgorithm;
        assert_eq!(algo.name(), "unsupported");
        let err = algo
            .compute_key(&[0x01, 0x02], SecurityLevel::Level01)
            .unwrap_err();
        assert!(err.to_string().contains("no seed/key algorithm"));
    }
}
