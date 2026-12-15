//! # re-honda-ecu-db
//!
//! Database of Honda/Acura ECU definitions, memory maps, and seed/key algorithms.
//!
//! Primary development target: SH7058 (1 MB) using public R40-family calibrations.
//! Personal target: 2010 Crosstour 3.5 (37820-RBR / 37805-RBR family).
//!
//! See `docs/06-ecu-db.md` for the full design.

#![warn(clippy::all)]

mod seedkey;

pub use seedkey::{algorithm_by_id, HondaAlgo1, HondaLevel41, Key01Params};

use serde::{Deserialize, Serialize};

/// Which security unlock level an ECU supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockLevel {
    /// Standard firmware update level (0x01/0x02) — used for .rwd write.
    Level01,
    /// Higher privilege (0x41/0x42) — full ROM read/write on some ECUs.
    Level41,
}

/// High-level ECU family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EcuFamily {
    /// Renesas SH7058 (1 MB) — e.g. 37805-R40 / R42
    Sh7058,
    /// Other families will be added as support grows.
    Unknown,
}

/// Memory layout description.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryMap {
    /// Start of the flashable region.
    pub start_address: u32,
    /// Size of the flashable region.
    pub size: u32,
    /// Checksum algorithm identifier (`sh7058_mod256`, …).
    pub checksum_id: String,
}

/// Full definition for one ECU part number / calibration family.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcuDefinition {
    /// Exact part number or family prefix (e.g. "37805-R40-A170").
    pub part_number: String,
    /// Vehicle generation covered (e.g. "8th Gen Accord (2008–2012)").
    pub generation: String,
    /// Specific models, model years, and powertrains covered.
    pub models: Vec<String>,
    /// ECU family.
    pub family: EcuFamily,
    /// Supported unlock levels.
    pub unlock_levels: Vec<UnlockLevel>,
    /// Identifier of the seed/key algorithm (`honda_algo1`, …).
    pub seed_key_algo: String,
    /// Default ECU address byte (RWD header 2) → CAN 0x18DAXXF1.
    pub ecu_address: u8,
    /// Memory layout.
    pub memory_map: MemoryMap,
    /// Free-form notes.
    pub notes: String,
    /// Whether this definition has been verified on real hardware.
    pub tested: bool,
}

/// Built-in database used during development.
pub fn builtin_definitions() -> Vec<EcuDefinition> {
    vec![
        // ---- SH7058 R40 family (public HondaCalibFiles) ----
        EcuDefinition {
            part_number: "37805-R40-A170".into(),
            generation: "8th Gen Accord (2008–2012)".into(),
            models: vec!["2008–2009 Honda Accord 2.4L (K24Z2, M/T)".into()],
            family: EcuFamily::Sh7058,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x10,
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Public R40 calibration from HondaCalibFiles. Verified checksum residual=0.".into(),
            tested: false,
        },
        EcuDefinition {
            part_number: "37805-R40-A220".into(),
            generation: "8th Gen Accord (2008–2012)".into(),
            models: vec!["2010 Honda Accord 2.4L (K24Z2)".into()],
            family: EcuFamily::Sh7058,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x10,
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Public R40 calibration from HondaCalibFiles. Verified checksum residual=0.".into(),
            tested: false,
        },
        // ---- R42 (CIS-C0 primary target) ----
        EcuDefinition {
            part_number: "37805-R42-A240".into(),
            generation: "8th Gen Accord (2008–2012)".into(),
            models: vec!["2008–2011 Honda Accord 2.4L (K24Z3)".into()],
            family: EcuFamily::Sh7058,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x10,
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Primary target of the original CIS-C0 fork.".into(),
            tested: false,
        },
        // ---- Crosstour placeholder (user's car) ----
        EcuDefinition {
            part_number: "37805-RBR".into(),
            generation: "1st Gen Accord Crosstour / Crosstour (2010–2012)".into(),
            models: vec![
                "2010–2011 Honda Accord Crosstour 3.5L V6 (J35Z2, FWD/AWD)".into(),
                "2012 Honda Crosstour 3.5L V6 (J35Z2, FWD/AWD)".into(),
            ],
            family: EcuFamily::Unknown,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x10, // guess until confirmed
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Hardware 37820-RBR-Axx (e.g. A57 FWD, A07 AWD). Unsupported — development target after SH7058 pipeline is solid.".into(),
            tested: false,
        },
        // ---- Level41 example (Civic) ----
        EcuDefinition {
            part_number: "37805-RRA".into(),
            generation: "8th Gen Civic Si (2006–2011)".into(),
            models: vec!["2006–2011 Honda Civic Si 2.0L (K20Z3, 6MT)".into()],
            family: EcuFamily::Sh7058,
            unlock_levels: vec![UnlockLevel::Level01, UnlockLevel::Level41],
            seed_key_algo: "honda_level41_civic".into(),
            ecu_address: 0x10,
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Level41 unlock using published constants.".into(),
            tested: false,
        },
    ]
}

/// Find definitions whose part number contains `query` (case-insensitive).
pub fn find_by_part_number(query: &str) -> Vec<EcuDefinition> {
    let q = query.to_ascii_uppercase();
    builtin_definitions()
        .into_iter()
        .filter(|d| d.part_number.to_ascii_uppercase().contains(&q))
        .collect()
}

/// Find all definitions for a given family.
pub fn find_by_family(family: EcuFamily) -> Vec<EcuDefinition> {
    builtin_definitions()
        .into_iter()
        .filter(|d| d.family == family)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_r40_and_r42() {
        let defs = builtin_definitions();
        assert!(defs.iter().any(|d| d.part_number.contains("R40")));
        assert!(defs.iter().any(|d| d.part_number.contains("R42")));
        assert!(defs.iter().any(|d| d.part_number.contains("RBR")));
    }

    #[test]
    fn r40_memory_matches_public_files() {
        let d = find_by_part_number("R40-A170").pop().unwrap();
        assert_eq!(d.ecu_address, 0x10);
        assert_eq!(d.memory_map.start_address, 0x8000);
        assert_eq!(d.memory_map.size, 0xF8000);
        assert_eq!(d.memory_map.checksum_id, "sh7058_mod256");
    }

    #[test]
    fn seed_key_lookup() {
        assert!(algorithm_by_id("honda_algo1").is_some());
        assert!(algorithm_by_id("honda_level41_civic").is_some());
    }

    #[test]
    fn definitions_include_generation_and_models() {
        for def in builtin_definitions() {
            assert!(
                !def.generation.is_empty(),
                "{} missing generation",
                def.part_number
            );
            assert!(
                !def.models.is_empty(),
                "{} missing models",
                def.part_number
            );
        }
    }
}
