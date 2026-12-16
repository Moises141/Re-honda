//! SocketCAN transport.
//!
//! Linux exposes CAN controllers as network interfaces (`can0`, `vcan0`,
//! `slcan0`). This backend speaks classic CAN 2.0 through that API so the
//! rest of Re:Honda can keep using software ISO-TP.
//!
//! The interface bitrate is **not** changed here. Bring the link up first:
//!
//! ```text
//! sudo ip link set can0 type can bitrate 500000
//! sudo ip link set up can0
//! ```
//!
//! Virtual bus for bench tests without hardware:
//!
//! ```text
//! sudo ip link add dev vcan0 type vcan
//! sudo ip link set up vcan0
//! ```
//!
//! On non-Linux builds the spec parser and filter encoding still compile.
//! [`CanTransport::open`] returns a clear error instead of touching a socket.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};

/// EFF flag in the SocketCAN `can_id` word. Must be set on both the id and
/// the mask or the kernel will not match 29-bit frames.
pub const CAN_EFF_FLAG: u32 = 0x8000_0000;
/// Standard (11-bit) identifier mask.
pub const CAN_SFF_MASK: u32 = 0x0000_07FF;
/// Extended (29-bit) identifier mask.
pub const CAN_EFF_MASK: u32 = 0x1FFF_FFFF;

const DEFAULT_IFACE: &str = "can0";

/// True when `spec` selects this backend (`socketcan`, `socketcan:can0`,
/// `can0`, `vcan0`, `slcan0`). Other strings stay on the J2534 path.
pub fn is_socketcan_spec(spec: &str) -> bool {
    parse_iface(spec).is_ok()
}

/// `(can_id, can_mask)` words for `CAN_RAW_FILTER`.
pub fn kernel_filter_word(filter: &CanFilter) -> (u32, u32) {
    if filter.is_extended {
        (
            (filter.id & CAN_EFF_MASK) | CAN_EFF_FLAG,
            (filter.mask & CAN_EFF_MASK) | CAN_EFF_FLAG,
        )
    } else {
        (filter.id & CAN_SFF_MASK, filter.mask & CAN_SFF_MASK)
    }
}

fn parse_iface(spec: &str) -> std::result::Result<String, ()> {
    let s = spec.trim();
    if s.is_empty() {
        return Err(());
    }
    let lower = s.to_ascii_lowercase();
    let name = if lower == "socketcan" {
        DEFAULT_IFACE.to_string()
    } else if let Some(rest) = lower.strip_prefix("socketcan:") {
        rest.to_string()
    } else if is_bare_can_iface(&lower) {
        lower
    } else {
        return Err(());
    };
    if valid_iface(&name) {
        Ok(name)
    } else {
        Err(())
    }
}

fn is_bare_can_iface(name: &str) -> bool {
    let rest = name
        .strip_prefix("slcan")
        .or_else(|| name.strip_prefix("vcan"))
        .or_else(|| name.strip_prefix("can"));
    match rest {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => true,
        _ => false,
    }
}

fn valid_iface(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=15).contains(&bytes.len())
        && bytes[0].is_ascii_alphabetic()
        && bytes
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
}

fn validate_frame(frame: &CanFrame) -> Result<()> {
    if frame.is_extended {
        if frame.id > CAN_EFF_MASK {
            return Err(TransportError::Config(format!(
                "extended CAN id 0x{:X} exceeds 29-bit limit",
                frame.id
            )));
        }
    } else if frame.id > CAN_SFF_MASK {
        return Err(TransportError::Config(format!(
            "standard CAN id 0x{:X} exceeds 11-bit limit",
            frame.id
        )));
    }
    if frame.data.len() > 8 {
        return Err(TransportError::Config(
            "classic CAN frame data must be ≤ 8 bytes".into(),
        ));
    }
    Ok(())
}

/// Classic CAN socket bound to one SocketCAN interface.
pub struct SocketCanTransport {
    iface: String,
    connected: bool,
    filters: Vec<CanFilter>,
    #[cfg(target_os = "linux")]
    socket: Option<socketcan::socket::CanSocket>,
}

impl SocketCanTransport {
    /// Closed transport bound to `iface` (for example `can0`). Call
    /// [`CanTransport::open`] before send or receive.
    pub fn new(iface: impl Into<String>) -> Result<Self> {
        let iface = iface.into();
        if !valid_iface(&iface) {
            return Err(TransportError::Config(format!(
                "invalid SocketCAN interface '{iface}'"
            )));
        }
        Ok(Self {
            iface,
            connected: false,
            filters: Vec::new(),
            #[cfg(target_os = "linux")]
            socket: None,
        })
    }

