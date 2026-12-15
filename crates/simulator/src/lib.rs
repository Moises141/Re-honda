//! # re-honda-simulator
//!
//! Stateful software ECU for hardware-free testing.
//!
//! Implements [`re_honda_transport::CanTransport`] so the same ISO-TP + UDS stack
//! used against mock/hardware can talk to a simulated ECU that tracks session,
//! unlock, erase, download/upload, and dependency-check state.
//!
//! Logic adapted from the earlier `honda-reflash` `SimEcu` port, shaped to
//! Re:Honda’s CAN framing and traits.

#![warn(clippy::all)]

use re_honda_transport::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};
use std::collections::VecDeque;

/// High-level simulator state (for tests / UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SimulatorState {
    /// Default session, locked.
    #[default]
    Normal,
    /// Security access granted.
    Unlocked,
    /// Flash erase completed.
    Erased,
    /// Optional “broken” state for recovery tests.
    Bricked,
}

/// Configuration for a simulated ECU.
#[derive(Debug, Clone)]
pub struct SimConfig {
    /// ECU address byte (e.g. 0x10 → request 0x18DA10F1).
    pub ecu_address: u8,
    /// Base address where `rom` is mapped in ECU memory (e.g. 0x8000 for SH7058).
    pub rom_base: u32,
    /// Optional ROM image for read/upload (empty = zeros).
    pub rom: Vec<u8>,
    /// Seed returned for level 0x01 (2 bytes).
    pub seed_l01: [u8; 2],
    /// Expected key for level 0x01 (if `None`, any non-empty key unlocks in test mode).
    pub expected_key_l01: Option<Vec<u8>>,
    /// Max block length advertised in RequestDownload/Upload responses.
    pub max_block: u16,
    /// Emit NRC 0x78 twice before positive erase result.
    pub pending_on_erase: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            ecu_address: 0x10,
            rom_base: 0x8000,
            rom: vec![0xA5; 0x1000],
            seed_l01: [0xDE, 0xAD],
            expected_key_l01: None,
            max_block: 0x0008,
            pending_on_erase: false,
        }
    }
}

impl SimConfig {
    /// Demo ROM pattern of the given length.
    pub fn demo_rom(len: usize) -> Vec<u8> {
        (0..len)
            .map(|a| ((a.wrapping_mul(31)) ^ (a >> 8)) as u8)
            .collect()
    }
}

#[derive(Default)]
struct Inner {
    open: bool,
    rx_queue: VecDeque<CanFrame>,
    session: u8,
    unlocked: bool,
    seed_pending: bool,
    failed_unlocks: u32,
    erased: bool,
    download: Option<(u32, u32)>, // addr, remaining
    upload: Option<(u32, u32)>,
    next_seq: u8,
    received: Vec<u8>,
    transfer_exited: bool,
    deps_checked: bool,
    // multi-frame assemble
    isotp_buf: Vec<u8>,
    isotp_expected: usize,
}

/// Stateful simulated ECU on the CAN bus.
pub struct EcuSimulator {
    cfg: SimConfig,
    inner: Inner,
}

impl Default for EcuSimulator {
    fn default() -> Self {
        Self::new(SimConfig::default())
    }
}

impl EcuSimulator {
    /// Create a simulator with the given config.
    pub fn new(cfg: SimConfig) -> Self {
        Self {
            cfg,
            inner: Inner {
                next_seq: 1,
                ..Default::default()
            },
        }
    }

    /// Demo ECU with patterned ROM.
    pub fn demo(ecu_address: u8) -> Self {
        Self::new(SimConfig {
            ecu_address,
            rom: SimConfig::demo_rom(0x2000),
            ..Default::default()
        })
    }

    /// Coarse state for UI / tests.
    pub fn state(&self) -> SimulatorState {
        if self.inner.erased {
            SimulatorState::Erased
        } else if self.inner.unlocked {
            SimulatorState::Unlocked
        } else {
            SimulatorState::Normal
        }
    }

