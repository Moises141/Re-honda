//! # re-honda-protocol
//!
//! UDS (Unified Diagnostic Services) protocol layer for Re:Honda.
//!
//! Provides high-level services on top of the transport (ISO-TP) layer:
//! - Session Control (0x10)
//! - Tester Present (0x3E)
//! - Security Access (0x27)
//! - Read Data By Identifier (0x22)
//! - Request Download / Transfer Data / Transfer Exit (0x34/0x36/0x37)
//! - Routine Control (0x31)
//!
//! Designed to consume ECU metadata extracted from real RWD files.

#![warn(clippy::all)]

mod client;
mod nrc;
mod security;
mod session;

pub use client::{UdsClient, UdsConfig};
pub use nrc::NegativeResponseCode;
pub use security::{SecurityLevel, SeedKeyAlgorithm, UnsupportedAlgorithm};
pub use session::{RoutineType, SessionType};

use std::fmt;

/// Protocol-level errors.
#[derive(Debug, Clone)]
pub enum ProtocolError {
    NegativeResponse { service: u8, code: u8, name: &'static str },
    Timeout,
    UnexpectedResponse(String),
    SecurityFailed(String),
    Transport(String),
    Other(String),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeResponse { service, code, name } => {
                write!(f, "negative response: service 0x{service:02X}, NRC 0x{code:02X} ({name})")
            }
            Self::Timeout => write!(f, "timeout waiting for UDS response"),
            Self::UnexpectedResponse(msg) => write!(f, "unexpected response: {msg}"),
            Self::SecurityFailed(msg) => write!(f, "security access failed: {msg}"),
            Self::Transport(msg) => write!(f, "transport error: {msg}"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Result type for protocol operations.
pub type Result<T> = std::result::Result<T, ProtocolError>;

/// Build the standard Honda request CAN ID from the ECU address byte.
pub fn honda_request_id(ecu_address: u8) -> u32 {
    0x18DA_00_F1 | ((ecu_address as u32) << 8)
}

/// Build the standard Honda response CAN ID from the ECU address byte.
pub fn honda_response_id(ecu_address: u8) -> u32 {
    0x18DA_F1_00 | (ecu_address as u32)
}
