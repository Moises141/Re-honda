//! Glue between the GUI and library APIs via `EcuSimulator`, running on worker threads.

use eframe::egui;
use re_honda_ecu_db::algorithm_by_id;
use re_honda_firmware::Firmware;
use re_honda_flash_engine::{FlashOptions, FlashProgress, FlashSession, FlashState};
use re_honda_protocol::{SecurityLevel, UdsClient};
use re_honda_simulator::{EcuSimulator, SimConfig};
use re_honda_transport::{CanTransport, ChannelConfig};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StepStatus {
    #[default]
    Idle,
    Running,
    Done,
    Failed,
    Skipped,
}

impl StepStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Running => "Running",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProbeState {
    pub ecu_address: u8,
    pub do_unlock: bool,
    pub steps: [StepStatus; 5],
    pub cal_id: String,
    pub last_error: Option<String>,
}

impl Default for ProbeState {
    fn default() -> Self {
        Self {
            ecu_address: 0x10,
            do_unlock: true,
            steps: [StepStatus::Idle; 5],
            cal_id: String::new(),
            last_error: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BackupState {
    pub ecu_address: u8,
    pub address: u32,
    pub size: u32,
    pub output: PathBuf,
    pub steps: [StepStatus; 3],
    pub bytes_written: u32,
    pub last_error: Option<String>,
}

impl Default for BackupState {
    fn default() -> Self {
        Self {
            ecu_address: 0x10,
            address: 0x8000,
            size: 0x1000,
            output: PathBuf::from("stock-backup.bin"),
            steps: [StepStatus::Idle; 3],
            bytes_written: 0,
            last_error: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FlashUiState {
    pub firmware_path: PathBuf,
    pub backup_path: PathBuf,
    pub do_backup: bool,
    pub dry_run: bool,
    pub steps: [StepStatus; 8],
    pub progress_pct: f32,
    pub block_info: String,
    pub last_error: Option<String>,
    pub firmware_summary: String,
}

impl Default for FlashUiState {
    fn default() -> Self {
        Self {
            firmware_path: PathBuf::new(),
            backup_path: PathBuf::from("stock-before-flash.bin"),
            do_backup: true,
            dry_run: true,
            steps: [StepStatus::Idle; 8],
            progress_pct: 0.0,
            block_info: String::new(),
            last_error: None,
            firmware_summary: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Probe,
    Backup,
    Flash,
    Sniff,
}

/// Live events streamed from background worker threads to the GUI.
#[derive(Debug, Clone)]
pub enum UiEvent {
    Log(String),
    Voltage(f32),
    ProbeStep(usize, StepStatus),
    ProbeCalId(String),
    BackupStep(usize, StepStatus),
    BackupBytes(u32),
    FlashStep(usize, StepStatus),
    FlashFirmwareSummary(String),
    FlashProgress { pct: f32, block_info: String },
    /// One captured CAN frame from a live or simulated sniff.
    Frame {
        t_ms: u64,
        tx: bool,
        id: u32,
        extended: bool,
        data: Vec<u8>,
    },
    Finished { kind: JobKind, error: Option<String> },
}

fn open_sim(ecu_address: u8, rom_base: u32, rom_len: usize) -> Result<EcuSimulator, String> {
    let mut sim = EcuSimulator::new(SimConfig {
        ecu_address,
        rom_base,
        rom: SimConfig::demo_rom(rom_len.max(0x100)),
        max_block: 0x0080,
        ..SimConfig::default()
    });
    sim.open(&ChannelConfig::default())
        .map_err(|e| e.to_string())?;
    Ok(sim)
}

/// Spawn Probe on a background thread and stream `UiEvent`s back to the UI.
pub fn spawn_probe(state: ProbeState, tx: Sender<UiEvent>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let emit = |ev: UiEvent| {
            let _ = tx.send(ev);
            ctx.request_repaint();
        };
        let err = run_probe_with(&state, &emit).err();
        emit(UiEvent::Finished {
            kind: JobKind::Probe,
            error: err,
        });
    });
}

/// Spawn Backup on a background thread and stream `UiEvent`s back to the UI.
pub fn spawn_backup(state: BackupState, tx: Sender<UiEvent>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let emit = |ev: UiEvent| {
            let _ = tx.send(ev);
            ctx.request_repaint();
        };
        let err = run_backup_with(&state, &emit).err();
        emit(UiEvent::Finished {
            kind: JobKind::Backup,
            error: err,
        });
    });
}

/// Spawn Flash on a background thread and stream live `FlashProgress` to the UI.
pub fn spawn_flash(state: FlashUiState, tx: Sender<UiEvent>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let emit: Arc<dyn Fn(UiEvent) + Send + Sync> = Arc::new(move |ev: UiEvent| {
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
        let err = run_flash_with(&state, emit.clone()).err();
        emit(UiEvent::Finished {
            kind: JobKind::Flash,
            error: err,
        });
    });
}

/// Run Probe against EcuSimulator, streaming progress via `emit`.
pub fn run_probe_with(state: &ProbeState, emit: &(dyn Fn(UiEvent) + Send + Sync)) -> Result<f32, String> {
    emit(UiEvent::ProbeStep(0, StepStatus::Running));
    emit(UiEvent::Log("Probe: opening EcuSimulator…".into()));
    let mut sim = open_sim(state.ecu_address, 0x8000, 0x1000)?;
    emit(UiEvent::ProbeStep(0, StepStatus::Done));

    let voltage = sim.read_battery_voltage().map_err(|e| e.to_string())?;
    emit(UiEvent::Voltage(voltage));
    emit(UiEvent::ProbeStep(1, StepStatus::Done));
    emit(UiEvent::Log(format!("Probe: battery {voltage:.1} V")));

    let mut client = UdsClient::for_ecu(&mut sim, state.ecu_address);

    emit(UiEvent::ProbeStep(2, StepStatus::Running));
    client
        .enter_extended_session()
        .map_err(|e| e.to_string())?;
    client.tester_present(false).map_err(|e| e.to_string())?;
    emit(UiEvent::ProbeStep(2, StepStatus::Done));
    emit(UiEvent::Log("Probe: extended session OK".into()));

    if state.do_unlock {
        emit(UiEvent::ProbeStep(3, StepStatus::Running));
        let algo = algorithm_by_id("honda_algo1").ok_or("honda_algo1 missing")?;
        client
            .unlock(algo.as_ref(), SecurityLevel::Level01)
            .map_err(|e| e.to_string())?;
        emit(UiEvent::ProbeStep(3, StepStatus::Done));
        emit(UiEvent::Log("Probe: security access OK".into()));
    } else {
        emit(UiEvent::ProbeStep(3, StepStatus::Skipped));
        emit(UiEvent::Log("Probe: unlock skipped".into()));
    }

    emit(UiEvent::ProbeStep(4, StepStatus::Running));
    match client.read_data_by_identifier(0xF181) {
        Ok(data) => {
            let cal = String::from_utf8_lossy(&data).trim().to_string();
            emit(UiEvent::ProbeCalId(cal.clone()));
            emit(UiEvent::ProbeStep(4, StepStatus::Done));
            emit(UiEvent::Log(format!("Probe: calibration ID = {cal}")));
        }
        Err(e) => {
            emit(UiEvent::ProbeStep(4, StepStatus::Failed));
            emit(UiEvent::Log(format!("Probe: RDBI failed: {e}")));
            return Err(e.to_string());
        }
    }

    emit(UiEvent::Log(format!("Probe complete (sim state {:?})", sim.state())));
    Ok(voltage)
}

/// Backup stock image via RequestUpload on the simulator, streaming progress via `emit`.
pub fn run_backup_with(state: &BackupState, emit: &(dyn Fn(UiEvent) + Send + Sync)) -> Result<f32, String> {
    let read_size = state.size.min(0x2000);
    let mut sim = open_sim(state.ecu_address, state.address, read_size as usize)?;
    let voltage = sim.read_battery_voltage().map_err(|e| e.to_string())?;
    emit(UiEvent::Voltage(voltage));
    let algo = algorithm_by_id("honda_algo1").ok_or("honda_algo1 missing")?;
    let mut client = UdsClient::for_ecu(&mut sim, state.ecu_address);

    emit(UiEvent::BackupStep(0, StepStatus::Running));
    client
        .enter_extended_session()
        .map_err(|e| e.to_string())?;
    client.tester_present(false).map_err(|e| e.to_string())?;
    client
        .unlock(algo.as_ref(), SecurityLevel::Level01)
        .map_err(|e| e.to_string())?;
    client
        .enter_programming_session()
        .map_err(|e| e.to_string())?;
    emit(UiEvent::BackupStep(0, StepStatus::Done));
    emit(UiEvent::Log("Backup: unlocked + programming session".into()));

    emit(UiEvent::BackupStep(1, StepStatus::Running));
    emit(UiEvent::Log(format!(
        "Backup: reading 0x{:X} + 0x{read_size:X}",
        state.address
    )));
    let data = client
        .read_memory(state.address, read_size)
        .map_err(|e| e.to_string())?;
    emit(UiEvent::BackupStep(1, StepStatus::Done));

    emit(UiEvent::BackupStep(2, StepStatus::Running));
    if let Some(parent) = state.output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::write(&state.output, &data).map_err(|e| e.to_string())?;
    emit(UiEvent::BackupBytes(data.len() as u32));
    emit(UiEvent::BackupStep(2, StepStatus::Done));
    emit(UiEvent::Log(format!(
        "Backup: wrote {} ({} bytes)",
        state.output.display(),
        data.len()
    )));
    Ok(voltage)
}

/// Flash via FlashSession on EcuSimulator, streaming live progress via `emit`.
pub fn run_flash_with(
    state: &FlashUiState,
    emit: Arc<dyn Fn(UiEvent) + Send + Sync>,
) -> Result<f32, String> {
    if state.firmware_path.as_os_str().is_empty() || !state.firmware_path.exists() {
        return Err("choose a firmware file first".into());
    }

    emit(UiEvent::FlashStep(0, StepStatus::Running));
    let fw = Firmware::load(&state.firmware_path).map_err(|e| e.to_string())?;
    fw.validate().map_err(|e| e.to_string())?;
    let summary = fw.summary();
    emit(UiEvent::FlashFirmwareSummary(summary.clone()));
    emit(UiEvent::FlashStep(0, StepStatus::Done));
    emit(UiEvent::Log(format!("Flash: loaded {summary}")));

    let mut fw_sim = fw.clone();
    let sim_cap = 0x400usize;
    if !state.dry_run && fw_sim.data.len() > sim_cap {
        emit(UiEvent::Log(format!(
            "Flash: simulating first {sim_cap} bytes of {} byte image",
            fw_sim.data.len()
        )));
        fw_sim.data.truncate(sim_cap);
        fw_sim.size = sim_cap as u32;
    }

    let mut sim = open_sim(
        fw_sim.ecu_address,
        fw_sim.start_address,
        fw_sim.size.max(0x100) as usize,
    )?;
    let voltage = sim.read_battery_voltage().map_err(|e| e.to_string())?;
    emit(UiEvent::Voltage(voltage));
    emit(UiEvent::FlashStep(1, StepStatus::Done));
    emit(UiEvent::Log(format!("Flash: battery {voltage:.1} V (EcuSimulator)")));

    let opts = FlashOptions {
        dry_run: state.dry_run,
        security_level: SecurityLevel::Level01,
        max_block_size: 0x80,
        backup_path: if state.do_backup && !state.dry_run {
            Some(state.backup_path.clone())
        } else {
            None
        },
        backup_address: Some(fw_sim.start_address),
        backup_size: Some(fw_sim.size),
        ..Default::default()
    };

    let algo = algorithm_by_id("honda_algo1").ok_or("honda_algo1 missing")?;

    emit(UiEvent::FlashStep(2, StepStatus::Running));
    emit(UiEvent::FlashStep(3, StepStatus::Running));
    if state.dry_run {
        emit(UiEvent::FlashStep(4, StepStatus::Skipped));
        emit(UiEvent::FlashStep(5, StepStatus::Skipped));
        emit(UiEvent::FlashStep(6, StepStatus::Skipped));
        emit(UiEvent::FlashStep(7, StepStatus::Skipped));
    } else if !state.do_backup {
        emit(UiEvent::FlashStep(4, StepStatus::Skipped));
    }

    let emit_cb = Arc::clone(&emit);
    let client = UdsClient::for_ecu(&mut sim, fw_sim.ecu_address);
    let mut session = FlashSession::new(client, &fw_sim, opts).with_progress(Box::new(
        move |ev: FlashProgress| match ev {
            FlashProgress::State(FlashState::SessionExtended) => {
                emit_cb(UiEvent::FlashStep(2, StepStatus::Done));
            }
            FlashProgress::State(FlashState::SecurityUnlocked) => {
                emit_cb(UiEvent::FlashStep(3, StepStatus::Done));
            }
            FlashProgress::State(FlashState::BackedUp) => {
                emit_cb(UiEvent::FlashStep(4, StepStatus::Done));
            }
            FlashProgress::State(FlashState::Erased) => {
                emit_cb(UiEvent::FlashStep(5, StepStatus::Done));
            }
            FlashProgress::State(FlashState::Transferring) => {
                emit_cb(UiEvent::FlashStep(6, StepStatus::Running));
            }
            FlashProgress::State(FlashState::TransferComplete) => {
                emit_cb(UiEvent::FlashStep(6, StepStatus::Done));
            }
            FlashProgress::Block {
                index,
                bytes_sent,
                total,
            } => {
                let pct = if total > 0 {
                    (bytes_sent as f32 / total as f32) * 100.0
                } else {
                    0.0
                };
                emit_cb(UiEvent::FlashProgress {
                    pct,
                    block_info: format!("Block {index} · {bytes_sent}/{total} ({pct:.0}%)"),
                });
            }
            FlashProgress::Message(msg) => emit_cb(UiEvent::Log(msg)),
            _ => {}
        },
    ));

    let result = session.run(algo.as_ref(), voltage);
    let final_state = session.state();
    drop(session);

    match result {
        Ok(()) => {
            if !state.dry_run {
                emit(UiEvent::FlashStep(7, StepStatus::Done));
            }
            emit(UiEvent::FlashStep(2, StepStatus::Done));
            emit(UiEvent::FlashStep(3, StepStatus::Done));
            emit(UiEvent::Log(format!(
                "Flash session finished: {final_state:?} (sim erased={})",
                sim.was_erased()
            )));
            Ok(voltage)
        }
        Err(e) => {
            emit(UiEvent::Log(format!("Flash FAILED: {e}")));
            Err(e.to_string())
        }
    }
}

pub fn load_firmware_summary(path: &Path) -> Result<String, String> {
    let fw = Firmware::load(path).map_err(|e| e.to_string())?;
    fw.validate().map_err(|e| e.to_string())?;
    Ok(fw.summary())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn run_probe_with_streams_events() {
        let events: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());
        let state = ProbeState::default();
        let v = run_probe_with(&state, &|ev| {
            events.lock().unwrap().push(ev);
        })
        .unwrap();
        assert!(v >= 12.0);
        let captured = events.into_inner().unwrap();
        assert!(captured
            .iter()
            .any(|e| matches!(e, UiEvent::ProbeCalId(cal) if cal == "R40-SIM")));
        assert!(captured
            .iter()
            .any(|e| matches!(e, UiEvent::ProbeStep(4, StepStatus::Done))));
    }

    #[test]
    fn run_backup_with_writes_demo_rom() {
        let dir = std::env::temp_dir().join("re-honda-gui-backup-test");
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("backup.bin");
        let _ = std::fs::remove_file(&out);

        let events: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());
        let state = BackupState {
            size: 0x100,
            output: out.clone(),
            ..Default::default()
        };
        run_backup_with(&state, &|ev| {
            events.lock().unwrap().push(ev);
        })
        .unwrap();

        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(bytes, SimConfig::demo_rom(0x100));
        assert!(events
            .into_inner()
            .unwrap()
            .iter()
            .any(|e| matches!(e, UiEvent::BackupBytes(256))));
    }
}


/// Parameters for a live or simulated sniff.
#[derive(Clone, Debug)]
pub struct SniffRequest {
    pub simulate: bool,
    pub adapter: String,
    pub seconds: u32,
    pub ecu_address: u8,
}

/// Stream raw frames into the Logs tab. Simulate uses EcuSimulator;
/// live tries SocketCAN (`can0`, `socketcan:vcan0`, …).
pub fn spawn_sniff(req: SniffRequest, tx: Sender<UiEvent>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let emit = |ev: UiEvent| {
            let _ = tx.send(ev);
            ctx.request_repaint();
        };
        let err = run_sniff(&req, &emit).err();
        emit(UiEvent::Finished {
            kind: JobKind::Sniff,
            error: err,
        });
    });
}

