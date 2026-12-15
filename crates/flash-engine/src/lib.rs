//! # re-honda-flash-engine
//!
//! High-level reflash orchestration for Re:Honda.
//!
//! Owns the flash state machine, safety gates, dry-run mode, and the
//! download / transfer sequence built on top of the UDS client.
//!
//! See `docs/03-flash-engine.md` for the full design.

#![warn(clippy::all)]

use re_honda_firmware::Firmware;
use re_honda_protocol::{
    SecurityLevel, SeedKeyAlgorithm, UdsClient,
};
use re_honda_transport::CanTransport;
use std::fmt;
use tracing::{info, warn};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors from the flash engine.
#[derive(Debug, Clone)]
pub enum FlashError {
    /// Safety check failed (voltage, dry-run gate, etc.).
    Safety(String),
    /// Firmware validation failed.
    Validation(String),
    /// The ECU rejected a step.
    EcuRejected(String),
    /// Protocol / UDS error.
    Protocol(String),
    /// Unexpected state transition.
    State(String),
    /// Other error.
    Other(String),
}

impl fmt::Display for FlashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Safety(m) => write!(f, "safety check failed: {m}"),
            Self::Validation(m) => write!(f, "validation failed: {m}"),
            Self::EcuRejected(m) => write!(f, "ECU rejected operation: {m}"),
            Self::Protocol(m) => write!(f, "protocol error: {m}"),
            Self::State(m) => write!(f, "state error: {m}"),
            Self::Other(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for FlashError {}

impl From<re_honda_protocol::ProtocolError> for FlashError {
    fn from(e: re_honda_protocol::ProtocolError) -> Self {
        Self::Protocol(e.to_string())
    }
}

impl From<re_honda_firmware::FirmwareError> for FlashError {
    fn from(e: re_honda_firmware::FirmwareError) -> Self {
        Self::Validation(e.to_string())
    }
}

/// Result type for flash operations.
pub type Result<T> = std::result::Result<T, FlashError>;

// ---------------------------------------------------------------------------
// Options & state
// ---------------------------------------------------------------------------

/// Configuration / options for a flash operation.
#[derive(Debug, Clone)]
pub struct FlashOptions {
    /// If true, only perform unlock — never erase or write.
    pub dry_run: bool,
    /// Minimum acceptable battery voltage.
    pub min_voltage: f32,
    /// Whether programming voltage (pin 12) is allowed.
    pub allow_programming_voltage: bool,
    /// Preferred security level for unlock.
    pub security_level: SecurityLevel,
    /// Max block size override (0 = use ECU-reported max from RequestDownload).
    pub max_block_size: u16,
    /// Routine ID for flash erase (Honda SH7058 often uses 0xFF00).
    pub erase_routine_id: u16,
    /// Routine ID for post-write dependency / checksum check (often 0xFF01).
    pub check_routine_id: u16,
    /// Max polls while waiting for erase to finish.
    pub erase_max_polls: u32,
    /// Optional path: if set, read current ECU memory and write it here
    /// *before* erase (stock backup for enthusiasts).
    pub backup_path: Option<std::path::PathBuf>,
    /// Memory region to backup (defaults to firmware start/size when None).
    pub backup_address: Option<u32>,
    /// Size of region to backup (defaults to firmware size when None).
    pub backup_size: Option<u32>,
}

impl Default for FlashOptions {
    fn default() -> Self {
        Self {
            dry_run: true, // safest default for scaffolding
            min_voltage: 11.5,
            allow_programming_voltage: false,
            security_level: SecurityLevel::Level01,
            max_block_size: 0,
            erase_routine_id: 0xFF00,
            check_routine_id: 0xFF01,
            erase_max_polls: 60,
            backup_path: None,
            backup_address: None,
            backup_size: None,
        }
    }
}

/// High-level state of a flash session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashState {
    /// Not started.
    Idle,
    /// Transport open, voltage checked.
    Connected,
    /// Extended diagnostic session active.
    SessionExtended,
    /// Security Access granted.
    SecurityUnlocked,
    /// Programming session active.
    ProgrammingSession,
    /// Stock image read from ECU (backup complete).
    BackedUp,
    /// Flash erased (or erase skipped for dry-run).
    Erased,
    /// RequestDownload accepted.
    DownloadAccepted,
    /// Transferring data blocks.
    Transferring,
    /// TransferExit done.
    TransferComplete,
    /// Finished successfully.
    Finished,
    /// Aborted due to error.
    Failed,
}

