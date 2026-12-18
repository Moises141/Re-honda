//! # re-honda-transport
//!
//! Low-level transport layer for Re:Honda.
//!
//! Responsibilities:
//! - Abstract J2534 adapters behind a common trait
//! - Raw CAN frame send/receive
//! - **Software ISO-TP** (critical for cheap adapters like GODIAG)
//! - Battery voltage reading
//! - Optional programming voltage control
//!
//! See `docs/01-transport.md` for the full design.

#![warn(clippy::all)]

use std::fmt;

/// Errors that can occur in the transport layer.
#[derive(Debug, Clone)]
pub enum TransportError {
    /// The adapter is not connected or was disconnected.
    NotConnected,
    /// Timed out waiting for a response.
    Timeout(u32),
    /// The underlying adapter returned an error.
    Adapter(String),
    /// Invalid configuration.
    Config(String),
    /// ISO-TP protocol error.
    IsoTp(String),
    /// Other error.
    Other(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => write!(f, "adapter not connected"),
            Self::Timeout(ms) => write!(f, "timeout after {ms} ms"),
            Self::Adapter(msg) => write!(f, "adapter error: {msg}"),
            Self::Config(msg) => write!(f, "invalid configuration: {msg}"),
            Self::IsoTp(msg) => write!(f, "ISO-TP error: {msg}"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Result type for transport operations.
pub type Result<T> = std::result::Result<T, TransportError>;

/// A single CAN frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanFrame {
    /// CAN identifier (11-bit or 29-bit).
    pub id: u32,
    /// Data payload (0–8 bytes).
    pub data: Vec<u8>,
    /// Whether this is an extended (29-bit) frame.
    pub is_extended: bool,
}

impl CanFrame {
    /// Create a new extended (29-bit) frame — the common case for modern Hondas.
    pub fn extended(id: u32, data: impl Into<Vec<u8>>) -> Self {
        Self {
            id,
            data: data.into(),
            is_extended: true,
        }
    }

    /// Create a new standard (11-bit) frame.
    pub fn standard(id: u32, data: impl Into<Vec<u8>>) -> Self {
        Self {
            id,
            data: data.into(),
            is_extended: false,
        }
    }
}

/// Filter for receiving CAN frames.
#[derive(Debug, Clone)]
pub struct CanFilter {
    /// Filter ID.
    pub id: u32,
    /// Mask.
    pub mask: u32,
    /// Whether this is an extended filter.
    pub is_extended: bool,
}

/// Configuration for opening a CAN channel.
#[derive(Debug, Clone)]
pub struct ChannelConfig {
    /// Baud rate (typically 500_000 for Honda).
    pub baud_rate: u32,
    /// Use 29-bit identifiers.
    pub extended_id: bool,
    /// Optional transmit ID (for ISO-TP).
    pub tx_id: Option<u32>,
    /// Optional receive ID (for ISO-TP).
    pub rx_id: Option<u32>,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            baud_rate: 500_000,
            extended_id: true, // Most modern Hondas use 29-bit
            tx_id: None,
            rx_id: None,
        }
    }
}

/// Core trait that all adapters must implement.
pub trait CanTransport: Send {
    /// Open a channel with the given configuration.
    fn open(&mut self, config: &ChannelConfig) -> Result<()>;

    /// Close the channel.
    fn close(&mut self) -> Result<()>;

    /// Send a raw CAN frame.
    fn send(&mut self, frame: &CanFrame) -> Result<()>;

    /// Receive a raw CAN frame (with timeout in milliseconds).
    /// Returns `Ok(None)` on timeout.
    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>>;

    /// Set hardware/software filters.
    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()>;

    /// Clear all filters.
    fn clear_filters(&mut self) -> Result<()>;

    /// Read the current battery voltage (if supported by the adapter).
    fn read_battery_voltage(&mut self) -> Result<f32>;

    /// Enable or disable programming voltage on pin 12 (if supported).
    /// **Must default to disabled for safety.**
    fn set_programming_voltage(&mut self, enable: bool) -> Result<()>;
}

pub mod capture;
pub mod gs_usb;
pub mod isotp;
pub mod j2534;
pub mod mock;
pub mod slcan;
pub mod socketcan;

pub use gs_usb::{GsUsbDeviceInfo, GsUsbTransport};
pub use capture::{CapturedFrame, CapturingTransport, FrameDirection, FrameLog, sniff_for};
pub use isotp::{IsoTp, IsoTpConfig};
pub use j2534::{list_adapters, parse_reg_query, resolve_adapter, status_name, AdapterInfo, J2534Transport};
pub use slcan::{list_serial_ports, SlcanTransport};
pub use socketcan::{is_socketcan_spec, SocketCanTransport};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_frame_helpers() {
        let ext = CanFrame::extended(0x18DA10F1, vec![0x02, 0x10, 0x03]);
        assert!(ext.is_extended);
        assert_eq!(ext.id, 0x18DA10F1);

        let std = CanFrame::standard(0x7E0, vec![0x01, 0x00]);
        assert!(!std.is_extended);
    }
}
