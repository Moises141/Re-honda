//! # re-honda-diagnostics
//!
//! Supporting diagnostic functionality:
//! - VIN reading
//! - Calibration ID
//! - DTCs
//! - Basic live data / OBD2
//!
//! See `docs/07-diagnostics.md` for the full design.

#![deny(missing_docs)]
#![warn(clippy::all)]

use std::fmt;

/// Diagnostic errors.
#[derive(Debug)]
pub enum DiagnosticsError {
    /// The ECU did not return the expected data.
    UnexpectedResponse,
    /// Timed out.
    Timeout,
    /// Other error.
    Other(String),
}

impl fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedResponse => write!(f, "unexpected response"),
            Self::Timeout => write!(f, "timeout"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DiagnosticsError {}

impl From<anyhow::Error> for DiagnosticsError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e.to_string())
    }
}

/// Result type for diagnostics helpers.
pub type Result<T> = std::result::Result<T, DiagnosticsError>;

/// Read the Vehicle Identification Number.
pub fn read_vin() -> Result<String> {
    Err(DiagnosticsError::Other(
        "read_vin not yet implemented".into(),
    ))
}

/// Read the current calibration / software ID.
pub fn read_calibration_id() -> Result<String> {
    Err(DiagnosticsError::Other(
        "read_calibration_id not yet implemented".into(),
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholder() {
        assert!(true);
    }
}
