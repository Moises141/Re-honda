//! SLCAN (LAWICEL) serial transport.
//!
//! For adapters that expose a serial SLCAN interface instead of GS-USB or J2534.
//! Opening a real serial port needs the `hw-slcan` feature. The protocol code is
//! always built, so it is tested without hardware.
//!
//! Untested on a physical adapter.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

const ACK_TIMEOUT: Duration = Duration::from_millis(500);
/// Longest valid line: `T` + 8 ID + 1 DLC + 16 data + 4 timestamp.
const MAX_LINE: usize = 30;

/// Byte stream to an SLCAN device. Reads should time out quickly.
pub trait SerialIo: Read + Write + Send {}
impl<T: Read + Write + Send> SerialIo for T {}

/// SLCAN serial transport.
pub struct SlcanTransport {
    io: Box<dyn SerialIo>,
    line: Vec<u8>,
    filters: Vec<CanFilter>,
    listen_only: bool,
    connected: bool,
}

/// Serial ports that could host an SLCAN adapter. Empty without `hw-slcan`.
pub fn list_serial_ports() -> Vec<String> {
    #[cfg(feature = "hw-slcan")]
    {
        serialport::available_ports()
            .map(|ports| ports.into_iter().map(|p| p.port_name).collect())
            .unwrap_or_default()
    }
    #[cfg(not(feature = "hw-slcan"))]
    {
        Vec::new()
    }
}

impl SlcanTransport {
    /// Open the serial port. Call [`CanTransport::open`] to start the CAN channel.
    pub fn open(port: &str) -> Result<Self> {
        #[cfg(feature = "hw-slcan")]
        {
            let io = serialport::new(port, 115_200)
                .timeout(Duration::from_millis(10))
                .open()
                .map_err(|e| TransportError::Adapter(format!("slcan open {port}: {e}")))?;
            Ok(Self::from_io(io))
        }
        #[cfg(not(feature = "hw-slcan"))]
        {
            Err(TransportError::Adapter(format!(
                "cannot open {port}: slcan feature not enabled. Build with --features hw-slcan"
            )))
        }
    }

    /// Run the protocol over any byte stream.
    pub fn from_io(io: impl SerialIo + 'static) -> Self {
        Self {
            io: Box::new(io),
            line: Vec::new(),
            filters: Vec::new(),
            listen_only: false,
            connected: false,
        }
    }

    /// Open with `L` (no ACKs, no transmit). Takes effect on the next `open`.
    pub fn set_listen_only(&mut self, listen_only: bool) {
        self.listen_only = listen_only;
    }

    fn write_line(&mut self, cmd: &str) -> Result<()> {
        self.io
            .write_all(format!("{cmd}\r").as_bytes())
            .and_then(|()| self.io.flush())
            .map_err(|e| TransportError::Adapter(format!("slcan write: {e}")))
    }