    pub fn is_unlocked(&self) -> bool {
        self.inner.unlocked
    }
    pub fn was_erased(&self) -> bool {
        self.inner.erased
    }
    pub fn transfer_exited(&self) -> bool {
        self.inner.transfer_exited
    }
    pub fn dependencies_checked(&self) -> bool {
        self.inner.deps_checked
    }
    pub fn received_firmware(&self) -> &[u8] {
        &self.inner.received
    }
    pub fn failed_unlocks(&self) -> u32 {
        self.inner.failed_unlocks
    }

    fn req_id(&self) -> u32 {
        0x18DA_0000 | ((self.cfg.ecu_address as u32) << 8) | 0xF1
    }
    fn resp_id(&self) -> u32 {
        0x18DA_F100 | (self.cfg.ecu_address as u32)
    }

    fn push_uds_responses(&mut self, payloads: Vec<Vec<u8>>) {
        for p in payloads {
            for frame in encode_isotp(self.resp_id(), &p) {
                self.inner.rx_queue.push_back(frame);
            }
        }
    }

    fn handle_uds(&mut self, p: &[u8]) -> Vec<Vec<u8>> {
        if p.is_empty() {
            return vec![];
        }
        let sid = p[0];
        match sid {
            0x10 if p.len() >= 2 => {
                self.inner.session = p[1];
                vec![vec![0x50, p[1]]]
            }
            0x3E => {
                if p.len() >= 2 && p[1] == 0x80 {
                    vec![] // suppress
                } else {
                    vec![vec![0x7E, p.get(1).copied().unwrap_or(0)]]
                }
            }
            0x27 if p.len() >= 2 => {
                let mode = p[1];
                if mode & 1 == 1 {
                    // request seed
                    self.inner.seed_pending = true;
                    if self.inner.unlocked {
                        return vec![vec![0x67, mode, 0, 0]];
                    }
                    vec![vec![
                        0x67,
                        mode,
                        self.cfg.seed_l01[0],
                        self.cfg.seed_l01[1],
                    ]]
                } else {
                    // send key
                    if !self.inner.seed_pending {
                        return vec![neg(sid, 0x24)];
                    }
                    let key = &p[2..];
                    let ok = match &self.cfg.expected_key_l01 {
                        Some(exp) => key == exp.as_slice(),
                        None => !key.is_empty(),
                    };
                    if ok {
                        self.inner.unlocked = true;
                        self.inner.seed_pending = false;
                        vec![vec![0x67, mode]]
                    } else {
                        self.inner.failed_unlocks += 1;
                        vec![neg(sid, 0x35)]
                    }
                }
            }
            0x22 if p.len() >= 3 => {
                // RDBI — echo DID + dummy cal id
                let mut r = vec![0x62, p[1], p[2]];
                r.extend_from_slice(b"R40-SIM");
                vec![r]
            }
            0x31 if p.len() >= 4 => match (p[1], p[2], p[3]) {
                (0x01, 0xFF, 0x00) => {
                    if !self.inner.unlocked {
                        return vec![neg(sid, 0x33)];
                    }
                    if self.inner.session != 0x02 {
                        return vec![neg(sid, 0x22)];
                    }
                    self.inner.erased = true;
                    self.inner.received.clear();
                    let mut v = Vec::new();
                    if self.cfg.pending_on_erase {
                        v.push(neg(sid, 0x78));
                    }
                    v.push(vec![0x71, 0x01, 0xFF, 0x00, 0x00]);
                    v
                }
                (0x03, 0xFF, 0x00) => {
                    // request results
                    vec![vec![0x71, 0x03, 0xFF, 0x00, 0x00]]
                }
                (0x01, 0xFF, 0x01) => {
                    self.inner.deps_checked = true;
                    vec![vec![0x71, 0x01, 0xFF, 0x01, 0x00]]
                }
                _ => vec![neg(sid, 0x31)],
            },
            0x34 if p.len() >= 11 => {
                if !self.inner.unlocked || !self.inner.erased {
                    return vec![neg(sid, 0x22)];
                }
                let (addr, size) = parse_addr_size(p);
                self.inner.download = Some((addr, size));
                self.inner.next_seq = 1;
                self.inner.transfer_exited = false;
                let mb = self.cfg.max_block;
                vec![vec![0x74, 0x20, (mb >> 8) as u8, (mb & 0xFF) as u8]]
            }
            0x35 if p.len() >= 11 => {
                if !self.inner.unlocked {
                    return vec![neg(sid, 0x33)];
                }
                let (addr, size) = parse_addr_size(p);
                self.inner.upload = Some((addr, size));
                self.inner.next_seq = 1;
                let mb = self.cfg.max_block;
                vec![vec![0x75, 0x20, (mb >> 8) as u8, (mb & 0xFF) as u8]]
            }
            0x36 if p.len() >= 2 => {
                let seq = p[1];
                if let Some((addr, rem)) = self.inner.upload {
                    // upload: tester asks for data; we return seq + chunk
                    let data_per = (self.cfg.max_block as usize).saturating_sub(1).max(1);
                    let take = (rem as usize).min(data_per);
                    let mut chunk = vec![0u8; take];
                    let req_start = addr as u64;
                    let req_end = req_start + take as u64;
                    let rom_start = self.cfg.rom_base as u64;
                    let rom_end = rom_start + self.cfg.rom.len() as u64;
                    let ov_start = req_start.max(rom_start);
                    let ov_end = req_end.min(rom_end);
                    if ov_start < ov_end {
                        let dst_off = (ov_start - req_start) as usize;
                        let src_off = (ov_start - rom_start) as usize;
                        let n = (ov_end - ov_start) as usize;
                        chunk[dst_off..dst_off + n]
                            .copy_from_slice(&self.cfg.rom[src_off..src_off + n]);
                    }
                    let new_rem = rem.saturating_sub(take as u32);
                    let new_addr = addr.saturating_add(take as u32);
                    if new_rem == 0 {
                        self.inner.upload = None;
                    } else {
                        self.inner.upload = Some((new_addr, new_rem));
                    }
                    let mut r = vec![0x76, seq];
                    r.extend_from_slice(&chunk);
                    return vec![r];
                }
                if let Some((_, rem)) = self.inner.download.as_mut() {
                    let data = &p[2..];
                    self.inner.received.extend_from_slice(data);
                    *rem = rem.saturating_sub(data.len() as u32);
                    self.inner.next_seq = seq.wrapping_add(1);
                    return vec![vec![0x76, seq]];
                }
                vec![neg(sid, 0x24)]
            }
            0x37 => {
                self.inner.download = None;
                self.inner.upload = None;
                self.inner.transfer_exited = true;
                vec![vec![0x77]]
            }
            _ => vec![neg(sid, 0x11)],
        }
    }

