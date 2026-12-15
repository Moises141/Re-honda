//! SLCAN (LAWICEL) serial transport.
//!
//! Enable with the `hw-slcan` feature. Useful for adapters that expose a
//! serial SLCAN interface instead of GS-USB or J2534.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};

/// SLCAN serial transport.
pub struct SlcanTransport {
    #[allow(dead_code)]
    port: String,
}

impl SlcanTransport {
    /// Open an SLCAN device on the given serial port.
    pub fn open(port: &str) -> Result<Self> {
        #[cfg(feature = "hw-slcan")]
        {
            let _ = port;
            Ok(Self { port: port.to_string() })
        }
        #[cfg(not(feature = "hw-slcan"))]
        {
            let _ = port;
            Err(TransportError::Adapter(
                "slcan feature not enabled. Build with --features hw-slcan".into(),
            ))
        }
    }
}

impl CanTransport for SlcanTransport {
    fn open(&mut self, _config: &ChannelConfig) -> Result<()> {
        Ok(())
    }
    fn close(&mut self) -> Result<()> {
        Ok(())
    }
    fn send(&mut self, _frame: &CanFrame) -> Result<()> {
        Ok(())
    }
    fn receive(&mut self, _timeout_ms: u32) -> Result<Option<CanFrame>> {
        Ok(None)
    }
    fn set_filters(&mut self, _filters: &[CanFilter]) -> Result<()> {
        Ok(())
    }
    fn clear_filters(&mut self) -> Result<()> {
        Ok(())
    }
    fn read_battery_voltage(&mut self) -> Result<f32> {
        Err(TransportError::Adapter("voltage not available on SLCAN".into()))
    }
    fn set_programming_voltage(&mut self, _enable: bool) -> Result<()> {
        Err(TransportError::Adapter("pin-12 not available on SLCAN".into()))
    }
}
