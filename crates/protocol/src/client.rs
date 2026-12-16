//! High-level UDS client built on ISO-TP.

use crate::nrc::NegativeResponseCode;
use crate::security::{SecurityLevel, SeedKeyAlgorithm};
use crate::session::{RoutineType, SessionType};
use crate::{honda_request_id, honda_response_id, ProtocolError, Result};
use re_honda_transport::isotp::{IsoTp, IsoTpConfig};
use re_honda_transport::CanTransport;
use tracing::{debug, info, warn};

/// Configuration for a UDS client, typically derived from RWD / ecu-db metadata.
#[derive(Debug, Clone)]
pub struct UdsConfig {
    /// ECU address byte from RWD header 2 (e.g. 0x10 → 0x18DA10F1).
    pub ecu_address: u8,
    /// Optional override for request CAN ID. If `None`, derived from `ecu_address`.
    pub request_id: Option<u32>,
    /// Optional override for response CAN ID.
    pub response_id: Option<u32>,
    /// How many times to retry on NRC 0x78 (response pending).
    pub pending_retries: u32,
    /// ISO-TP configuration.
    pub isotp: IsoTpConfig,
}

impl Default for UdsConfig {
    fn default() -> Self {
        Self {
            ecu_address: 0x10,
            request_id: None,
            response_id: None,
            pending_retries: 50,
            isotp: IsoTpConfig::default(),
        }
    }
}

impl UdsConfig {
    /// Build a config from the ECU address byte found in an RWD file.
    pub fn from_ecu_address(ecu_address: u8) -> Self {
        Self {
            ecu_address,
            ..Default::default()
        }
    }

    pub fn request_id(&self) -> u32 {
        self.request_id
            .unwrap_or_else(|| honda_request_id(self.ecu_address))
    }

    pub fn response_id(&self) -> u32 {
        self.response_id
            .unwrap_or_else(|| honda_response_id(self.ecu_address))
    }
}

/// UDS client that talks to one ECU over ISO-TP.
///
/// The client does not own the transport — it borrows it so the same adapter
/// can be shared or reused.
pub struct UdsClient<'a, T: CanTransport + ?Sized> {
    isotp: IsoTp<'a, T>,
    config: UdsConfig,
    tx_id: u32,
    rx_id: u32,
}

impl<'a, T: CanTransport + ?Sized> UdsClient<'a, T> {
    /// Create a new client on top of an already-opened transport.
    pub fn new(transport: &'a mut T, config: UdsConfig) -> Self {
        let tx_id = config.request_id();
        let rx_id = config.response_id();
        let isotp = IsoTp::new(transport, config.isotp.clone());
        Self {
            isotp,
            config,
            tx_id,
            rx_id,
        }
    }

    /// Convenience: client for a typical Honda ECM using the address from an RWD file.
    pub fn for_ecu(transport: &'a mut T, ecu_address: u8) -> Self {
        Self::new(transport, UdsConfig::from_ecu_address(ecu_address))
    }

    // ------------------------------------------------------------------
    // Low-level request / response
    // ------------------------------------------------------------------

    /// Send a raw UDS request and return the positive response payload
    /// (without the 0x40+SID echo byte).
    ///
    /// Handles NRC 0x78 (response pending) by re-waiting.
    pub fn request(&mut self, service: u8, data: &[u8]) -> Result<Vec<u8>> {
        let mut req = Vec::with_capacity(1 + data.len());
        req.push(service);
        req.extend_from_slice(data);

        debug!(
            service = format_args!("0x{service:02X}"),
            len = req.len(),
            tx = format_args!("0x{:08X}", self.tx_id),
            "UDS request"
        );

        self.isotp.send(&req, self.tx_id, self.rx_id)?;

        let mut pending_left = self.config.pending_retries;
        loop {
            let resp = self.isotp.receive(self.rx_id, self.tx_id)?;

            if resp.is_empty() {
                return Err(ProtocolError::UnexpectedResponse("empty response".into()));
            }

            // Negative response: 0x7F, original SID, NRC
            if resp[0] == 0x7F {
                if resp.len() < 3 {
                    return Err(ProtocolError::UnexpectedResponse(format!(
                        "short negative response: {resp:02X?}"
                    )));
                }
                let nrc = resp[2];
                if nrc == 0x78 {
                    // Response pending — wait for the real answer
                    if pending_left == 0 {
                        return Err(ProtocolError::Timeout);
                    }
                    pending_left -= 1;
                    debug!("NRC 0x78 responsePending — waiting again");
                    continue;
                }
                let name = NegativeResponseCode::name(nrc);
                warn!(
                    service = format_args!("0x{service:02X}"),
                    nrc = format_args!("0x{nrc:02X}"),
                    name,
                    "negative response"
                );
                return Err(ProtocolError::NegativeResponse {
                    service: resp[1],
                    code: nrc,
                    name,
                });
            }

            // Positive response must start with service | 0x40
            let expected = service | 0x40;
            if resp[0] != expected {
                return Err(ProtocolError::UnexpectedResponse(format!(
                    "expected positive response 0x{expected:02X}, got 0x{:02X}",
                    resp[0]
                )));
            }

            // Return everything after the SID echo
            return Ok(resp[1..].to_vec());
        }
    }

