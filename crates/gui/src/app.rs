//! Main application shell: top bar, mode rail, stage, log strip.

use crate::session::{self, BackupState, FlashUiState, JobKind, ProbeState, StepStatus, UiEvent};
use crate::sniffer::SnifferState;
use crate::theme;
use crate::views::{self, Mode, ViewActions};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub struct ReHondaApp {
    dark: bool,
    mode: Mode,
    simulate: bool,
    adapter_name: String,
    voltage: f32,
    pin12_enabled: bool,
    log_lines: Vec<String>,
    probe: ProbeState,
    backup: BackupState,
    flash: FlashUiState,
    sniffer: SnifferState,
    active_job: Option<JobKind>,
    job_rx: Option<Receiver<UiEvent>>,
}

impl Default for ReHondaApp {
    fn default() -> Self {
        Self {
            dark: true,
            mode: Mode::Probe,
            simulate: true,
            adapter_name: "EcuSimulator".into(),
            voltage: 0.0_f32,
            pin12_enabled: false,
            log_lines: vec![
                "Re:Honda GUI ready.".into(),
                "Probe / Backup / Flash call library APIs via EcuSimulator.".into(),
                "Default: Simulate / Dry-Run.".into(),
            ],
            probe: ProbeState::default(),
            backup: BackupState::default(),
            flash: FlashUiState::default(),
            sniffer: SnifferState::default(),
            active_job: None,
            job_rx: None,
        }
    }
}

impl ReHondaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let app = Self::default();
        theme::apply_theme(&cc.egui_ctx, app.dark);
        app
    }

    fn push_log(&mut self, line: impl Into<String>) {
        self.log_lines.push(line.into());
        if self.log_lines.len() > 300 {
            let drain = self.log_lines.len() - 300;
            self.log_lines.drain(0..drain);
        }
    }

    fn drain_job_events(&mut self) {
        let mut collected = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.job_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => collected.push(ev),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut finished = disconnected;
        for ev in collected {
            match ev {
                UiEvent::Log(line) => self.push_log(line),
                UiEvent::Voltage(v) => {
                    self.voltage = v;
                    self.adapter_name = "EcuSimulator".into();
                }
                UiEvent::ProbeStep(idx, st) => {
                    if let Some(slot) = self.probe.steps.get_mut(idx) {
                        *slot = st;
                    }
                }
                UiEvent::ProbeCalId(cal) => self.probe.cal_id = cal,
                UiEvent::BackupStep(idx, st) => {
                    if let Some(slot) = self.backup.steps.get_mut(idx) {
                        *slot = st;
                    }
                }
                UiEvent::BackupBytes(n) => self.backup.bytes_written = n,
                UiEvent::FlashStep(idx, st) => {
                    if let Some(slot) = self.flash.steps.get_mut(idx) {
                        *slot = st;
                    }
                }
                UiEvent::FlashFirmwareSummary(s) => self.flash.firmware_summary = s,
                UiEvent::FlashProgress { pct, block_info } => {
                    self.flash.progress_pct = pct;
                    self.flash.block_info = block_info;
                }
                UiEvent::Frame { t_ms, tx, id, extended, data } => {
                    self.sniffer.append_live(t_ms, tx, id, extended, data);
                }
                UiEvent::Finished { kind, error } => {
                    if let Some(err) = error {
                        match kind {
                            JobKind::Probe => {
                                self.probe.last_error = Some(err.clone());
                                self.push_log(format!("Probe error: {err}"));
                            }
                            JobKind::Backup => {
                                self.backup.last_error = Some(err.clone());
                                self.push_log(format!("Backup error: {err}"));
                            }
                            JobKind::Flash => {
                                self.flash.last_error = Some(err.clone());
                                self.push_log(format!("Flash error: {err}"));
                            }
                            JobKind::Sniff => {
                                self.push_log(format!("Sniff error: {err}"));
                            }
                        }
                    }
                    if matches!(kind, JobKind::Sniff) {
                        self.sniffer.live = false;
                        self.sniffer.maybe_auto_export();
                    }
                    finished = true;
                }
            }
        }
        if finished {
            self.active_job = None;
            self.job_rx = None;
        }
    }
}

