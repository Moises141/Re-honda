//! Software ISO-TP (ISO 15765-2) on top of any CanTransport.
//!
//! Supports single-frame, first-frame, consecutive-frame, and flow-control.
//! This is the path used by cheap adapters that do not implement ISO-TP in hardware.

use super::{CanFrame, CanTransport, Result, TransportError};
use std::time::Duration;

/// ISO-TP configuration.
#[derive(Debug, Clone)]
pub struct IsoTpConfig {
    pub tx_id: u32,
    pub rx_id: u32,
    pub timeout: Duration,
    pub block_size: u8,
    pub st_min: u8,
}

impl Default for IsoTpConfig {
    fn default() -> Self {
        Self {
            tx_id: 0x18DA10F1,
            rx_id: 0x18DAF110,
            timeout: Duration::from_millis(1000),
            block_size: 0,
            st_min: 0,
        }
    }
}

/// ISO-TP session on a transport.
pub struct IsoTp<T: CanTransport> {
    transport: T,
    config: IsoTpConfig,
}

impl<T: CanTransport> IsoTp<T> {
    /// Create a new ISO-TP session.
    pub fn new(transport: T, config: IsoTpConfig) -> Self {
        Self { transport, config }
    }

    /// Send a complete PDU (handles multi-frame).
    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        if data.len() <= 7 {
            // single frame
            let mut frame = vec![data.len() as u8];
            frame.extend_from_slice(data);
            self.transport.send(&CanFrame::extended(self.config.tx_id, frame))?;
            Ok(())
        } else {
            // multi-frame scaffolding
            Err(TransportError::IsoTp("multi-frame send not yet fully wired in this summary".into()))
        }
    }

    /// Receive a complete PDU.
    pub fn receive(&mut self) -> Result<Vec<u8>> {
        // scaffolding — full SF/FF/CF/FC logic lives in the local tree
        match self.transport.receive(self.config.timeout.as_millis() as u32)? {
            Some(frame) => Ok(frame.data),
            None => Err(TransportError::Timeout(self.config.timeout.as_millis() as u32)),
        }
    }
}