    /// Interface name this transport will open.
    pub fn iface(&self) -> &str {
        &self.iface
    }

    /// Parse `socketcan`, `socketcan:vcan0`, `can0`, `vcan0`, or `slcan0`.
    pub fn open_spec(spec: &str) -> Result<Self> {
        let iface = parse_iface(spec).map_err(|_| {
            TransportError::Config(format!(
                "unknown SocketCAN spec '{spec}' (try socketcan, socketcan:can0, or vcan0)"
            ))
        })?;
        Self::new(iface)
    }

    /// Whether this build can open a real SocketCAN socket.
    pub fn is_hardware_enabled() -> bool {
        cfg!(target_os = "linux")
    }
}

impl std::fmt::Debug for SocketCanTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocketCanTransport")
            .field("iface", &self.iface)
            .field("connected", &self.connected)
            .field("filters", &self.filters.len())
            .finish_non_exhaustive()
    }
}

#[cfg(target_os = "linux")]
fn apply_kernel_filters(
    socket: &socketcan::socket::CanSocket,
    filters: &[CanFilter],
) -> Result<()> {
    use socketcan::SocketOptions;
    if filters.is_empty() {
        socket.set_filter_accept_all().map_err(|e| {
            TransportError::Adapter(format!("socketcan accept-all filter: {e}"))
        })?;
        return Ok(());
    }
    let kernel: Vec<socketcan::socket::CanFilter> = filters
        .iter()
        .map(|f| {
            let (id, mask) = kernel_filter_word(f);
            socketcan::socket::CanFilter::new(id, mask)
        })
        .collect();
    socket.set_filters(&kernel).map_err(|e| {
        TransportError::Adapter(format!("socketcan set_filters: {e}"))
    })?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn to_socket_frame(frame: &CanFrame) -> Result<socketcan::frame::CanFrame> {
    use socketcan::EmbeddedFrame;
    use socketcan::{ExtendedId, Id, StandardId};
    let id = if frame.is_extended {
        Id::Extended(ExtendedId::new(frame.id).ok_or_else(|| {
            TransportError::Config(format!("extended id 0x{:X} rejected", frame.id))
        })?)
    } else {
        Id::Standard(StandardId::new(frame.id as u16).ok_or_else(|| {
            TransportError::Config(format!("standard id 0x{:X} rejected", frame.id))
        })?)
    };
    socketcan::frame::CanFrame::new(id, &frame.data).ok_or_else(|| {
        TransportError::Config("could not build a classic CAN data frame".into())
    })
}

#[cfg(target_os = "linux")]
fn from_socket_frame(frame: &socketcan::frame::CanFrame) -> CanFrame {
    use socketcan::{EmbeddedFrame, Frame};
    CanFrame {
        id: frame.raw_id(),
        data: frame.data().to_vec(),
        is_extended: frame.is_extended(),
    }
}

impl CanTransport for SocketCanTransport {
    fn open(&mut self, config: &ChannelConfig) -> Result<()> {
        if self.connected {
            return Err(TransportError::Config(format!(
                "SocketCAN {} already open — close() first",
                self.iface
            )));
        }
        if config.baud_rate != 0 {
            tracing::info!(
                iface = %self.iface,
                baud = config.baud_rate,
                "SocketCAN does not set the bitrate; configure the interface with ip link"
            );
        }
        #[cfg(target_os = "linux")]
        {
            use socketcan::Socket;
            let socket = socketcan::socket::CanSocket::open(&self.iface).map_err(|e| {
                TransportError::Adapter(format!(
                    "socketcan open {}: {e} (is the interface up?)",
                    self.iface
                ))
            })?;
            apply_kernel_filters(&socket, &self.filters)?;
            self.socket = Some(socket);
            self.connected = true;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = config;
            Err(TransportError::Adapter(format!(
                "SocketCAN interface '{}' requires Linux (this build is {})",
                self.iface,
                std::env::consts::OS
            )))
        }
    }

    fn close(&mut self) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            self.socket = None;
        }
        self.connected = false;
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        validate_frame(frame)?;
        #[cfg(target_os = "linux")]
        {
            use socketcan::Socket;
            let socket = self.socket.as_ref().ok_or(TransportError::NotConnected)?;
            let raw = to_socket_frame(frame)?;
            socket
                .write_frame(&raw)
                .map_err(|e| TransportError::Adapter(format!("socketcan send: {e}")))?;
            Ok(())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = frame;
            Err(TransportError::Adapter(
                "SocketCAN send requires Linux".into(),
            ))
        }
    }

    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        #[cfg(target_os = "linux")]
        {
            use socketcan::{EmbeddedFrame, Frame, Socket};
            use std::io::ErrorKind;
            use std::time::{Duration, Instant};

            let socket = self.socket.as_ref().ok_or(TransportError::NotConnected)?;
            let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if timeout_ms != 0 && left.is_zero() {
                    return Ok(None);
                }
                match socket.read_frame_timeout(left) {
                    Ok(frame) if frame.is_remote_frame() => continue,
                    Ok(frame) if frame.is_error_frame() => {
                        return Err(TransportError::Adapter(format!(
                            "socketcan error frame on {}: {frame:?}",
                            self.iface
                        )));
                    }
                    Ok(frame) => return Ok(Some(from_socket_frame(&frame))),
                    Err(e)
                        if e.kind() == ErrorKind::TimedOut
                            || e.kind() == ErrorKind::WouldBlock =>
                    {
                        return Ok(None);
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => {
                        return Err(TransportError::Adapter(format!("socketcan read: {e}")));
                    }
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = timeout_ms;
            Err(TransportError::Adapter(
                "SocketCAN receive requires Linux".into(),
            ))
        }
    }

    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()> {
        self.filters = filters.to_vec();
        #[cfg(target_os = "linux")]
        if let Some(socket) = self.socket.as_ref() {
            apply_kernel_filters(socket, &self.filters)?;
        }
        Ok(())
    }

    fn clear_filters(&mut self) -> Result<()> {
        self.filters.clear();
        #[cfg(target_os = "linux")]
        if let Some(socket) = self.socket.as_ref() {
            apply_kernel_filters(socket, &self.filters)?;
        }
        Ok(())
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        Err(TransportError::Other(
            "battery voltage is not available on SocketCAN — measure the ECU supply".into(),
        ))
    }

    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        if enable {
            Err(TransportError::Other(
                "programming voltage (pin 12) is not supported on SocketCAN".into(),
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs() {
        assert!(is_socketcan_spec("socketcan"));
        assert!(is_socketcan_spec("socketcan:vcan0"));
        assert!(is_socketcan_spec("CAN1"));
        assert!(is_socketcan_spec("slcan0"));
        assert!(!is_socketcan_spec(""));
        assert!(!is_socketcan_spec("OpenPort"));
        assert!(!is_socketcan_spec(r"C:\drivers\op20pt32.dll"));
        assert_eq!(
            SocketCanTransport::open_spec("socketcan").unwrap().iface(),
            "can0"
        );
        assert_eq!(
            SocketCanTransport::open_spec("socketcan:vcan0")
                .unwrap()
                .iface(),
            "vcan0"
        );
    }

    #[test]
    fn extended_filter_sets_eff_flag_on_id_and_mask() {
        let (id, mask) = kernel_filter_word(&CanFilter {
            id: 0x18DA_F110,
            mask: 0x1FFF_FFFF,
            is_extended: true,
        });
        assert_eq!(id, 0x18DA_F110 | CAN_EFF_FLAG);
        assert_eq!(mask, 0x1FFF_FFFF | CAN_EFF_FLAG);
    }

    #[test]
    fn standard_filter_does_not_set_eff_flag() {
        let (id, mask) = kernel_filter_word(&CanFilter {
            id: 0x7E8,
            mask: 0x7FF,
            is_extended: false,
        });
        assert_eq!(id, 0x7E8);
        assert_eq!(mask, 0x7FF);
        assert_eq!(id & CAN_EFF_FLAG, 0);
    }

    #[test]
    fn rejects_overlong_payload() {
        let frame = CanFrame::extended(0x18DA_10F1, vec![0; 9]);
        assert!(validate_frame(&frame).is_err());
    }

    #[test]
    fn open_without_linux_socket_is_explicit() {
        if SocketCanTransport::is_hardware_enabled() {
            return;
        }
        let mut t = SocketCanTransport::open_spec("can0").unwrap();
        let err = t.open(&ChannelConfig::default()).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("Linux"), "{msg}");
    }
}