    // ------------------------------------------------------------------
    // Session control (0x10)
    // ------------------------------------------------------------------

    /// Switch diagnostic session.
    pub fn diagnostic_session_control(&mut self, session: SessionType) -> Result<()> {
        info!(session = ?session, "diagnostic session control");
        let _ = self.request(0x10, &[session.as_byte()])?;
        Ok(())
    }

    /// Enter programming session (0x02).
    pub fn enter_programming_session(&mut self) -> Result<()> {
        self.diagnostic_session_control(SessionType::Programming)
    }

    /// Enter extended diagnostic session (0x03).
    pub fn enter_extended_session(&mut self) -> Result<()> {
        self.diagnostic_session_control(SessionType::Extended)
    }

    /// Return to default session.
    pub fn enter_default_session(&mut self) -> Result<()> {
        self.diagnostic_session_control(SessionType::Default)
    }

    // ------------------------------------------------------------------
    // Tester Present (0x3E)
    // ------------------------------------------------------------------

    /// Send TesterPresent (keep-alive). `suppress_response` uses sub-function 0x80.
    pub fn tester_present(&mut self, suppress_response: bool) -> Result<()> {
        let sub = if suppress_response { 0x80 } else { 0x00 };
        if suppress_response {
            // Still send, but we may not get a response depending on ECU
            let req = vec![0x3E, sub];
            self.isotp.send(&req, self.tx_id, self.rx_id)?;
            Ok(())
        } else {
            let _ = self.request(0x3E, &[sub])?;
            Ok(())
        }
    }

    // ------------------------------------------------------------------
    // Read Data By Identifier (0x22)
    // ------------------------------------------------------------------

    /// Read a data identifier (2-byte DID).
    pub fn read_data_by_identifier(&mut self, did: u16) -> Result<Vec<u8>> {
        let data = [(did >> 8) as u8, (did & 0xFF) as u8];
        let resp = self.request(0x22, &data)?;
        // Positive response: DID echo (2 bytes) + data
        if resp.len() < 2 {
            return Err(ProtocolError::UnexpectedResponse(
                "RDBI response too short".into(),
            ));
        }
        Ok(resp[2..].to_vec())
    }

    /// Convenience: read calibration ID (common DID 0xF181 or Honda-specific).
    /// Honda often uses 0xF181 for application software identification.
    pub fn read_calibration_id(&mut self) -> Result<String> {
        // Try common DIDs; first success wins
        for did in [0xF181u16, 0xF180, 0xF18C] {
            match self.read_data_by_identifier(did) {
                Ok(data) if !data.is_empty() => {
                    let s = String::from_utf8_lossy(&data)
                        .trim_matches(char::from(0))
                        .to_string();
                    if !s.is_empty() {
                        return Ok(s);
                    }
                }
                _ => continue,
            }
        }
        Err(ProtocolError::Other(
            "could not read calibration ID from common DIDs".into(),
        ))
    }

    // ------------------------------------------------------------------
    // Security Access (0x27)
    // ------------------------------------------------------------------

    /// Request a seed for the given security level.
    pub fn request_seed(&mut self, level: SecurityLevel) -> Result<Vec<u8>> {
        let sub = level.request_seed_subfn();
        let resp = self.request(0x27, &[sub])?;
        // Response: sub-function echo + seed bytes
        if resp.is_empty() {
            return Err(ProtocolError::UnexpectedResponse(
                "empty seed response".into(),
            ));
        }
        // First byte is the echoed sub-function
        Ok(resp[1..].to_vec())
    }

    /// Send the computed key for the given security level.
    pub fn send_key(&mut self, level: SecurityLevel, key: &[u8]) -> Result<()> {
        let mut data = Vec::with_capacity(1 + key.len());
        data.push(level.send_key_subfn());
        data.extend_from_slice(key);
        let _ = self.request(0x27, &data)?;
        Ok(())
    }

