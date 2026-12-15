//! GS-USB / candleLight / CANable backend.
//!
//! Targets adapters that speak the Geschwister Schneider USB-CAN protocol
//! (Windows shows them as `canable gs_usb`). This is the path for the
//! Jhoinrch RH02 and similar cheap USB–CAN dongles — **not** J2534.
//!
//! Enable with the `hw-gs-usb` feature:
//!
//! ```text
//! cargo build -p re-honda-transport --features hw-gs-usb
//! ```
//!
//! Without the feature, [`GsUsbTransport::open_first`] and friends return a
//! clear `TransportError::Adapter` so the rest of the workspace still builds
//! on machines without libusb / device access.

use super::{
    CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError,
};

/// Info about a detected GS-USB device (for listing / selection).
#[derive(Debug, Clone)]
pub struct GsUsbDeviceInfo {
    /// Stable index in the scan order (0 = first device).
    pub index: usize,
    /// Human-readable summary (VID/PID / path when available).
    pub label: String,
}

/// Software filter match (free function so `receive` can hold `&mut device`
/// without borrowing `self.filters` through `self` at the same time).
#[cfg(any(feature = "hw-gs-usb", test))]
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

/// GS-USB transport implementing [`CanTransport`].
///
/// Software filters are applied in [`receive`] when hardware filtering is
/// unavailable. Battery voltage and pin-12 programming voltage are **not**
/// supported by these adapters — those methods return clear errors.
pub struct GsUsbTransport {
    #[cfg(feature = "hw-gs-usb")]
    device: Option<gs_usb::GsUsb>,
    connected: bool,
    filters: Vec<CanFilter>,
}

impl GsUsbTransport {
    /// Create a closed transport (attach a device, then call [`CanTransport::open`]).
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "hw-gs-usb")]
            device: None,
            connected: false,
            filters: Vec::new(),
        }
    }

    /// List devices the host can see.
    pub fn list_devices() -> Result<Vec<GsUsbDeviceInfo>> {
        #[cfg(feature = "hw-gs-usb")]
        {
            let devices = gs_usb::GsUsb::scan().map_err(|e| {
                TransportError::Adapter(format!("gs_usb scan failed: {e}"))
            })?;
            let list = devices
                .iter()
                .enumerate()
                .map(|(i, _)| GsUsbDeviceInfo {
                    index: i,
                    label: format!("gs_usb#{i}"),
                })
                .collect();
            Ok(list)
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            Err(TransportError::Adapter(
                "gs_usb support not compiled in — rebuild with --features hw-gs-usb".into(),
            ))
        }
    }

    /// Open the first available GS-USB device (typical single-dongle bench setup).
    pub fn open_first() -> Result<Self> {
        Self::open_index(0)
    }

    /// Open device by scan index.
    pub fn open_index(index: usize) -> Result<Self> {
        #[cfg(feature = "hw-gs-usb")]
        {
            let mut devices = gs_usb::GsUsb::scan().map_err(|e| {
                TransportError::Adapter(format!("gs_usb scan failed: {e}"))
            })?;
            if devices.is_empty() {
                return Err(TransportError::Adapter(
                    "no GS-USB / CANable / candleLight device found".into(),
                ));
            }
            if index >= devices.len() {
                return Err(TransportError::Adapter(format!(
                    "gs_usb index {index} out of range (found {})",
                    devices.len()
                )));
            }
            let dev = devices.swap_remove(index);
            let mut t = Self::new();
            t.device = Some(dev);
            Ok(t)
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            let _ = index;
            Err(TransportError::Adapter(
                "gs_usb support not compiled in — rebuild with --features hw-gs-usb".into(),
            ))
        }
    }

    /// Parse a CLI/GUI adapter spec: `gs_usb`, `gs_usb:0`, `canable`, `candle`, `candlelight`.
    pub fn open_spec(spec: &str) -> Result<Self> {
        let s = spec.trim().to_ascii_lowercase();
        if s.is_empty() || s == "gs_usb" || s == "canable" || s == "candle" || s == "candlelight"
        {
            return Self::open_first();
        }
        if let Some(rest) = s.strip_prefix("gs_usb:") {
            let idx: usize = rest.parse().map_err(|_| {
                TransportError::Config(format!("invalid gs_usb index in '{spec}'"))
            })?;
            return Self::open_index(idx);
        }
        Err(TransportError::Config(format!(
            "unknown gs_usb adapter spec '{spec}' (try gs_usb, canable, or gs_usb:0)"
        )))
    }
}

impl Default for GsUsbTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for GsUsbTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GsUsbTransport")
            .field("connected", &self.connected)
            .field("filters", &self.filters.len())
            .finish_non_exhaustive()
    }
}

impl CanTransport for GsUsbTransport {
    fn open(&mut self, config: &ChannelConfig) -> Result<()> {
        if self.connected {
            return Err(TransportError::Config(
                "gs_usb channel already open — close() first".into(),
            ));
        }
        #[cfg(feature = "hw-gs-usb")]
        {
            let dev = self.device.as_mut().ok_or_else(|| {
                TransportError::NotConnected
            })?;
            dev.set_bitrate(config.baud_rate).map_err(|e| {
                TransportError::Adapter(format!("set_bitrate({}): {e}", config.baud_rate))
            })?;
            dev.start(gs_usb::GS_CAN_MODE_NORMAL).map_err(|e| {
                TransportError::Adapter(format!("gs_usb start: {e}"))
            })?;
            self.connected = true;
            Ok(())
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            let _ = config;
            Err(TransportError::Adapter(
                "gs_usb support not compiled in — rebuild with --features hw-gs-usb".into(),
            ))
        }
    }