    fn on_can_frame(&mut self, frame: &CanFrame) {
        if frame.id != self.req_id() {
            return;
        }
        if frame.data.is_empty() {
            return;
        }
        let pci = frame.data[0];
        let frame_type = pci >> 4;
        match frame_type {
            0x0 => {
                // Single frame
                let len = (pci & 0x0F) as usize;
                if frame.data.len() < 1 + len {
                    return;
                }
                let payload = frame.data[1..1 + len].to_vec();
                let responses = self.handle_uds(&payload);
                self.push_uds_responses(responses);
            }
            0x1 => {
                // First frame
                if frame.data.len() < 2 {
                    return;
                }
                let len = (((pci & 0x0F) as usize) << 8) | (frame.data[1] as usize);
                self.inner.isotp_buf = frame.data[2..].to_vec();
                self.inner.isotp_expected = len;
                // Flow control CTS
                let mut fc = vec![0u8; 8];
                fc[0] = 0x30; // CTS
                fc[1] = 0x00; // block size 0 = remaining
                fc[2] = 0x00; // st min
                self.inner
                    .rx_queue
                    .push_back(CanFrame::extended(self.resp_id(), fc));
            }
            0x2 => {
                // Consecutive frame
                if self.inner.isotp_expected == 0 {
                    return;
                }
                self.inner.isotp_buf.extend_from_slice(&frame.data[1..]);
                if self.inner.isotp_buf.len() >= self.inner.isotp_expected {
                    self.inner.isotp_buf.truncate(self.inner.isotp_expected);
                    let payload = std::mem::take(&mut self.inner.isotp_buf);
                    self.inner.isotp_expected = 0;
                    let responses = self.handle_uds(&payload);
                    self.push_uds_responses(responses);
                }
            }
            _ => {}
        }
    }
}