    /// Full unlock: request seed → compute key → send key.
    pub fn unlock<A: SeedKeyAlgorithm + ?Sized>(
        &mut self,
        algo: &A,
        level: SecurityLevel,
    ) -> Result<()> {
        info!(
            level = ?level,
            algo = algo.name(),
            "security access unlock"
        );
        let seed = self.request_seed(level)?;
        if seed.iter().all(|&b| b == 0) {
            // Already unlocked on many Hondas
            info!("seed is all zeros — ECU already unlocked");
            return Ok(());
        }
        let key = algo.compute_key(&seed, level)?;
        self.send_key(level, &key)?;
        info!("security access granted");
        Ok(())
    }

    // ------------------------------------------------------------------
    // Download sequence scaffolding (0x34 / 0x36 / 0x37)
    // ------------------------------------------------------------------

    /// Request Download (0x34).
    ///
    /// `address` and `size` are big-endian encoded with the standard
    /// dataFormatIdentifier = 0x00, addressAndLengthFormatIdentifier = 0x44
    /// (4-byte address, 4-byte size) which is common on modern Hondas.
    pub fn request_download(&mut self, address: u32, size: u32) -> Result<u16> {
        let mut data = vec![
            0x00, // dataFormatIdentifier (no compression/encryption at UDS level)
            0x44, // addressAndLengthFormatIdentifier
        ];
        data.extend_from_slice(&address.to_be_bytes());
        data.extend_from_slice(&size.to_be_bytes());

        let resp = self.request(0x34, &data)?;
        // Response: lengthFormatIdentifier + maxNumberOfBlockLength
        if resp.is_empty() {
            return Err(ProtocolError::UnexpectedResponse(
                "empty requestDownload response".into(),
            ));
        }
        // lengthFormatIdentifier: high nibble = # bytes in maxNumberOfBlockLength
        let len_fmt = resp[0];
        let len_bytes = ((len_fmt >> 4) & 0x0F) as usize;
        if len_bytes == 0 || resp.len() < 1 + len_bytes {
            return Err(ProtocolError::UnexpectedResponse(format!(
                "requestDownload response too short or invalid lengthFormat 0x{len_fmt:02X}: {resp:02X?}"
            )));
        }
        let mut max_block: u32 = 0;
        for &b in &resp[1..1 + len_bytes] {
            max_block = (max_block << 8) | u32::from(b);
        }
        Ok(max_block.min(u32::from(u16::MAX)) as u16)
    }

    /// Transfer Data (0x36) — one block.
    pub fn transfer_data(&mut self, block_sequence: u8, data: &[u8]) -> Result<()> {
        let mut payload = Vec::with_capacity(1 + data.len());
        payload.push(block_sequence);
        payload.extend_from_slice(data);
        let _ = self.request(0x36, &payload)?;
        Ok(())
    }