impl eframe::App for ReHondaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_job_events();
        let p = theme::palette(ctx);

        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(p.surface_low)
                    .inner_margin(egui::Margin::symmetric(12.0_f32, 8.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Re:Honda")
                            .strong()
                            .size(18.0_f32)
                            .color(p.on_surface),
                    );
                    ui.label(
                        egui::RichText::new(env!("CARGO_PKG_VERSION"))
                            .monospace()
                            .size(12.0_f32)
                            .color(p.on_surface_variant),
                    );
                    ui.separator();

                    let volt_color = if self.voltage >= 11.5_f32 {
                        p.success
                    } else if self.voltage > 0.0_f32 {
                        p.danger
                    } else {
                        p.on_surface_variant
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "● {}  |  {:.1} V",
                            self.adapter_name, self.voltage
                        ))
                        .color(volt_color),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(if self.pin12_enabled {
                            "Pin-12 ON"
                        } else {
                            "Pin-12 OFF"
                        })
                        .color(if self.pin12_enabled {
                            p.danger
                        } else {
                            p.on_surface_variant
                        }),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(if self.dark { "Light" } else { "Dark" })
                            .clicked()
                        {
                            self.dark = !self.dark;
                            theme::apply_theme(ctx, self.dark);
                            self.push_log(format!(
                                "Theme → {}",
                                if self.dark { "dark" } else { "light" }
                            ));
                        }

                        let mode_text = if self.simulate {
                            "Simulate / Dry-Run"
                        } else {
                            "LIVE ECU"
                        };
                        if ui
                            .button(egui::RichText::new(mode_text).color(if self.simulate {
                                p.on_warning_container
                            } else {
                                p.on_danger
                            }))
                            .clicked()
                        {
                            self.simulate = !self.simulate;
                            self.push_log(if self.simulate {
                                "Mode → Simulate / Dry-Run"
                            } else {
                                "Mode → LIVE (still simulator until J2534 lands)"
                            });
                        }
                    });
                });
            });

        egui::TopBottomPanel::bottom("log_strip")
            .resizable(true)
            .default_height(140.0_f32)
            .frame(
                egui::Frame::none()
                    .fill(p.surface_low)
                    .inner_margin(egui::Margin::same(8.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Log").strong().color(p.on_surface));
                    if ui.small_button("Clear").clicked() {
                        self.log_lines.clear();
                    }
                });
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.log_lines {
                            ui.label(
                                egui::RichText::new(line)
                                    .monospace()
                                    .size(12.0_f32)
                                    .color(p.on_surface_variant),
                            );
                        }
                    });
            });

        egui::SidePanel::left("mode_rail")
            .resizable(false)
            .exact_width(180.0_f32)
            .frame(
                egui::Frame::none()
                    .fill(p.surface_low)
                    .inner_margin(egui::Margin::same(8.0_f32)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Workshop")
                        .small()
                        .color(p.on_surface_variant),
                );
                ui.add_space(6.0_f32);
                for m in Mode::ALL {
                    let selected = self.mode == m;
                    let text = egui::RichText::new(m.label()).color(if selected {
                        p.on_primary_container
                    } else {
                        p.on_surface_variant
                    });
                    let btn = egui::Button::new(text).fill(if selected {
                        p.primary_container
                    } else {
                        p.surface_low
                    });
                    if ui.add_sized([ui.available_width(), 28.0_f32], btn).clicked() {
                        self.mode = m;
                        self.push_log(format!("Mode → {}", m.label()));
                    }
                    ui.add_space(2.0_f32);
                }
            });

        let mut run_probe = false;
        let mut run_backup = false;
        let mut run_flash = false;
        let mut pick_firmware = false;
        let mut pick_backup_out = false;
        let mut run_sniff = false;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .inner_margin(egui::Margin::same(16.0_f32)),
            )
            .show(ctx, |ui| {
                let mut actions = ViewActions {
                    busy: self.active_job.is_some(),
                    run_probe: false,
                    run_backup: false,
                    run_flash: false,
                    pick_firmware: false,
                    pick_backup_out: false,
                    run_sniff: false,
                    probe: &mut self.probe,
                    backup: &mut self.backup,
                    flash: &mut self.flash,
                    sniffer: &mut self.sniffer,
                };
                views::show_mode(ui, &p, self.mode, self.simulate, &mut actions);
                run_probe = actions.run_probe;
                run_backup = actions.run_backup;
                run_flash = actions.run_flash;
                pick_firmware = actions.pick_firmware;
                pick_backup_out = actions.pick_backup_out;
                run_sniff = actions.run_sniff;
            });

        // File dialogs (native)
        if pick_firmware {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Honda firmware", &["rwd", "gz", "bin"])
                .pick_file()
            {
                self.flash.firmware_path = path.clone();
                match session::load_firmware_summary(&path) {
                    Ok(sum) => {
                        self.flash.firmware_summary = sum.clone();
                        self.push_log(format!("Firmware: {sum}"));
                    }
                    Err(e) => {
                        self.flash.firmware_summary.clear();
                        self.flash.last_error = Some(e.clone());
                        self.push_log(format!("Firmware load failed: {e}"));
                    }
                }
            }
        }
        if pick_backup_out {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("stock-backup.bin")
                .save_file()
            {
                self.backup.output = path.clone();
                self.flash.backup_path = path;
                self.push_log(format!("Backup path → {}", self.backup.output.display()));
            }
        }

        // Run library flows on background worker threads so the UI stays responsive.
        if self.active_job.is_none() {
            if run_probe {
                self.probe.last_error = None;
                self.probe.steps.fill(StepStatus::Idle);
                let (tx, rx) = mpsc::channel();
                self.active_job = Some(JobKind::Probe);
                self.job_rx = Some(rx);
                session::spawn_probe(self.probe.clone(), tx, ctx.clone());
            } else if run_backup {
                self.backup.last_error = None;
                self.backup.steps.fill(StepStatus::Idle);
                let (tx, rx) = mpsc::channel();
                self.active_job = Some(JobKind::Backup);
                self.job_rx = Some(rx);
                session::spawn_backup(self.backup.clone(), tx, ctx.clone());
            } else if run_sniff {
                self.sniffer.frames.clear();
                self.sniffer.live = true;
                let bus = self.sniffer.selected_bus().clone();
                self.push_log(format!(
                    "Sniff start · {} · {}s",
                    bus.label,
                    self.sniffer.seconds
                ));
                if self.simulate && bus.kind != "sim" {
                    self.push_log(format!(
                        "Simulate mode is on: using EcuSimulator, not {}. Switch to LIVE to sniff it.",
                        bus.label
                    ));
                }
                let (tx, rx) = mpsc::channel();
                self.active_job = Some(JobKind::Sniff);
                self.job_rx = Some(rx);
                session::spawn_sniff(
                    session::SniffRequest {
                        simulate: bus.kind == "sim" || self.simulate,
                        adapter: bus.spec.clone(),
                        seconds: self.sniffer.seconds,
                        ecu_address: self.probe.ecu_address,
                    },
                    tx,
                    ctx.clone(),
                );
            } else if run_flash {
                self.flash.last_error = None;
                self.flash.progress_pct = 0.0;
                self.flash.block_info.clear();
                self.flash.steps.fill(StepStatus::Idle);
                if !self.flash.dry_run {
                    self.push_log(
                        "Flash: full simulator sequence (erase+write) — not a real ECU",
                    );
                }
                let (tx, rx) = mpsc::channel();
                self.active_job = Some(JobKind::Flash);
                self.job_rx = Some(rx);
                session::spawn_flash(self.flash.clone(), tx, ctx.clone());
            }
        }
    }
}