fn parse_addr_size(p: &[u8]) -> (u32, u32) {
    let addr = u32::from_be_bytes([p[3], p[4], p[5], p[6]]);
    let size = u32::from_be_bytes([p[7], p[8], p[9], p[10]]);
    (addr, size)
}

fn neg(service: u8, nrc: u8) -> Vec<u8> {
    vec![0x7F, service, nrc]
}

fn encode_isotp(id: u32, payload: &[u8]) -> Vec<CanFrame> {
    if payload.len() <= 7 {
        let mut data = vec![0u8; 8];
        data[0] = payload.len() as u8;
        data[1..1 + payload.len()].copy_from_slice(payload);
        return vec![CanFrame::extended(id, data)];
    }
    let mut frames = Vec::new();
    let mut data = vec![0u8; 8];
    data[0] = 0x10 | ((payload.len() >> 8) as u8 & 0x0F);
    data[1] = (payload.len() & 0xFF) as u8;
    let first = &payload[..6.min(payload.len())];
    data[2..2 + first.len()].copy_from_slice(first);
    frames.push(CanFrame::extended(id, data));
    let mut offset = 6;
    let mut seq = 1u8;
    while offset < payload.len() {
        let mut d = vec![0u8; 8];
        d[0] = 0x20 | (seq & 0x0F);
        let take = (payload.len() - offset).min(7);
        d[1..1 + take].copy_from_slice(&payload[offset..offset + take]);
        frames.push(CanFrame::extended(id, d));
        offset += take;
        seq = (seq + 1) & 0x0F;
    }
    frames
}

impl CanTransport for EcuSimulator {
    fn open(&mut self, _config: &ChannelConfig) -> Result<()> {
        self.inner.open = true;
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        self.inner.open = false;
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.inner.open {
            return Err(TransportError::NotConnected);
        }
        self.on_can_frame(frame);
        Ok(())
    }

    fn receive(&mut self, _timeout_ms: u32) -> Result<Option<CanFrame>> {
        if !self.inner.open {
            return Err(TransportError::NotConnected);
        }
        Ok(self.inner.rx_queue.pop_front())
    }

    fn set_filters(&mut self, _filters: &[CanFilter]) -> Result<()> {
        Ok(())
    }

    fn clear_filters(&mut self) -> Result<()> {
        Ok(())
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        Ok(12.6)
    }

    fn set_programming_voltage(&mut self, _enable: bool) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use re_honda_transport::ChannelConfig;

    #[test]
    fn starts_normal() {
        let sim = EcuSimulator::demo(0x10);
        assert_eq!(sim.state(), SimulatorState::Normal);
    }