fn emit_captured(emit: &(dyn Fn(UiEvent) + Send + Sync), frames: &[re_honda_transport::CapturedFrame]) {
    for f in frames {
        emit(UiEvent::Frame {
            t_ms: f.t_ms,
            tx: matches!(f.direction, re_honda_transport::FrameDirection::Tx),
            id: f.frame.id,
            extended: f.frame.is_extended,
            data: f.frame.data.clone(),
        });
    }
}

fn run_sniff(req: &SniffRequest, emit: &(dyn Fn(UiEvent) + Send + Sync)) -> Result<(), String> {
    use re_honda_transport::{CanFrame, CapturingTransport, FrameLog};
    let seconds = req.seconds.clamp(1, 60);
    emit(UiEvent::Log(format!(
        "Sniff: {} for {seconds}s",
        if req.simulate { "EcuSimulator" } else { req.adapter.as_str() }
    )));

    if req.simulate {
        let mut sim = open_sim(req.ecu_address, 0x8000, 0x100)?;
        let log = FrameLog::unlimited();
        let mut cap = CapturingTransport::new(sim, log.clone());
        // Kick a couple of frames so the log is not empty even if nobody answers.
        let id = 0x18DA_00_F1 | ((req.ecu_address as u32) << 8);
        let _ = cap.send(&CanFrame::extended(id, vec![0x02, 0x10, 0x03]));
        let _ = cap.receive(50);
        let _ = cap.send(&CanFrame::extended(id, vec![0x02, 0x3E, 0x00]));
        let _ = cap.receive(50);
        // Drain whatever the simulator answered.
        for _ in 0..8 {
            if cap.receive(20).ok().flatten().is_none() {
                break;
            }
        }
        emit_captured(emit, &log.frames());
        emit(UiEvent::Log(format!("Sniff: {} frames from simulator", log.frames().len())));
        return Ok(());
    }

    // Live path: SocketCAN or J2534, chosen by the bus picker.
    use re_honda_transport::{is_socketcan_spec, J2534Transport, SocketCanTransport};
    let log = FrameLog::unlimited();
    if is_socketcan_spec(&req.adapter) {
        let mut raw = SocketCanTransport::open_spec(&req.adapter).map_err(|e| e.to_string())?;
        raw.open(&re_honda_transport::ChannelConfig::default())
            .map_err(|e| e.to_string())?;
        let mut cap = CapturingTransport::new(raw, log.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds as u64);
        while std::time::Instant::now() < deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match cap.receive(left.as_millis().min(200) as u32) {
                Ok(Some(_)) => emit_captured(emit, &log.drain_new()),
                Ok(None) => emit_captured(emit, &log.drain_new()),
                Err(e) => return Err(e.to_string()),
            }
        }
        emit(UiEvent::Log(format!("Sniff: {} frames from {}", log.frames().len(), req.adapter)));
        return Ok(());
    }

    let mut raw = J2534Transport::open_adapter(&req.adapter).map_err(|e| e.to_string())?;
    raw.open(&re_honda_transport::ChannelConfig::default())
        .map_err(|e| e.to_string())?;
    let mut cap = CapturingTransport::new(raw, log.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds as u64);
    while std::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match cap.receive(left.as_millis().min(200) as u32) {
            Ok(Some(_)) => emit_captured(emit, &log.drain_new()),
            Ok(None) => emit_captured(emit, &log.drain_new()),
            Err(e) => return Err(e.to_string()),
        }
    }
    emit(UiEvent::Log(format!("Sniff: {} frames from {}", log.frames().len(), req.adapter)));
    Ok(())
}