    fn close(&mut self) -> Result<()> {
        #[cfg(feature = "hw-gs-usb")]
        {
            if let Some(dev) = self.device.as_mut() {
                // Best-effort stop; some crate versions expose `stop()`.
                // If your gs_usb build lacks it, this block can be removed —
                // dropping the device on full teardown still releases USB.
                let _ = dev.stop();
            }
        }
        self.connected = false;
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        validate_can_id(frame.id, frame.is_extended)?;
        if frame.data.len() > 8 {
            return Err(TransportError::Config(
                "classic CAN frame data must be ≤ 8 bytes".into(),
            ));
        }
        #[cfg(feature = "hw-gs-usb")]
        {
            let dev = self.device.as_mut().ok_or(TransportError::NotConnected)?;
            let mut id = frame.id;
            if frame.is_extended {
                id |= gs_usb::CAN_EFF_FLAG;
            }
            let gs = gs_usb::GsUsbFrame::with_data(id, &frame.data);
            dev.send(&gs)
                .map_err(|e| TransportError::Adapter(format!("gs_usb send: {e}")))?;
            Ok(())
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            let _ = frame;
            Err(TransportError::Adapter(
                "gs_usb support not compiled in".into(),
            ))
        }
    }

    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        #[cfg(feature = "hw-gs-usb")]
        {
            use std::time::{Duration, Instant};
            let dev = self.device.as_mut().ok_or(TransportError::NotConnected)?;
            let filters = self.filters.clone();
            let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
            // Always attempt at least one read so timeout_ms = 0 still polls once.
            let mut first = true;
            loop {
                let now = Instant::now();
                if !first && now >= deadline {
                    return Ok(None);
                }
                first = false;
                let slice = if now >= deadline {
                    Duration::from_millis(0)
                } else {
                    deadline.saturating_duration_since(now)
                };
                match dev.read(slice) {
                    Ok(gs) => {
                        // Skip TX echo frames from our own writes.
                        if gs.is_echo_frame() {
                            continue;
                        }
                        let is_extended = gs.is_extended_id();
                        let id = gs.arbitration_id();
                        let data = gs.data().to_vec();
                        let frame = CanFrame {
                            id,
                            data,
                            is_extended,
                        };
                        if frame_matches_filters(&filters, &frame) {
                            return Ok(Some(frame));
                        }
                        // Filtered out — keep reading until deadline.
                    }
                    Err(gs_usb::GsUsbError::ReadTimeout) => return Ok(None),
                    Err(e) => {
                        return Err(TransportError::Adapter(format!("gs_usb read: {e}")));
                    }
                }
            }
        }
        #[cfg(not(feature = "hw-gs-usb"))]
        {
            let _ = timeout_ms;
            Err(TransportError::Adapter(
                "gs_usb support not compiled in".into(),
            ))
        }
    }

    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()> {
        self.filters = filters.to_vec();
        Ok(())
    }

    fn clear_filters(&mut self) -> Result<()> {
        self.filters.clear();
        Ok(())
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        Err(TransportError::Other(
            "battery voltage not available on GS-USB adapters — measure at the ECU supply".into(),
        ))
    }

    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        if enable {
            Err(TransportError::Other(
                "programming voltage (pin 12) is not supported on GS-USB / CANable adapters".into(),
            ))
        } else {
            Ok(())
        }
    }
}

/// Whether this build includes the live USB backend.
pub fn is_hardware_enabled() -> bool {
    cfg!(feature = "hw-gs-usb")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_spec_rejects_unknown() {
        let err = GsUsbTransport::open_spec("j2534-foo").unwrap_err();
        assert!(matches!(err, TransportError::Config(_)));
    }

    #[test]
    fn filter_empty_accepts_all() {
        let f = CanFrame::extended(0x18DA0EF1, vec![0x02, 0x10, 0x03]);
        assert!(frame_matches_filters(&[], &f));
    }

    #[test]
    fn filter_mask_and_id_type() {
        let filters = [CanFilter {
            id: 0x18DA0EF1,
            mask: 0x1FFF_FFFF,
            is_extended: true,
        }];
        let ok = CanFrame::extended(0x18DA0EF1, vec![0x01]);
        let wrong_id = CanFrame::extended(0x18DA10F1, vec![0x01]);
        let std = CanFrame::standard(0x7E8, vec![0x01]);
        assert!(frame_matches_filters(&filters, &ok));
        assert!(!frame_matches_filters(&filters, &wrong_id));
        assert!(!frame_matches_filters(&filters, &std));
    }

    #[test]
    fn validate_id_limits() {
        assert!(validate_can_id(0x7FF, false).is_ok());
        assert!(validate_can_id(0x800, false).is_err());
        assert!(validate_can_id(0x1FFF_FFFF, true).is_ok());
        assert!(validate_can_id(0x2000_0000, true).is_err());
    }
}