impl fmt::Display for FlashState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Progress event emitted during a flash.
#[derive(Debug, Clone)]
pub enum FlashProgress {
    /// State transition.
    State(FlashState),
    /// Human-readable status line.
    Message(String),
    /// Block transfer progress.
    Block {
        /// Current block sequence counter.
        index: u8,
        /// Bytes written so far.
        bytes_sent: u32,
        /// Total payload size.
        total: u32,
    },
}

/// Optional progress callback.
pub type ProgressFn = Box<dyn FnMut(FlashProgress) + Send>;

// ---------------------------------------------------------------------------
// Flash session
// ---------------------------------------------------------------------------

/// Orchestrates a single flash attempt against one ECU.
pub struct FlashSession<'a, T: CanTransport + ?Sized> {
    client: UdsClient<'a, T>,
    firmware: &'a Firmware,
    options: FlashOptions,
    state: FlashState,
    on_progress: Option<ProgressFn>,
}

impl<'a, T: CanTransport + ?Sized> FlashSession<'a, T> {
    /// Create a new session. Does not talk to the ECU yet.
    pub fn new(
        client: UdsClient<'a, T>,
        firmware: &'a Firmware,
        options: FlashOptions,
    ) -> Self {
        Self {
            client,
            firmware,
            options,
            state: FlashState::Idle,
            on_progress: None,
        }
    }

    /// Attach a progress callback.
    pub fn with_progress(mut self, cb: ProgressFn) -> Self {
        self.on_progress = Some(cb);
        self
    }

    pub fn state(&self) -> FlashState {
        self.state
    }

    fn emit(&mut self, event: FlashProgress) {
        if let Some(cb) = self.on_progress.as_mut() {
            cb(event);
        }
    }

    fn set_state(&mut self, state: FlashState) {
        self.state = state;
        self.emit(FlashProgress::State(state));
        info!(?state, "flash state");
    }

    // ------------------------------------------------------------------
    // Public entry points
    // ------------------------------------------------------------------

    /// Run the full sequence according to `options`.
    ///
    /// Dry-run stops after security unlock.
    pub fn run<A: SeedKeyAlgorithm + ?Sized>(&mut self, algo: &A, battery_voltage: f32) -> Result<()> {
        self.preflight(battery_voltage)?;
        self.connect()?;
        self.enter_extended()?;
        self.unlock(algo)?;

        if self.options.dry_run {
            self.emit(FlashProgress::Message(
                "dry-run: stopping after unlock (no erase / write)".into(),
            ));
            self.set_state(FlashState::Finished);
            return Ok(());
        }

        if self.options.allow_programming_voltage {
            warn!("programming voltage requested — not yet driven by transport layer");
        }

        self.enter_programming()?;
        self.backup_if_requested()?;
        self.erase()?;
        self.download_and_transfer()?;
        self.post_check()?;
        self.set_state(FlashState::Finished);
        Ok(())
    }

