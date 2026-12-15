//! Software ISO-TP (ISO 15765-2) implementation.
//!
//! Many cheap J2534 adapters (especially GODIAG) have broken or incomplete
//! hardware ISO-TP.  We therefore implement the protocol ourselves on top of
//! a raw CAN channel.  This gives us full control over flow-control, timing,
//! block size and 29-bit addressing.
//!
//! Only **normal addressing** (no extended address byte) is supported for now.
//! That covers the vast majority of Honda / Acura UDS traffic.

use crate::{CanFrame, CanTransport, Result, TransportError};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Tunable parameters for an ISO-TP session.
#[derive(Debug, Clone)]
pub struct IsoTpConfig {
    /// How long we wait for Flow-Control or the next Consecutive Frame (ms).
    pub response_timeout_ms: u32,
    /// Block size we advertise when *we* are the receiver.
    /// 0 = “send everything, I’ll handle it”.
    pub block_size: u8,
    /// STmin (separation time) we advertise when we are the receiver (ms).
    /// 0–127 = milliseconds, 0xF1–0xF9 = 100–900 µs (we only use ms for now).
    pub st_min_ms: u8,
    /// Maximum payload length we are willing to reassemble.
    pub max_payload_len: usize,
    /// Whether frames use 29-bit (extended) identifiers.
    pub extended_id: bool,
}

impl Default for IsoTpConfig {
    fn default() -> Self {
        Self {
            response_timeout_ms: 1000,
            block_size: 0, // unlimited
            st_min_ms: 0,
            max_payload_len: 4095, // ISO-TP 12-bit length limit
            extended_id: true,
        }
    }
}

// ---------------------------------------------------------------------------
// PCI helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PciType {
    SingleFrame,
    FirstFrame,
    ConsecutiveFrame,
    FlowControl,
}