    /// Request Transfer Exit (0x37).
    pub fn transfer_exit(&mut self) -> Result<()> {
        let _ = self.request(0x37, &[])?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Routine Control (0x31)
    // ------------------------------------------------------------------

    /// Routine control types (ISO 14229).
    /// StartRoutine / StopRoutine / RequestRoutineResults.
    pub fn routine_control(
        &mut self,
        routine_type: RoutineType,
        routine_id: u16,
        option_record: &[u8],
    ) -> Result<Vec<u8>> {
        let mut data = Vec::with_capacity(3 + option_record.len());
        data.push(routine_type.as_byte());
        data.push((routine_id >> 8) as u8);
        data.push((routine_id & 0xFF) as u8);
        data.extend_from_slice(option_record);

        let resp = self.request(0x31, &data)?;
        // Positive: routineType echo + routineId echo + status record
        Ok(resp)
    }

    /// Start a routine (sub-function 0x01).
    pub fn start_routine(&mut self, routine_id: u16, option_record: &[u8]) -> Result<Vec<u8>> {
        self.routine_control(RoutineType::Start, routine_id, option_record)
    }

    /// Request routine results (sub-function 0x03).
    pub fn request_routine_results(&mut self, routine_id: u16) -> Result<Vec<u8>> {
        self.routine_control(RoutineType::RequestResults, routine_id, &[])
    }

    /// Honda-style flash erase: start routine 0xFF00 (configurable).
    ///
    /// Many Honda SH7058 calibrations use routine ID `0xFF00` for erase.
    /// Polls RequestRoutineResults until complete or attempts exhausted.
    pub fn erase_flash(
        &mut self,
        routine_id: u16,
        max_polls: u32,
        poll_delay_ms: u32,
    ) -> Result<()> {
        info!(
            routine_id = format_args!("0x{routine_id:04X}"),
            max_polls,
            "starting erase routine"
        );
        let _ = self.start_routine(routine_id, &[])?;

        // Only an explicit success byte counts. Anything unrecognised is a
        // failure, because writing after a bad erase can brick the ECU.
        for attempt in 1..=max_polls {
            let resp = self.request_routine_results(routine_id)?;
            match routine_status(&resp, RoutineType::RequestResults, routine_id)? {
                ROUTINE_OK => {
                    info!(attempt, "erase complete");
                    return Ok(());
                }
                0x01 | 0x21 => {
                    debug!(attempt, "erase in progress");
                    std::thread::sleep(std::time::Duration::from_millis(u64::from(
                        poll_delay_ms,
                    )));
                }
                other => {
                    return Err(ProtocolError::Other(format!(
                        "erase routine 0x{routine_id:04X} failed with status 0x{other:02X}"
                    )));
                }
            }
        }
        Err(ProtocolError::Other(format!(
            "erase routine 0x{routine_id:04X} did not complete within {max_polls} polls"
        )))
    }

    /// Post-transfer dependency / checksum check (Honda often uses 0xFF01).
    pub fn check_programming_dependencies(&mut self, routine_id: u16) -> Result<Vec<u8>> {
        info!(
            routine_id = format_args!("0x{routine_id:04X}"),
            "programming dependencies check"
        );
        let resp = self.start_routine(routine_id, &[])?;
        match routine_status(&resp, RoutineType::Start, routine_id)? {
            ROUTINE_OK => Ok(resp),
            other => Err(ProtocolError::Other(format!(
                "dependency check 0x{routine_id:04X} failed with status 0x{other:02X}"
            ))),
        }
    }

    // ------------------------------------------------------------------
    // Request Upload (0x35) — read memory out of the ECU (backup)
    // ------------------------------------------------------------------

    /// Request Upload (0x35) — mirror of RequestDownload for reading.
    ///
    /// Returns the ECU's max block length (same parsing as 0x34).
    pub fn request_upload(&mut self, address: u32, size: u32) -> Result<u16> {
        let mut data = vec![
            0x00, // dataFormatIdentifier
            0x44, // addressAndLengthFormatIdentifier (4+4)
        ];
        data.extend_from_slice(&address.to_be_bytes());
        data.extend_from_slice(&size.to_be_bytes());

        let resp = self.request(0x35, &data)?;
        if resp.is_empty() {
            return Err(ProtocolError::UnexpectedResponse(
                "empty requestUpload response".into(),
            ));
        }
        let len_fmt = resp[0];
        let len_bytes = ((len_fmt >> 4) & 0x0F) as usize;
        if len_bytes == 0 || resp.len() < 1 + len_bytes {
            return Err(ProtocolError::UnexpectedResponse(format!(
                "requestUpload response too short or invalid lengthFormat 0x{len_fmt:02X}"
            )));
        }
        let mut max_block: u32 = 0;
        for &b in &resp[1..1 + len_bytes] {
            max_block = (max_block << 8) | u32::from(b);
        }
        Ok(max_block.min(u32::from(u16::MAX)) as u16)
    }

    /// Transfer Data (0x36) in the upload direction — request next block from ECU.
    ///
    /// For upload, the tester sends only the block sequence counter; the ECU
    /// returns sequence echo + data.
    pub fn transfer_data_upload(&mut self, block_sequence: u8) -> Result<Vec<u8>> {
        let resp = self.request(0x36, &[block_sequence])?;
        // Response: sequence echo + payload
        if resp.is_empty() {
            return Err(ProtocolError::UnexpectedResponse(
                "empty transferData (upload) response".into(),
            ));
        }
        // First byte is sequence counter echo
        Ok(resp[1..].to_vec())
    }

    /// Read a memory region from the ECU into a buffer (backup helper).
    ///
    /// Uses RequestUpload → TransferData loop → TransferExit.
    pub fn read_memory(&mut self, address: u32, size: u32) -> Result<Vec<u8>> {
        if size == 0 {
            return Ok(Vec::new());
        }
        info!(
            address = format_args!("0x{address:X}"),
            size = format_args!("0x{size:X}"),
            "RequestUpload (backup read)"
        );
        let ecu_max = self.request_upload(address, size)?;
        let block_size = if ecu_max > 1 { ecu_max } else { 0x800 };
        // maxNumberOfBlockLength includes the sequence byte
        let data_per_block = (block_size as usize).saturating_sub(1).max(1);

        let mut out = Vec::with_capacity(size as usize);
        let mut seq: u8 = 1;
        while (out.len() as u32) < size {
            let chunk = self.transfer_data_upload(seq)?;
            if chunk.is_empty() {
                return Err(ProtocolError::UnexpectedResponse(
                    "ECU returned empty upload block".into(),
                ));
            }
            out.extend_from_slice(&chunk);
            seq = seq.wrapping_add(1);
            if out.len() > size as usize + data_per_block {
                // Safety: ECU sent more than requested
                break;
            }
        }
        out.truncate(size as usize);
        self.transfer_exit()?;
        info!(bytes = out.len(), "upload complete");
        Ok(out)
    }

    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    pub fn config(&self) -> &UdsConfig {
        &self.config
    }

    pub fn request_can_id(&self) -> u32 {
        self.tx_id
    }

    pub fn response_can_id(&self) -> u32 {
        self.rx_id
    }
}

/// Status byte treated as success. Not yet confirmed on real hardware.
const ROUTINE_OK: u8 = 0x00;

/// Check the routineType / routineId echo and return the first status byte.
fn routine_status(resp: &[u8], kind: RoutineType, routine_id: u16) -> Result<u8> {
    let [hi, lo] = routine_id.to_be_bytes();
    match resp {
        [k, h, l, status, ..] if *k == kind.as_byte() && *h == hi && *l == lo => Ok(*status),
        _ => Err(ProtocolError::UnexpectedResponse(format!(
            "bad routine response: {resp:02X?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use re_honda_transport::mock::MockTransport;
    use re_honda_transport::{CanFrame, ChannelConfig};

    /// Build a positive single-frame response for the mock.
    fn positive_sf(service: u8, data: &[u8]) -> CanFrame {
        let mut frame_data = vec![0u8; 8];
        let total = 1 + data.len(); // SID echo + data
        frame_data[0] = total as u8; // PCI: SF, length
        frame_data[1] = service | 0x40;
        for (i, &b) in data.iter().enumerate() {
            frame_data[2 + i] = b;
        }
        CanFrame::extended(0x18DAF110, frame_data)
    }

    #[test]
    fn session_control_programming() {
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // Positive response to 0x10 0x02 → 0x50 0x02
        mock.push_rx_frame(positive_sf(0x10, &[0x02]));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        client.enter_programming_session().unwrap();

        let sent = mock.sent_frames();
        assert_eq!(sent.len(), 1);
        // SF: length=2, SID=0x10, sub=0x02
        assert_eq!(sent[0].data[0], 0x02);
        assert_eq!(sent[0].data[1], 0x10);
        assert_eq!(sent[0].data[2], 0x02);
        assert_eq!(sent[0].id, 0x18DA10F1);
    }

    #[test]
    fn negative_response_conditions_not_correct() {
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // 0x7F 0x10 0x22
        let mut frame_data = vec![0u8; 8];
        frame_data[0] = 0x03; // SF length 3
        frame_data[1] = 0x7F;
        frame_data[2] = 0x10;
        frame_data[3] = 0x22;
        mock.push_rx_frame(CanFrame::extended(0x18DAF110, frame_data));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        let err = client.enter_programming_session().unwrap_err();
        match err {
            ProtocolError::NegativeResponse { code, name, .. } => {
                assert_eq!(code, 0x22);
                assert_eq!(name, "conditionsNotCorrect");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn request_seed_and_key_flow() {
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // Seed response: 0x67 0x01 + 4-byte seed
        mock.push_rx_frame(positive_sf(0x27, &[0x01, 0xDE, 0xAD, 0xBE, 0xEF]));
        // Key accepted: 0x67 0x02
        mock.push_rx_frame(positive_sf(0x27, &[0x02]));

        let mut client = UdsClient::for_ecu(&mut mock, 0x10);
        let seed = client.request_seed(SecurityLevel::Level01).unwrap();
        assert_eq!(seed, vec![0xDE, 0xAD, 0xBE, 0xEF]);

        client
            .send_key(SecurityLevel::Level01, &[0x01, 0x02, 0x03, 0x04])
            .unwrap();
    }

    #[test]
    fn config_from_rwd_style_address() {
        let cfg = UdsConfig::from_ecu_address(0x11);
        assert_eq!(cfg.request_id(), 0x18DA11F1);
        assert_eq!(cfg.response_id(), 0x18DAF111);
    }
}
