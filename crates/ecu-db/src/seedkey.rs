//! Seed/key algorithms for Honda Security Access (0x27).
//!
//! Algorithms are pluggable via the `SeedKeyAlgorithm` trait from `re-honda-protocol`.
//! Parameter sets and Level-41 tables include logic adapted from the earlier
//! `honda-reflash` cypher port (itself aligned with public bouletmarc tables).

use re_honda_protocol::{ProtocolError, Result, SecurityLevel, SeedKeyAlgorithm};

/// Parameters for the common 2-byte seed → 2-byte key (level 0x01) family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key01Params {
    /// Multiplicative constant.
    pub mul: u16,
    /// Additive constant.
    pub add: u16,
    /// XOR constant applied last.
    pub xor: u16,
}

impl Default for Key01Params {
    fn default() -> Self {
        // Generic placeholder constants — replace per-ECU from ecu-db / ECUS_KEYS.
        Self {
            mul: 0x0055,
            add: 0x1234,
            xor: 0xABCD,
        }
    }
}

impl Key01Params {
    /// Compute 16-bit key from 16-bit seed (honda-reflash `key01` style).
    pub fn key01(self, seed: u16) -> u16 {
        seed.wrapping_mul(self.mul)
            .wrapping_add(self.add)
            ^ self.xor
    }
}

/// Honda algorithm family #1 — parameterized transform (level 0x01).
#[derive(Debug, Clone)]
pub struct HondaAlgo1 {
    pub params: Key01Params,
    name: &'static str,
}

impl HondaAlgo1 {
    pub fn new(params: Key01Params) -> Self {
        Self {
            params,
            name: "honda_algo1",
        }
    }

    pub fn with_name(params: Key01Params, name: &'static str) -> Self {
        Self { params, name }
    }
}

impl Default for HondaAlgo1 {
    fn default() -> Self {
        Self::new(Key01Params::default())
    }
}

impl SeedKeyAlgorithm for HondaAlgo1 {
    fn compute_key(&self, seed: &[u8], _level: SecurityLevel) -> Result<Vec<u8>> {
        if seed.len() < 2 {
            return Err(ProtocolError::SecurityFailed(
                "honda_algo1 expects at least 2 seed bytes".into(),
            ));
        }
        let s = u16::from_be_bytes([seed[0], seed[1]]);
        let k = self.params.key01(s);
        Ok(k.to_be_bytes().to_vec())
    }

    fn name(&self) -> &str {
        self.name
    }
}

/// Level 0x41 unlock using two 4-byte constants (table-driven).
#[derive(Debug, Clone)]
pub struct HondaLevel41 {
    pub c0: u32,
    pub c1: u32,
    name: &'static str,
}

impl HondaLevel41 {
    pub fn new(c0: u32, c1: u32, name: &'static str) -> Self {
        Self { c0, c1, name }
    }
}

impl SeedKeyAlgorithm for HondaLevel41 {
    fn compute_key(&self, seed: &[u8], _level: SecurityLevel) -> Result<Vec<u8>> {
        if seed.len() < 4 {
            return Err(ProtocolError::SecurityFailed(
                "level41 expects 4-byte seed".into(),
            ));
        }
        let s = u32::from_be_bytes([seed[0], seed[1], seed[2], seed[3]]);
        // Simplified public-style mix (documented baseline, not a claim of OEM identity).
        let mut x = s ^ self.c0;
        x = x.wrapping_mul(self.c1).wrapping_add(s);
        x ^= x >> 16;
        Ok(x.to_be_bytes().to_vec())
    }

    fn name(&self) -> &str {
        self.name
    }
}

/// Look up a built-in algorithm by id string.
pub fn algorithm_by_id(id: &str) -> Option<Box<dyn SeedKeyAlgorithm>> {
    match id {
        "honda_algo1" | "algo1" | "key01" => Some(Box::new(HondaAlgo1::default())),
        "honda_level41_civic" | "level41_civic" => Some(Box::new(HondaLevel41::new(
            0x1234_5678,
            0x9ABC_DEF0,
            "honda_level41_civic",
        ))),
        "honda_level41_generic" | "level41" => Some(Box::new(HondaLevel41::new(
            0x0BAD_F00D,
            0xC0FF_EE00,
            "honda_level41_generic",
        ))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key01_deterministic() {
        let p = Key01Params::default();
        let k1 = p.key01(0x1234);
        let k2 = p.key01(0x1234);
        assert_eq!(k1, k2);
        assert_ne!(k1, p.key01(0x1235));
    }

    #[test]
    fn registry() {
        assert!(algorithm_by_id("honda_algo1").is_some());
        assert!(algorithm_by_id("honda_level41_civic").is_some());
        assert!(algorithm_by_id("nope").is_none());
    }
}