    /// Next `\r`-terminated line, or `Err(())` inside `Ok` for a BEL (rejected).
    fn read_line(&mut self, deadline: Instant) -> Result<Option<std::result::Result<String, ()>>> {
        loop {
            let mut byte = [0u8; 1];
            match self.io.read(&mut byte) {
                Ok(1) => match byte[0] {
                    b'\r' => {
                        let line = String::from_utf8_lossy(&self.line).into_owned();
                        self.line.clear();
                        return Ok(Some(Ok(line)));
                    }
                    0x07 => {
                        self.line.clear();
                        return Ok(Some(Err(())));
                    }
                    // Cap the buffer so line noise cannot grow it without bound.
                    b if self.line.len() <= MAX_LINE => self.line.push(b),
                    _ => {}
                },
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(TransportError::Adapter(format!("slcan read: {e}"))),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    fn command(&mut self, cmd: &str) -> Result<()> {
        self.write_line(cmd)?;
        match self.read_line(Instant::now() + ACK_TIMEOUT)? {
            Some(Ok(_)) => Ok(()),
            Some(Err(())) => Err(TransportError::Adapter(format!(
                "slcan adapter rejected '{cmd}'"
            ))),
            None => Err(TransportError::Adapter(format!(
                "slcan adapter did not answer '{cmd}'"
            ))),
        }
    }

    fn passes(&self, frame: &CanFrame) -> bool {
        self.filters.is_empty()
            || self.filters.iter().any(|f| {
                f.is_extended == frame.is_extended && (frame.id & f.mask) == (f.id & f.mask)
            })
    }
}

fn bitrate_command(baud: u32) -> Result<&'static str> {
    Ok(match baud {
        10_000 => "S0",
        20_000 => "S1",
        50_000 => "S2",
        100_000 => "S3",
        125_000 => "S4",
        250_000 => "S5",
        500_000 => "S6",
        800_000 => "S7",
        1_000_000 => "S8",
        other => {
            return Err(TransportError::Config(format!(
                "slcan has no setting for {other} bit/s"
            )))
        }
    })
}

fn encode_frame(frame: &CanFrame) -> Result<String> {
    let max_id = if frame.is_extended {
        0x1FFF_FFFF
    } else {
        0x7FF
    };
    if frame.id > max_id || frame.data.len() > 8 {
        return Err(TransportError::Config("invalid classic CAN frame".into()));
    }
    let mut out = if frame.is_extended {
        format!("T{:08X}{}", frame.id, frame.data.len())
    } else {
        format!("t{:03X}{}", frame.id, frame.data.len())
    };
    for b in &frame.data {
        out.push_str(&format!("{b:02X}"));
    }
    Ok(out)
}

/// Decode a data frame. Acks, status and remote frames give `None`.
fn decode_frame(line: &str) -> Option<CanFrame> {
    if !line.is_ascii() {
        return None;
    }
    let (extended, id_len) = match line.as_bytes().first()? {
        b't' => (false, 3),
        b'T' => (true, 8),
        _ => return None,
    };
    let hex = |s: &str| {
        if s.bytes().all(|b| b.is_ascii_hexdigit()) {
            u32::from_str_radix(s, 16).ok()
        } else {
            None
        }
    };
    let id = hex(line.get(1..1 + id_len)?)?;
    let dlc = hex(line.get(1 + id_len..2 + id_len)?)? as usize;
    if dlc > 8 || id > if extended { 0x1FFF_FFFF } else { 0x7FF } {
        return None;
    }
    let body = line.get(2 + id_len..)?;
    // An optional 4-digit timestamp may follow the data.
    if body.len() != dlc * 2 && body.len() != dlc * 2 + 4 {
        return None;
    }
    let data = (0..dlc)
        .map(|i| hex(&body[i * 2..i * 2 + 2]).map(|v| v as u8))
        .collect::<Option<Vec<_>>>()?;
    Some(CanFrame {
        id,
        data,
        is_extended: extended,
    })
}

impl CanTransport for SlcanTransport {
    fn open(&mut self, config: &ChannelConfig) -> Result<()> {
        let bitrate = bitrate_command(config.baud_rate)?;
        // Close a channel left open by an earlier session.
        self.write_line("C")?;
        let drain = Instant::now() + Duration::from_millis(100);
        while self.read_line(drain)?.is_some() && Instant::now() < drain {}
        self.line.clear();

        self.command(bitrate)?;
        self.command(if self.listen_only { "L" } else { "O" })?;
        self.connected = true;
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        if self.connected {
            self.connected = false;
            self.write_line("C")?;
        }
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        if self.listen_only {
            return Err(TransportError::Config(
                "slcan channel is listen-only".into(),
            ));
        }
        self.write_line(&encode_frame(frame)?)
    }

    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        loop {
            match self.read_line(deadline)? {
                None => return Ok(None),
                Some(Err(())) => {
                    return Err(TransportError::Adapter(
                        "slcan adapter reported an error".into(),
                    ))
                }
                Some(Ok(line)) => {
                    if let Some(frame) = decode_frame(&line).filter(|f| self.passes(f)) {
                        return Ok(Some(frame));
                    }
                }
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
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
        Err(TransportError::Adapter(
            "voltage not available on SLCAN".into(),
        ))
    }

    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        if enable {
            Err(TransportError::Adapter(
                "pin-12 not available on SLCAN".into(),
            ))
        } else {
            Ok(())
        }
    }
}

impl Drop for SlcanTransport {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// Acks each command; `after_open` is streamed once the channel opens.
    #[derive(Clone, Default)]
    struct Fake {
        rx: Arc<Mutex<VecDeque<u8>>>,
        written: Arc<Mutex<String>>,
        after_open: &'static str,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self.rx.lock().unwrap().pop_front() {
                Some(b) => {
                    buf[0] = b;
                    Ok(1)
                }
                None => Err(ErrorKind::TimedOut.into()),
            }
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let text = String::from_utf8_lossy(buf);
            self.written.lock().unwrap().push_str(&text);
            let mut rx = self.rx.lock().unwrap();
            match text.as_ref() {
                "C\r" => rx.push_back(0x07),
                "S6\r" => rx.push_back(b'\r'),
                "O\r" | "L\r" => {
                    rx.push_back(b'\r');
                    rx.extend(self.after_open.bytes());
                }
                _ => {}
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn listen_only_receives_and_refuses_to_send() {
        let fake = Fake {
            after_open: "z\rt17C2AB01\rT18DAF10E30150031234\r",
            ..Default::default()
        };
        let written = fake.written.clone();
        let mut bus = SlcanTransport::from_io(fake);
        bus.set_listen_only(true);
        bus.open(&ChannelConfig::default()).unwrap();
        assert_eq!(
            bus.receive(50).unwrap(),
            Some(CanFrame::standard(0x17C, vec![0xAB, 0x01]))
        );
        assert_eq!(
            bus.receive(50).unwrap(),
            Some(CanFrame::extended(0x18DAF10E, vec![0x01, 0x50, 0x03]))
        );
        assert_eq!(bus.receive(5).unwrap(), None);
        assert!(bus.send(&CanFrame::standard(1, vec![])).is_err());
        drop(bus);
        assert_eq!(*written.lock().unwrap(), "C\rS6\rL\rC\r");
    }

    #[test]
    fn frame_codec() {
        let frame = CanFrame::extended(0x18DA0EF1, vec![0x02, 0x10, 0x03]);
        let line = encode_frame(&frame).unwrap();
        assert_eq!(line, "T18DA0EF13021003");
        assert_eq!(decode_frame(&line), Some(frame));
        for bad in ["", "t", "t8001FF", "t1239", "t1232AA", "t12x0", "r1230"] {
            assert_eq!(decode_frame(bad), None, "{bad}");
        }
    }
}
