//! # re-honda-protocol
//!
//! UDS (Unified Diagnostic Services) protocol layer for Re:Honda.
//!
//! Provides high-level services on top of the transport (ISO-TP) layer:
//! - Session Control (0x10)
//! - Tester Present (0x3E)
//! - Security Access (0x27)
//! - Read Data By Identifier (0x22)
//! - Request Download / Transfer Data / Transfer Exit (0x34/0x36/0x37) — scaffolding
//! - Routine Control (0x31) — scaffolding
//!
//! Designed to consume ECU metadata extracted from real RWD files
//! (CAN address, compatible calibrations, security keys).
//!
//! See `docs/02-protocol.md` for the full design.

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
    /// Negative response from the ECU.
    NegativeResponse {
        /// The service that was requested.
        service: u8,
        /// Negative Response Code.
        code: u8,
        /// Human-readable name when known.
        name: &'static str,
    },
    /// Timed out waiting for a response.
    Timeout,
    /// Unexpected response format.
    UnexpectedResponse(String),
    /// Security access failed.
    SecurityFailed(String),
    /// Transport / ISO-TP error.
    Transport(String),
    /// Other error.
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

impl From<re_honda_transport::TransportError> for ProtocolError {
    fn from(e: re_honda_transport::TransportError) -> Self {
        match e {
            re_honda_transport::TransportError::Timeout(_) => Self::Timeout,
            other => Self::Transport(other.to_string()),
        }
    }
}

/// Result type for protocol operations.
pub type Result<T> = std::result::Result<T, ProtocolError>;

/// Build the standard Honda functional request CAN ID from the ECU address byte.
///
/// RWD header 2 stores a single byte `XX`. The request ID is `0x18DAXXF1`
/// and the response ID is `0x18DAF1XX`.
pub fn honda_request_id(ecu_address: u8) -> u32 {
    0x18DA_00_F1 | ((ecu_address as u32) << 8)
}

/// Build the standard Honda response CAN ID from the ECU address byte.
pub fn honda_response_id(ecu_address: u8) -> u32 {
    0x18DA_F1_00 | (ecu_address as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_ids_from_ecu_address() {
        // Common ECM address 0x10
        assert_eq!(honda_request_id(0x10), 0x18DA10F1);
        assert_eq!(honda_response_id(0x10), 0x18DAF110);

        // Address seen in many RWD files
        assert_eq!(honda_request_id(0x11), 0x18DA11F1);
        assert_eq!(honda_response_id(0x11), 0x18DAF111);
    }
}