    #[test]
    fn session_and_unlock_via_can() {
        let mut sim = EcuSimulator::demo(0x10);
        sim.open(&ChannelConfig::default()).unwrap();

        // Extended session SF
        let mut req = vec![0u8; 8];
        req[0] = 0x02;
        req[1] = 0x10;
        req[2] = 0x03;
        sim.send(&CanFrame::extended(0x18DA10F1, req)).unwrap();
        let resp = sim.receive(100).unwrap().expect("session response");
        assert_eq!(resp.data[1], 0x50);
        assert_eq!(resp.data[2], 0x03);

        // Request seed
        let mut seed_req = vec![0u8; 8];
        seed_req[0] = 0x02;
        seed_req[1] = 0x27;
        seed_req[2] = 0x01;
        sim.send(&CanFrame::extended(0x18DA10F1, seed_req)).unwrap();
        let seed_resp = sim.receive(100).unwrap().unwrap();
        assert_eq!(seed_resp.data[1], 0x67);

        // Send key (any non-empty with default config)
        let mut key_req = vec![0u8; 8];
        key_req[0] = 0x04;
        key_req[1] = 0x27;
        key_req[2] = 0x02;
        key_req[3] = 0x11;
        key_req[4] = 0x22;
        sim.send(&CanFrame::extended(0x18DA10F1, key_req)).unwrap();
        let key_resp = sim.receive(100).unwrap().unwrap();
        assert_eq!(key_resp.data[1], 0x67);
        assert!(sim.is_unlocked());
    }

    #[test]
    fn upload_reads_rom_at_rom_base() {
        let rom = SimConfig::demo_rom(32);
        let mut sim = EcuSimulator::new(SimConfig {
            ecu_address: 0x10,
            rom_base: 0x8000,
            rom: rom.clone(),
            max_block: 8,
            ..Default::default()
        });
        sim.open(&ChannelConfig::default()).unwrap();

        // Enter extended session + unlock
        let mut req = vec![0u8; 8];
        req[0] = 0x02;
        req[1] = 0x10;
        req[2] = 0x03;
        sim.send(&CanFrame::extended(0x18DA10F1, req)).unwrap();
        let _ = sim.receive(100).unwrap().unwrap();

        sim.send(&CanFrame::extended(
            0x18DA10F1,
            vec![0x02, 0x27, 0x01, 0, 0, 0, 0, 0],
        ))
        .unwrap();
        let _ = sim.receive(100).unwrap().unwrap();
        sim.send(&CanFrame::extended(
            0x18DA10F1,
            vec![0x04, 0x27, 0x02, 0x11, 0x22, 0, 0, 0],
        ))
        .unwrap();
        let _ = sim.receive(100).unwrap().unwrap();

        // RequestUpload 11-byte UDS payload: 0x35 0x00 0x44 addr=0x8000 size=7
        let addr = 0x8000u32.to_be_bytes();
        let size = 7u32.to_be_bytes();
        sim.send(&CanFrame::extended(
            0x18DA10F1,
            vec![0x10, 0x0B, 0x35, 0x00, 0x44, addr[0], addr[1], addr[2]],
        ))
        .unwrap();
        let fc = sim.receive(100).unwrap().unwrap();
        assert_eq!(fc.data[0], 0x30);
        sim.send(&CanFrame::extended(
            0x18DA10F1,
            vec![0x21, addr[3], size[0], size[1], size[2], size[3], 0, 0],
        ))
        .unwrap();
        let up_resp = sim.receive(100).unwrap().unwrap();
        assert_eq!(up_resp.data[1], 0x75);

        // TransferData upload block 1 (7 bytes fit in a multi-frame response: FF + CF)
        sim.send(&CanFrame::extended(
            0x18DA10F1,
            vec![0x02, 0x36, 0x01, 0, 0, 0, 0, 0],
        ))
        .unwrap();
        let ff = sim.receive(100).unwrap().unwrap();
        let cf = sim.receive(100).unwrap().unwrap();
        let mut payload = Vec::new();
        payload.extend_from_slice(&ff.data[2..8]);
        payload.extend_from_slice(&cf.data[1..4]);
        assert_eq!(payload[0], 0x76);
        assert_eq!(payload[1], 0x01);
        assert_eq!(&payload[2..], &rom[..7]);
    }
}
