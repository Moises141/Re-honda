//! # re-honda-ecu-db
//!
//! Database of Honda/Acura ECU definitions, memory maps, and seed/key algorithms.
//!
//! Primary development target: SH7058 (1 MB) using public R40-family calibrations.
//! Personal target: 2010 Crosstour 3.5 (37820-RBR / 37805-RBR family).

#![warn(clippy::all)]

mod seedkey;

pub use seedkey::{algorithm_by_id, HondaAlgo1, HondaLevel41, Key01Params};

use serde::{Deserialize, Serialize};

/// Which security unlock level an ECU supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockLevel {
    Level01,
    Level41,
}

/// High-level ECU family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EcuFamily {
    Sh7058,
    Unknown,
}

/// Memory layout description.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryMap {
    pub start_address: u32,
    pub size: u32,
    pub checksum_id: String,
}

/// Full definition for one ECU part number / calibration family.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcuDefinition {
    pub part_number: String,
    pub generation: String,
    pub models: Vec<String>,
    pub family: EcuFamily,
    pub unlock_levels: Vec<UnlockLevel>,
    pub seed_key_algo: String,
    pub ecu_address: u8,
    pub memory_map: MemoryMap,
    pub notes: String,
    pub tested: bool,
}

/// Built-in database used during development.
pub fn builtin_definitions() -> Vec<EcuDefinition> {
    vec![
        EcuDefinition {
            part_number: "37805-R40-A170".into(),
            generation: "8th Gen Accord (2008–2012)".into(),
            models: vec!["2008–2009 Honda Accord 2.4L".into()],
            family: EcuFamily::Sh7058,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x10,
            memory_map: MemoryMap {
                start_address: 0x8000,
                size: 0xF8000,
                checksum_id: "sh7058_mod256".into(),
            },
            notes: "Public R40 calibration. Verified checksum residual=0.".into(),
            tested: false,
        },
        EcuDefinition {
            part_number: "37805-RBR".into(),
            generation: "1st Gen Crosstour (2010–2012)".into(),
            models: vec!["2010 Honda Crosstour 3.5L V6".into()],
            family: EcuFamily::Unknown,
            unlock_levels: vec![UnlockLevel::Level01],
            seed_key_algo: "honda_algo1".into(),
            ecu_address: 0x0E,
            memory_map: MemoryMap {
                start_address: 0x20000,
                size: 0x1E0000,
                checksum_id: "unknown_rbr".into(),
            },
            notes: "Hardware 37820-RBR-Axx. Unsupported — stretch target.".into(),
            tested: false,
        },
    ]
}

/// Find definitions whose part number contains `query`.
pub fn find_by_part_number(query: &str) -> Vec<EcuDefinition> {
    let q = query.to_ascii_uppercase();
    builtin_definitions()
        .into_iter()
        .filter(|d| d.part_number.to_ascii_uppercase().contains(&q))
        .collect()
}
