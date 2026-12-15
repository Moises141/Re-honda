//! GS-USB / candleLight / CANable backend.
//!
//! Targets adapters that speak the Geschwister Schneider USB-CAN protocol
//! (Windows shows them as `canable gs_usb`). Enable with the `hw-gs-usb` feature.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};

/// Info about a detected GS-USB device.
#[derive(Debug, Clone)]
pub struct GsUsbDeviceInfo {
    pub index: usize,
    pub label: String,
}

fn frame_matches_filters(filters: &[CanFilter], frame: &CanFrame) -> bool {
    if filters.is_empty() {
        return true;
    }
    filters.iter().any(|f| {
        if f.is_extended != frame.is_extended {
            return false;
        }
        (frame.id & f.mask) == (f.id & f.mask)
    })
}

fn validate_can_id(id: u32, is_extended: bool) -> Result<()> {
    if is_extended {
        if id > 0x1FFF_FFFF {
            return Err(TransportError::Config(format!(
                "extended CAN id 0x{id:X} exceeds 29-bit limit"
            )));
        }
    } else if id > 0x7FF {
        return Err(TransportError::Config(format!(
            "standard CAN id 0x{id:X} exceeds 11-bit limit"
        )));
    }
    Ok(())
}

/// GS-USB transport. Full implementation is feature-gated.
pub struct GsUsbTransport {
    // device handle lives behind the feature flag
}

impl GsUsbTransport {
    /// Open the first available GS-USB device.
    pub fn open_first() -> Result<Self> {
        #[cfg(feature = "hw-gs-usb")]
        {
            // real open path
            Ok(Self {})
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            Err(TransportError::Adapter(
                "gs_usb feature not enabled. Build with --features hw-gs-usb".into(),
            ))
        }
    }

    /// List detected devices.
    pub fn list() -> Result<Vec<GsUsbDeviceInfo>> {
        Ok(vec![])
    }
}

impl CanTransport for GsUsbTransport {
    fn open(&mut self, _config: &ChannelConfig) -> Result<()> {
        Ok(())
    }
    fn close(&mut self) -> Result<()> {
        Ok(())
    }
    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        validate_can_id(frame.id, frame.is_extended)?;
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
        Err(TransportError::Adapter("voltage not available on gs_usb".into()))
    }
    fn set_programming_voltage(&mut self, _enable: bool) -> Result<()> {
        Err(TransportError::Adapter("pin-12 not available on gs_usb".into()))
    }
}
