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

use re_honda_protocol::{ProtocolError, UdsClient};
use re_honda_transport::CanTransport;
use std::fmt;

/// Standard UDS DID for Vehicle Identification Number (VIN).
pub const DID_VIN: u16 = 0xF190;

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

impl From<ProtocolError> for DiagnosticsError {
    fn from(e: ProtocolError) -> Self {
        match e {
            ProtocolError::Timeout => Self::Timeout,
            ProtocolError::UnexpectedResponse(_) => Self::UnexpectedResponse,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Result type for diagnostics helpers.
pub type Result<T> = std::result::Result<T, DiagnosticsError>;

/// Read the Vehicle Identification Number via UDS RDBI (`0x22 0xF190`).
pub fn read_vin<T: CanTransport>(client: &mut UdsClient<'_, T>) -> Result<String> {
    let raw = client.read_data_by_identifier(DID_VIN)?;
    let vin = String::from_utf8_lossy(&raw)
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string();
    if vin.is_empty() {
        return Err(DiagnosticsError::UnexpectedResponse);
    }
    Ok(vin)
}

/// Read the current calibration / software ID via UDS (`0x22 0xF181` / `0xF180` / `0xF18C`).
pub fn read_calibration_id<T: CanTransport>(client: &mut UdsClient<'_, T>) -> Result<String> {
    let cal = client.read_calibration_id()?;
    let trimmed = cal
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string();
    if trimmed.is_empty() {
        return Err(DiagnosticsError::UnexpectedResponse);
    }
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use re_honda_protocol::honda_response_id;
    use re_honda_transport::mock::MockTransport;
    use re_honda_transport::{CanFrame, ChannelConfig};

    #[test]
    fn reads_multiframe_vin_over_uds() {
        let vin = b"5J6TF2H52AL001234";
        let resp_id = honda_response_id(0x10);

        // Full UDS payload: 0x62, 0xF1, 0x90, + 17-byte VIN = 20 bytes
        let mut payload = vec![0x62, 0xF1, 0x90];
        payload.extend_from_slice(vin);

        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // First Frame (20 = 0x014 bytes) + 2 Consecutive Frames
        let mut ff = vec![0x10, payload.len() as u8];
        ff.extend_from_slice(&payload[..6]);
        let mut cf1 = vec![0x21];
        cf1.extend_from_slice(&payload[6..13]);
        let mut cf2 = vec![0x22];
        cf2.extend_from_slice(&payload[13..20]);

        mock.push_rx_frame(CanFrame::extended(resp_id, ff));
        mock.push_rx_frame(CanFrame::extended(resp_id, cf1));
        mock.push_rx_frame(CanFrame::extended(resp_id, cf2));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        let got = read_vin(&mut client).unwrap();
        assert_eq!(got, "5J6TF2H52AL001234");
    }

    #[test]
    fn reads_calibration_id_over_uds() {
        let resp_id = honda_response_id(0x10);
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // Multi-frame RDBI response for 0xF181: 0x62 F1 81 + "37805-RBR-A570" (17 bytes)
        let mut payload = vec![0x62, 0xF1, 0x81];
        payload.extend_from_slice(b"37805-RBR-A570");

        let mut ff = vec![0x10, payload.len() as u8];
        ff.extend_from_slice(&payload[..6]);
        let mut cf1 = vec![0x21];
        cf1.extend_from_slice(&payload[6..13]);
        let mut cf2 = vec![0x22];
        cf2.extend_from_slice(&payload[13..]);
        cf2.resize(8, 0);

        mock.push_rx_frame(CanFrame::extended(resp_id, ff));
        mock.push_rx_frame(CanFrame::extended(resp_id, cf1));
        mock.push_rx_frame(CanFrame::extended(resp_id, cf2));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        let cal = read_calibration_id(&mut client).unwrap();
        assert_eq!(cal, "37805-RBR-A570");
    }

    #[test]
    fn empty_vin_returns_unexpected_response() {
        let resp_id = honda_response_id(0x10);
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();
        // SF: len=5, 0x62 F1 90 0x00 0x00
        mock.push_rx_frame(CanFrame::extended(
            resp_id,
            vec![0x05, 0x62, 0xF1, 0x90, 0x00, 0x00, 0x00, 0x00],
        ));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        let err = read_vin(&mut client).unwrap_err();
        assert!(matches!(err, DiagnosticsError::UnexpectedResponse));
    }
}