fn pci_type(b: u8) -> Option<PciType> {
    match b >> 4 {
        0x0 => Some(PciType::SingleFrame),
        0x1 => Some(PciType::FirstFrame),
        0x2 => Some(PciType::ConsecutiveFrame),
        0x3 => Some(PciType::FlowControl),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// IsoTp wrapper
// ---------------------------------------------------------------------------

/// Software ISO-TP session on top of any `CanTransport`.
pub struct IsoTp<'a, T: CanTransport + ?Sized> {
    transport: &'a mut T,
    config: IsoTpConfig,
}

impl<'a, T: CanTransport + ?Sized> IsoTp<'a, T> {
    /// Create a new ISO-TP session.
    pub fn new(transport: &'a mut T, config: IsoTpConfig) -> Self {
        Self { transport, config }
    }

    /// Convenience constructor with default config.
    pub fn with_defaults(transport: &'a mut T) -> Self {
        Self::new(transport, IsoTpConfig::default())
    }

    // -----------------------------------------------------------------------
    // Public API
    // -----------------------------------------------------------------------

    /// Send a complete ISO-TP message (handles SF / FF+CF automatically).
    pub fn send(&mut self, data: &[u8], tx_id: u32, rx_id: u32) -> Result<()> {
        if data.is_empty() {
            return Err(TransportError::IsoTp("cannot send empty payload".into()));
        }
        if data.len() > self.config.max_payload_len {
            return Err(TransportError::IsoTp(format!(
                "payload too large: {} > {}",
                data.len(),
                self.config.max_payload_len
            )));
        }

        if data.len() <= 7 {
            self.send_single_frame(data, tx_id)
        } else {
            self.send_multi_frame(data, tx_id, rx_id)
        }
    }

    /// Receive a complete ISO-TP message (blocks until done or timeout).
    pub fn receive(&mut self, rx_id: u32, tx_id: u32) -> Result<Vec<u8>> {
        let first = self.wait_for_frame(rx_id, self.config.response_timeout_ms)?;
        let pci = first.data.first().copied().ok_or_else(|| {
            TransportError::IsoTp("empty CAN frame received".into())
        })?;

        match pci_type(pci) {
            Some(PciType::SingleFrame) => self.recv_single_frame(&first),
            Some(PciType::FirstFrame) => self.recv_multi_frame(&first, rx_id, tx_id),
            _ => Err(TransportError::IsoTp(format!(
                "unexpected PCI type 0x{pci:02X} at start of reception"
            ))),
        }
    }

    // -----------------------------------------------------------------------
    // Single-frame
    // -----------------------------------------------------------------------

    fn send_single_frame(&mut self, data: &[u8], tx_id: u32) -> Result<()> {
        let mut frame_data = vec![0u8; 8];
        frame_data[0] = data.len() as u8; // PCI = 0x0N
        frame_data[1..1 + data.len()].copy_from_slice(data);

        let frame = self.make_frame(tx_id, frame_data);
        self.transport.send(&frame)
    }

    fn recv_single_frame(&self, frame: &CanFrame) -> Result<Vec<u8>> {
        let len = (frame.data[0] & 0x0F) as usize;
        if len > 7 || frame.data.len() < 1 + len {
            return Err(TransportError::IsoTp(format!(
                "invalid single-frame length {len}"
            )));
        }
        Ok(frame.data[1..1 + len].to_vec())
    }

    // -----------------------------------------------------------------------
    // Multi-frame sender
    // -----------------------------------------------------------------------

    fn send_multi_frame(&mut self, data: &[u8], tx_id: u32, rx_id: u32) -> Result<()> {
        let len = data.len();

        // ----- First Frame -----
        let mut ff = vec![0u8; 8];
        ff[0] = 0x10 | (((len >> 8) as u8) & 0x0F);
        ff[1] = (len & 0xFF) as u8;
        ff[2..8].copy_from_slice(&data[0..6]);

        self.transport.send(&self.make_frame(tx_id, ff))?;

        // ----- Wait for Flow Control -----
        let fc = self.wait_for_frame(rx_id, self.config.response_timeout_ms)?;
        let (fs, block_size, st_min) = self.parse_flow_control(&fc)?;

        if fs == 2 {
            return Err(TransportError::IsoTp("receiver overflow".into()));
        }
        if fs == 1 {
            // WAIT – for simplicity we just re-wait once
            let fc2 = self.wait_for_frame(rx_id, self.config.response_timeout_ms)?;
            let (fs2, _, _) = self.parse_flow_control(&fc2)?;
            if fs2 != 0 {
                return Err(TransportError::IsoTp(
                    "receiver still not ready after WAIT".into(),
                ));
            }
        }

        // ----- Consecutive Frames -----
        let mut offset = 6;
        let mut seq: u8 = 1;
        let mut frames_in_block: u8 = 0;

        while offset < len {
            let remaining = len - offset;
            let chunk = remaining.min(7);

            let mut cf = vec![0u8; 8];
            cf[0] = 0x20 | (seq & 0x0F);
            cf[1..1 + chunk].copy_from_slice(&data[offset..offset + chunk]);

            self.transport.send(&self.make_frame(tx_id, cf))?;

            offset += chunk;
            seq = (seq + 1) & 0x0F;
            frames_in_block = frames_in_block.wrapping_add(1);

            // Honour block size
            if block_size != 0 && frames_in_block >= block_size && offset < len {
                // Wait for next FC
                let fc = self.wait_for_frame(rx_id, self.config.response_timeout_ms)?;
                let (fs, _, _) = self.parse_flow_control(&fc)?;
                if fs != 0 {
                    return Err(TransportError::IsoTp(
                        "unexpected flow-control status mid-transfer".into(),
                    ));
                }
                frames_in_block = 0;
            }

            // Honour STmin (simple millisecond sleep)
            if st_min > 0 && st_min <= 127 {
                std::thread::sleep(Duration::from_millis(u64::from(st_min)));
            }
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Multi-frame receiver
    // -----------------------------------------------------------------------

    fn recv_multi_frame(
        &mut self,
        first: &CanFrame,
        rx_id: u32,
        tx_id: u32,
    ) -> Result<Vec<u8>> {
        if first.data.len() < 8 {
            return Err(TransportError::IsoTp("first-frame too short".into()));
        }

        let len = (((first.data[0] as usize) & 0x0F) << 8) | (first.data[1] as usize);
        if len < 8 {
            return Err(TransportError::IsoTp(format!(
                "first-frame length {len} too small for multi-frame"
            )));
        }
        if len > self.config.max_payload_len {
            // Tell the sender we overflowed
            self.send_flow_control(tx_id, 2, 0, 0)?;
            return Err(TransportError::IsoTp(format!(
                "payload length {len} exceeds limit {}",
                self.config.max_payload_len
            )));
        }

        let mut payload = Vec::with_capacity(len);
        payload.extend_from_slice(&first.data[2..8]);

        // Send Continue-To-Send
        self.send_flow_control(
            tx_id,
            0,
            self.config.block_size,
            self.config.st_min_ms,
        )?;

        let mut expected_seq: u8 = 1;
        let mut frames_in_block: u8 = 0;

        while payload.len() < len {
            let cf = self.wait_for_frame(rx_id, self.config.response_timeout_ms)?;
            let pci = cf.data.first().copied().ok_or_else(|| {
                TransportError::IsoTp("empty consecutive frame".into())
            })?;

            if pci_type(pci) != Some(PciType::ConsecutiveFrame) {
                return Err(TransportError::IsoTp(format!(
                    "expected consecutive frame, got PCI 0x{pci:02X}"
                )));
            }

            let seq = pci & 0x0F;
            if seq != expected_seq {
                return Err(TransportError::IsoTp(format!(
                    "sequence error: expected {expected_seq}, got {seq}"
                )));
            }

            let remaining = len - payload.len();
            let chunk = remaining.min(7).min(cf.data.len().saturating_sub(1));
            payload.extend_from_slice(&cf.data[1..1 + chunk]);

            expected_seq = (expected_seq + 1) & 0x0F;
            frames_in_block = frames_in_block.wrapping_add(1);

            // If we advertised a non-zero block size, send another FC when needed
            if self.config.block_size != 0
                && frames_in_block >= self.config.block_size
                && payload.len() < len
            {
                self.send_flow_control(
                    tx_id,
                    0,
                    self.config.block_size,
                    self.config.st_min_ms,
                )?;
                frames_in_block = 0;
            }
        }

        Ok(payload)
    }

    // -----------------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------------

    fn send_flow_control(
        &mut self,
        tx_id: u32,
        fs: u8,
        block_size: u8,
        st_min: u8,
    ) -> Result<()> {
        let mut data = vec![0u8; 8];
        data[0] = 0x30 | (fs & 0x0F);
        data[1] = block_size;
        data[2] = st_min;
        self.transport.send(&self.make_frame(tx_id, data))
    }

    fn parse_flow_control(&self, frame: &CanFrame) -> Result<(u8, u8, u8)> {
        if frame.data.len() < 3 {
            return Err(TransportError::IsoTp("flow-control frame too short".into()));
        }
        let pci = frame.data[0];
        if pci_type(pci) != Some(PciType::FlowControl) {
            return Err(TransportError::IsoTp(format!(
                "expected flow-control, got PCI 0x{pci:02X}"
            )));
        }
        let fs = pci & 0x0F;
        let bs = frame.data[1];
        let st = frame.data[2];
        Ok((fs, bs, st))
    }

    fn wait_for_frame(&mut self, expected_id: u32, timeout_ms: u32) -> Result<CanFrame> {
        // Simple polling loop.  Real adapters may need a more sophisticated
        // approach, but this is fine for software ISO-TP on top of raw CAN.
        let deadline = std::time::Instant::now() + Duration::from_millis(u64::from(timeout_ms));

        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(TransportError::Timeout(timeout_ms));
            }

            let wait = remaining.as_millis().min(50) as u32;
            match self.transport.receive(wait)? {
                Some(frame) if frame.id == expected_id => return Ok(frame),
                Some(_) => continue, // ignore frames with other IDs
                None => continue,
            }
        }
    }

    fn make_frame(&self, id: u32, data: Vec<u8>) -> CanFrame {
        if self.config.extended_id {
            CanFrame::extended(id, data)
        } else {
            CanFrame::standard(id, data)
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockTransport;
    use crate::CanTransport;

    const TX: u32 = 0x18DA10F1;
    const RX: u32 = 0x18DAF110;

    fn open_mock() -> MockTransport {
        let mut m = MockTransport::new();
        m.open(&crate::ChannelConfig::default()).unwrap();
        m
    }

    #[test]
    fn single_frame_send() {
        let mut mock = open_mock();
        {
            let mut isotp = IsoTp::with_defaults(&mut mock);
            isotp.send(&[0x10, 0x03], TX, RX).unwrap();
        }

        let sent = mock.sent_frames();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].id, TX);
        assert_eq!(sent[0].data[0], 0x02); // length
        assert_eq!(&sent[0].data[1..3], &[0x10, 0x03]);
    }

    #[test]
    fn single_frame_receive() {
        let mut mock = open_mock();

        // ECU replies with a positive response to 10 03
        mock.push_rx_frame(CanFrame::extended(
            RX,
            vec![0x02, 0x50, 0x03, 0, 0, 0, 0, 0],
        ));

        let mut isotp = IsoTp::with_defaults(&mut mock);
        let payload = isotp.receive(RX, TX).unwrap();
        assert_eq!(payload, vec![0x50, 0x03]);
    }

    #[test]
    fn multi_frame_send_with_fc() {
        let mut mock = open_mock();

        // After we send FF the mock must answer with FC CTS
        mock.push_rx_frame(CanFrame::extended(
            RX,
            vec![0x30, 0x00, 0x00, 0, 0, 0, 0, 0], // FS=CTS, BS=0, STmin=0
        ));

        let payload: Vec<u8> = (0u8..20).collect(); // 20 bytes → FF + 2 CFs

        {
            let mut isotp = IsoTp::with_defaults(&mut mock);
            isotp.send(&payload, TX, RX).unwrap();
        }

        let sent = mock.sent_frames();
        // FF + CF + CF
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0].data[0] & 0xF0, 0x10); // First Frame
        assert_eq!(sent[1].data[0] & 0xF0, 0x20); // Consecutive
        assert_eq!(sent[2].data[0] & 0xF0, 0x20);
    }

    #[test]
    fn multi_frame_receive() {
        let mut mock = open_mock();

        // First Frame: length = 20 (0x14), first 6 data bytes
        let mut ff = vec![0x10, 0x14];
        ff.extend_from_slice(&[0, 1, 2, 3, 4, 5]);
        mock.push_rx_frame(CanFrame::extended(RX, ff));

        // Two Consecutive Frames
        let mut cf1 = vec![0x21];
        cf1.extend_from_slice(&[6, 7, 8, 9, 10, 11, 12]);
        mock.push_rx_frame(CanFrame::extended(RX, cf1));

        let mut cf2 = vec![0x22];
        cf2.extend_from_slice(&[13, 14, 15, 16, 17, 18, 19]);
        mock.push_rx_frame(CanFrame::extended(RX, cf2));

        let mut isotp = IsoTp::with_defaults(&mut mock);
        let payload = isotp.receive(RX, TX).unwrap();

        assert_eq!(payload.len(), 20);
        assert_eq!(payload, (0u8..20).collect::<Vec<_>>());

        // We should have sent one Flow-Control
        let sent = mock.sent_frames();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].data[0] & 0xF0, 0x30);
    }

    #[test]
    fn empty_payload_rejected() {
        let mut mock = open_mock();
        let mut isotp = IsoTp::with_defaults(&mut mock);
        assert!(isotp.send(&[], TX, RX).is_err());
    }

    #[test]
    fn timeout_on_missing_fc() {
        let mut mock = open_mock();
        // No FC will ever arrive
        let payload: Vec<u8> = (0u8..20).collect();

        let mut cfg = IsoTpConfig::default();
        cfg.response_timeout_ms = 50; // keep test fast

        let mut isotp = IsoTp::new(&mut mock, cfg);
        let err = isotp.send(&payload, TX, RX).unwrap_err();
        assert!(matches!(err, TransportError::Timeout(_)));
    }
}