    /// Read the current tune out of the ECU and write a raw `.bin` backup.
    ///
    /// Can be called standalone after unlock + programming session, or as
    /// part of `run()` when `options.backup_path` is set.
    pub fn backup_to_file(&mut self, path: &std::path::Path) -> Result<u32> {
        let address = self
            .options
            .backup_address
            .unwrap_or(self.firmware.start_address);
        let size = self
            .options
            .backup_size
            .unwrap_or(self.firmware.size);

        self.emit(FlashProgress::Message(format!(
            "backing up ECU memory 0x{address:X}..+0x{size:X} → {}",
            path.display()
        )));

        let data = self.client.read_memory(address, size)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    FlashError::Other(format!("create backup dir: {e}"))
                })?;
            }
        }
        std::fs::write(path, &data).map_err(|e| {
            FlashError::Other(format!("write backup {}: {e}", path.display()))
        })?;

        self.emit(FlashProgress::Message(format!(
            "backup written: {} ({} bytes)",
            path.display(),
            data.len()
        )));
        self.set_state(FlashState::BackedUp);
        Ok(data.len() as u32)
    }


    /// Unlock only (same as dry-run path).
    pub fn unlock_only<A: SeedKeyAlgorithm + ?Sized>(
        &mut self,
        algo: &A,
        battery_voltage: f32,
    ) -> Result<()> {
        let mut opts = self.options.clone();
        opts.dry_run = true;
        self.options = opts;
        self.run(algo, battery_voltage)
    }

    // ------------------------------------------------------------------
    // Steps
    // ------------------------------------------------------------------

    fn preflight(&mut self, battery_voltage: f32) -> Result<()> {
        self.emit(FlashProgress::Message(format!(
            "preflight: battery={battery_voltage:.1} V  dry_run={}  firmware={}",
            self.options.dry_run,
            self.firmware.part_number
        )));

        if battery_voltage < self.options.min_voltage {
            return Err(FlashError::Safety(format!(
                "battery {battery_voltage:.1} V is below minimum {:.1} V",
                self.options.min_voltage
            )));
        }

        self.firmware.validate().map_err(|e| {
            FlashError::Validation(e.to_string())
        })?;

        if self.firmware.data.is_empty() {
            return Err(FlashError::Validation("empty firmware payload".into()));
        }

        self.emit(FlashProgress::Message(format!(
            "firmware OK: start=0x{:X} size=0x{:X} ecu=0x{:02X}",
            self.firmware.start_address,
            self.firmware.size,
            self.firmware.ecu_address
        )));
        Ok(())
    }

    fn connect(&mut self) -> Result<()> {
        // Transport is assumed already open by the caller.
        self.set_state(FlashState::Connected);
        Ok(())
    }

    fn enter_extended(&mut self) -> Result<()> {
        self.emit(FlashProgress::Message(
            "entering extended diagnostic session (0x10 0x03)".into(),
        ));
        self.client.enter_extended_session()?;
        self.client.tester_present(false)?;
        self.set_state(FlashState::SessionExtended);
        Ok(())
    }

    fn unlock<A: SeedKeyAlgorithm + ?Sized>(&mut self, algo: &A) -> Result<()> {
        let level = self.options.security_level;
        self.emit(FlashProgress::Message(format!(
            "security access {level:?} via '{}'",
            algo.name()
        )));
        self.client.unlock(algo, level)?;
        self.set_state(FlashState::SecurityUnlocked);
        Ok(())
    }

    fn enter_programming(&mut self) -> Result<()> {
        self.emit(FlashProgress::Message(
            "entering programming session (0x10 0x02)".into(),
        ));
        self.client.enter_programming_session()?;
        self.set_state(FlashState::ProgrammingSession);
        Ok(())
    }

    fn backup_if_requested(&mut self) -> Result<()> {
        if let Some(path) = self.options.backup_path.clone() {
            self.backup_to_file(&path)?;
        } else {
            self.emit(FlashProgress::Message(
                "no backup path set — skipping stock backup".into(),
            ));
        }
        Ok(())
    }

    /// Erase flash via RoutineControl 0x31 (start + poll results).
    ///
    /// Default routine ID is `0xFF00` (common on Honda SH7058). Override with
    /// `FlashOptions::erase_routine_id` when a profile needs a different ID.
    fn erase(&mut self) -> Result<()> {
        let rid = self.options.erase_routine_id;
        self.emit(FlashProgress::Message(format!(
            "erase routine 0x31 start 0x{rid:04X} (max_polls={})",
            self.options.erase_max_polls
        )));
        self.client.erase_flash(rid, self.options.erase_max_polls, 100)?;
        self.set_state(FlashState::Erased);
        Ok(())
    }

    fn post_check(&mut self) -> Result<()> {
        let rid = self.options.check_routine_id;
        self.emit(FlashProgress::Message(format!(
            "programming dependencies check 0x31 0x{rid:04X}"
        )));
        let status = self.client.check_programming_dependencies(rid)?;
        self.emit(FlashProgress::Message(format!(
            "check status: {status:02X?}"
        )));
        Ok(())
    }

    /// RequestDownload → TransferData loop → TransferExit.
    fn download_and_transfer(&mut self) -> Result<()> {
        let address = self.firmware.start_address;
        let size = self.firmware.size;
        let payload = &self.firmware.data;

        if payload.len() as u32 != size {
            return Err(FlashError::Validation(format!(
                "firmware size field {size} != data.len() {}",
                payload.len()
            )));
        }

        self.emit(FlashProgress::Message(format!(
            "RequestDownload addr=0x{address:X} size=0x{size:X}"
        )));

        let ecu_max = self.client.request_download(address, size)?;
        let block_size = if self.options.max_block_size > 0 {
            self.options.max_block_size.min(ecu_max)
        } else if ecu_max > 0 {
            ecu_max
        } else {
            0x800 // common Honda default
        };

        // UDS maxNumberOfBlockLength includes the sequence counter byte
        let data_per_block = (block_size as usize).saturating_sub(1).max(1);

        self.emit(FlashProgress::Message(format!(
            "ECU max block={ecu_max}  using data_per_block={data_per_block}"
        )));
        self.set_state(FlashState::DownloadAccepted);
        self.set_state(FlashState::Transferring);

        let mut offset = 0usize;
        let mut seq: u8 = 1; // UDS block sequence starts at 1
        let total = payload.len() as u32;

        while offset < payload.len() {
            let end = (offset + data_per_block).min(payload.len());
            let chunk = &payload[offset..end];

            self.client.transfer_data(seq, chunk)?;

            offset = end;
            self.emit(FlashProgress::Block {
                index: seq,
                bytes_sent: offset as u32,
                total,
            });

            seq = seq.wrapping_add(1);
            if seq == 0 {
                seq = 0; // some ECUs accept 0 after 0xFF; keep wrapping natural
            }
        }

        self.emit(FlashProgress::Message("TransferExit (0x37)".into()));
        self.client.transfer_exit()?;
        self.set_state(FlashState::TransferComplete);

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helpers for CLI / tests
// ---------------------------------------------------------------------------

/// Default progress printer (stdout).
pub fn print_progress(event: FlashProgress) {
    match event {
        FlashProgress::State(s) => println!("  [state] {s}"),
        FlashProgress::Message(m) => println!("  • {m}"),
        FlashProgress::Block {
            index,
            bytes_sent,
            total,
        } => {
            let pct = if total > 0 {
                (bytes_sent as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            // Throttle: print every 16 blocks or on completion
            if index % 16 == 0 || bytes_sent == total {
                println!(
                    "  → block {index:3}  {bytes_sent}/{total}  ({pct:.1}%)"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use re_honda_protocol::honda_response_id;
    use re_honda_transport::mock::MockTransport;
    use re_honda_transport::{CanFrame, ChannelConfig};

    fn sf_positive(resp_id: u32, service: u8, data: &[u8]) -> CanFrame {
        let mut frame_data = vec![0u8; 8];
        let total = 1 + data.len();
        frame_data[0] = total as u8;
        frame_data[1] = service | 0x40;
        for (i, &b) in data.iter().enumerate() {
            if 2 + i < 8 {
                frame_data[2 + i] = b;
            }
        }
        CanFrame::extended(resp_id, frame_data)
    }

    fn tiny_firmware() -> Firmware {
        // Minimal SH7058-shaped payload is huge; use a small synthetic for
        // download scaffolding tests and skip validate()'s SH7058 check
        // by using a non-standard start address.
        Firmware {
            format: re_honda_firmware::FirmwareFormat::Bin,
            part_number: "TEST-TINY".into(),
            calibrations: vec!["TEST-TINY".into()],
            start_address: 0x10000,
            size: 32,
            data: vec![0xAAu8; 32],
            ecu_address: 0x10,
            cvn: 0,
        }
    }

    /// Simple seed/key that XORs seed with 0xFF.
    struct XorAlgo;
    impl SeedKeyAlgorithm for XorAlgo {
        fn compute_key(
            &self,
            seed: &[u8],
            _level: SecurityLevel,
        ) -> re_honda_protocol::Result<Vec<u8>> {
            Ok(seed.iter().map(|b| b ^ 0xFF).collect())
        }
        fn name(&self) -> &str {
            "xor_test"
        }
    }

    #[test]
    fn dry_run_stops_after_unlock() {
        let resp = honda_response_id(0x10);
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();

        // extended session, tester present, seed, key
        mock.push_rx_frame(sf_positive(resp, 0x10, &[0x03]));
        mock.push_rx_frame(sf_positive(resp, 0x3E, &[0x00]));
        mock.push_rx_frame(sf_positive(resp, 0x27, &[0x01, 0x12, 0x34]));
        mock.push_rx_frame(sf_positive(resp, 0x27, &[0x02]));

        let fw = tiny_firmware();
        let client = UdsClient::for_ecu(&mut mock, 0x10);
        let opts = FlashOptions {
            dry_run: true,
            ..Default::default()
        };
        let mut session = FlashSession::new(client, &fw, opts);
        session.run(&XorAlgo, 12.6).unwrap();
        assert_eq!(session.state(), FlashState::Finished);
    }

    #[test]
    fn low_voltage_aborts() {
        let mut mock = MockTransport::new();
        mock.open(&ChannelConfig::default()).unwrap();
        let fw = tiny_firmware();
        let client = UdsClient::for_ecu(&mut mock, 0x10);
        let mut session = FlashSession::new(client, &fw, FlashOptions::default());
        let err = session.run(&XorAlgo, 10.0).unwrap_err();
        match err {
            FlashError::Safety(_) => {}
            other => panic!("expected Safety, got {other}"),
        }
    }

    #[test]
    fn full_download_sequence_on_simulator() {
        use re_honda_simulator::{EcuSimulator, SimConfig};

        let mut sim = EcuSimulator::new(SimConfig {
            ecu_address: 0x10,
            max_block: 8,
            ..Default::default()
        });
        sim.open(&ChannelConfig::default()).unwrap();

        let fw = tiny_firmware();
        let client = UdsClient::for_ecu(&mut sim, 0x10);
        let opts = FlashOptions {
            dry_run: false,
            max_block_size: 8,
            ..Default::default()
        };
        let mut session = FlashSession::new(client, &fw, opts);
        session.run(&XorAlgo, 12.6).unwrap();
        assert_eq!(session.state(), FlashState::Finished);
        drop(session);
        assert!(sim.was_erased());
        assert!(sim.transfer_exited());
        assert!(sim.dependencies_checked());
        assert_eq!(sim.received_firmware(), fw.data.as_slice());
    }

    #[test]
    fn backup_reads_memory_to_file() {
        use re_honda_simulator::{EcuSimulator, SimConfig};

        let fw = tiny_firmware();
        let mut sim = EcuSimulator::new(SimConfig {
            ecu_address: 0x10,
            rom_base: fw.start_address,
            rom: vec![0x5Au8; 64],
            max_block: 8,
            ..Default::default()
        });
        sim.open(&ChannelConfig::default()).unwrap();

        let dir = std::env::temp_dir().join("re-honda-test-backup");
        let _ = std::fs::create_dir_all(&dir);
        let backup = dir.join("stock.bin");
        let _ = std::fs::remove_file(&backup);

        let client = UdsClient::for_ecu(&mut sim, 0x10);
        let opts = FlashOptions {
            dry_run: false,
            max_block_size: 8,
            backup_path: Some(backup.clone()),
            ..Default::default()
        };
        let mut session = FlashSession::new(client, &fw, opts);
        session.run(&XorAlgo, 12.6).unwrap();
        assert_eq!(session.state(), FlashState::Finished);
        let data = std::fs::read(&backup).expect("backup file");
        assert_eq!(data.len(), 32);
        assert!(data.iter().all(|&b| b == 0x5A));
    }

    #[test]
    fn default_options_are_safe() {
        let opts = FlashOptions::default();
        assert!(opts.dry_run);
        assert!(!opts.allow_programming_voltage);
        assert!(opts.min_voltage >= 11.5);
    }
}
