//! Mode pages wired to library APIs via `session`.

use crate::session::{BackupState, FlashUiState, ProbeState, StepStatus};
use crate::sniffer::{self, SnifferState};
use crate::theme::WorkshopPalette;
use egui::Ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Probe,
    Backup,
    Validate,
    Flash,
    Database,
    Logs,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Probe,
        Mode::Backup,
        Mode::Validate,
        Mode::Flash,
        Mode::Database,
        Mode::Logs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Probe => "Probe / Session",
            Mode::Backup => "Backup",
            Mode::Validate => "Validate / Checksum",
            Mode::Flash => "Flash",
            Mode::Database => "ECU database",
            Mode::Logs => "Logs",
        }
    }
}

pub struct ViewActions<'a> {
    pub busy: bool,
    pub run_probe: bool,
    pub run_backup: bool,
    pub run_flash: bool,
    pub pick_firmware: bool,
    pub pick_backup_out: bool,
    pub run_sniff: bool,
    pub probe: &'a mut ProbeState,
    pub backup: &'a mut BackupState,
    pub flash: &'a mut FlashUiState,
    pub sniffer: &'a mut SnifferState,
}

pub fn show_mode(
    ui: &mut Ui,
    p: &WorkshopPalette,
    mode: Mode,
    simulate: bool,
    actions: &mut ViewActions<'_>,
) {
    ui.heading(egui::RichText::new(mode.label()).color(p.on_surface));
    ui.add_space(4.0);
    if simulate {
        ui.label(
            egui::RichText::new("Simulate / Dry-Run — EcuSimulator (no hardware)")
                .color(p.warning)
                .small(),
        );
    } else {
        ui.label(
            egui::RichText::new("LIVE selected — hardware transport not wired; runs still use EcuSimulator")
                .color(p.danger)
                .small(),
        );
    }
    ui.add_space(12.0);

    match mode {
        Mode::Probe => probe_view(ui, p, actions),
        Mode::Backup => backup_view(ui, p, actions),
        Mode::Validate => validate_view(ui, p, actions),
        Mode::Flash => flash_view(ui, p, actions),
        Mode::Database => database_view(ui, p),
        Mode::Logs => {
            sniffer::show_sniffer(ui, p, actions.sniffer);
            ui.add_space(8.0);
            let label = if actions.busy { "Running…" } else { "Start live sniff" };
            if ui.add_enabled(!actions.busy, egui::Button::new(label).fill(p.primary)).clicked() {
                actions.run_sniff = true;
                actions.sniffer.live = true;
            }
        }
    }
}

fn probe_view(ui: &mut Ui, p: &WorkshopPalette, actions: &mut ViewActions<'_>) {
    let s = &mut *actions.probe;
    ui.horizontal(|ui| {
        ui.label("ECU addr");
        ui.add(
            egui::DragValue::new(&mut s.ecu_address)
                .hexadecimal(2, false, true)
                .prefix("0x"),
        );
        ui.checkbox(&mut s.do_unlock, "Unlock (0x27)");
    });
    ui.add_space(8.0);

    step_row(ui, p, "1", "Open adapter", s.steps[0], false);
    step_row(ui, p, "2", "Read battery voltage", s.steps[1], false);
    step_row(ui, p, "3", "Extended session (0x10 0x03)", s.steps[2], false);
    step_row(ui, p, "4", "Security Access", s.steps[3], false);
    step_row(ui, p, "5", "Read calibration ID (0x22 F181)", s.steps[4], false);

    if !s.cal_id.is_empty() {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!("Calibration: {}", s.cal_id))
                .monospace()
                .color(p.success),
        );
    }
    if let Some(err) = &s.last_error {
        ui.label(egui::RichText::new(err).color(p.danger).small());
    }

    ui.add_space(12.0);
    if ui
        .add_enabled(
            !actions.busy,
            egui::Button::new(if actions.busy { "Running…" } else { "Run probe" }).fill(p.primary),
        )
        .clicked()
    {
        actions.run_probe = true;
    }
}

fn backup_view(ui: &mut Ui, p: &WorkshopPalette, actions: &mut ViewActions<'_>) {
    let s = &mut *actions.backup;
    ui.horizontal(|ui| {
        ui.label("ECU");
        ui.add(
            egui::DragValue::new(&mut s.ecu_address)
                .hexadecimal(2, false, true)
                .prefix("0x"),
        );
        ui.label("Start");
        ui.add(
            egui::DragValue::new(&mut s.address)
                .hexadecimal(8, false, true)
                .prefix("0x"),
        );
        ui.label("Size");
        ui.add(
            egui::DragValue::new(&mut s.size)
                .hexadecimal(8, false, true)
                .prefix("0x"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Output");
        ui.monospace(s.output.display().to_string());
        if ui.add_enabled(!actions.busy, egui::Button::new("Browse…")).clicked() {
            actions.pick_backup_out = true;
        }
    });
    ui.add_space(8.0);

    step_row(ui, p, "1", "Unlock + programming session", s.steps[0], false);
    step_row(ui, p, "2", "RequestUpload / TransferData", s.steps[1], false);
    step_row(ui, p, "3", "Write stock .bin", s.steps[2], false);

    if s.bytes_written > 0 {
        ui.label(
            egui::RichText::new(format!("Wrote {} bytes", s.bytes_written))
                .color(p.success)
                .small(),
        );
    }
    if let Some(err) = &s.last_error {
        ui.label(egui::RichText::new(err).color(p.danger).small());
    }

    ui.add_space(12.0);
    if ui
        .add_enabled(
            !actions.busy,
            egui::Button::new(if actions.busy { "Running…" } else { "Run backup" }).fill(p.primary),
        )
        .clicked()
    {
        actions.run_backup = true;
    }
}

fn validate_view(ui: &mut Ui, p: &WorkshopPalette, actions: &mut ViewActions<'_>) {
    ui.label("Load firmware and run Firmware::validate + SH7058 checksum.");
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let path = if actions.flash.firmware_path.as_os_str().is_empty() {
            "(no file)".into()
        } else {
            actions.flash.firmware_path.display().to_string()
        };
        ui.monospace(path);
        if ui.add_enabled(!actions.busy, egui::Button::new("Open…")).clicked() {
            actions.pick_firmware = true;
        }
    });
    if !actions.flash.firmware_summary.is_empty() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(&actions.flash.firmware_summary)
                .monospace()
                .small()
                .color(p.on_surface),
        );
    }
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("Use Open to pick a file — summary updates after a successful load.")
            .small()
            .color(p.on_surface_variant),
    );
}

fn flash_view(ui: &mut Ui, p: &WorkshopPalette, actions: &mut ViewActions<'_>) {
    let s = &mut *actions.flash;

    ui.horizontal(|ui| {
        let path = if s.firmware_path.as_os_str().is_empty() {
            "(no firmware)".into()
        } else {
            s.firmware_path.display().to_string()
        };
        ui.monospace(path);
        if ui.add_enabled(!actions.busy, egui::Button::new("Firmware…")).clicked() {
            actions.pick_firmware = true;
        }
    });
    if !s.firmware_summary.is_empty() {
        ui.label(
            egui::RichText::new(&s.firmware_summary)
                .monospace()
                .small()
                .color(p.on_surface_variant),
        );
    }

    ui.checkbox(&mut s.dry_run, "Dry-run (unlock only — never erase/write)");
    ui.checkbox(&mut s.do_backup, "Backup stock before erase");
    if s.do_backup {
        ui.horizontal(|ui| {
            ui.label("Backup path");
            ui.monospace(s.backup_path.display().to_string());
            if ui.add_enabled(!actions.busy, egui::Button::new("Browse…")).clicked() {
                actions.pick_backup_out = true;
            }
        });
    }

    ui.add_space(8.0);
    step_row(ui, p, "1", "Load & validate firmware", s.steps[0], false);
    step_row(ui, p, "2", "Connect & check voltage", s.steps[1], false);
    step_row(ui, p, "3", "Extended session", s.steps[2], false);
    step_row(ui, p, "4", "Security Access", s.steps[3], false);
    step_row(ui, p, "5", "Backup stock", s.steps[4], true);
    step_row(ui, p, "6", "Erase (0x31 FF00)", s.steps[5], true);
    step_row(ui, p, "7", "Download / transfer", s.steps[6], true);
    step_row(ui, p, "8", "Dependencies check (0x31 FF01)", s.steps[7], false);

    if s.progress_pct > 0.0 || !s.block_info.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(&s.block_info).monospace().small());
        let pct = s.progress_pct / 100.0;
        ui.add(egui::ProgressBar::new(pct).show_percentage());
    }
    if let Some(err) = &s.last_error {
        ui.label(egui::RichText::new(err).color(p.danger).small());
    }

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!actions.busy, egui::Button::new("Dry-run unlock only"))
            .clicked()
        {
            s.dry_run = true;
            actions.run_flash = true;
        }
        let label = if actions.busy {
            "Running…"
        } else if s.dry_run {
            "Run flash (dry-run)"
        } else {
            "Erase & write (sim)"
        };
        let btn = if s.dry_run {
            egui::Button::new(label).fill(p.primary)
        } else {
            egui::Button::new(egui::RichText::new(label).color(p.on_danger)).fill(p.danger)
        };
        if ui.add_enabled(!actions.busy, btn).clicked() {
            actions.run_flash = true;
        }
    });
}

fn database_view(ui: &mut Ui, p: &WorkshopPalette) {
    ui.label("Built-in profiles from ecu-db.");
    ui.add_space(8.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        for def in re_honda_ecu_db::builtin_definitions() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&def.part_number)
                            .strong()
                            .color(p.on_surface),
                    );
                    ui.label(
                        egui::RichText::new(&def.generation)
                            .small()
                            .color(p.primary),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "· {:?} · {}",
                            def.family,
                            if def.tested { "tested" } else { "untested" }
                        ))
                        .small()
                        .color(p.on_surface_variant),
                    );
                });
                if !def.models.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("Models: {}", def.models.join("; ")))
                            .small()
                            .color(p.on_surface),
                    );
                }
                ui.label(
                    egui::RichText::new(format!(
                        "addr=0x{:02X}  seed={}  levels={:?}  map=0x{:X}+0x{:X}  checksum={}",
                        def.ecu_address,
                        def.seed_key_algo,
                        def.unlock_levels,
                        def.memory_map.start_address,
                        def.memory_map.size,
                        def.memory_map.checksum_id
                    ))
                    .monospace()
                    .small()
                    .color(p.on_surface_variant),
                );
                if !def.notes.is_empty() {
                    ui.label(
                        egui::RichText::new(&def.notes)
                            .small()
                            .color(p.on_surface_variant),
                    );
                }
            });
            ui.add_space(4.0);
        }
    });
}

fn step_row(
    ui: &mut Ui,
    p: &WorkshopPalette,
    num: &str,
    title: &str,
    status: StepStatus,
    destructive: bool,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{num}."))
                .monospace()
                .color(p.on_surface_variant),
        );
        let title_color = if destructive { p.warning } else { p.on_surface };
        ui.label(egui::RichText::new(title).color(title_color));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (label, color) = match status {
                StepStatus::Done => ("Done", p.success),
                StepStatus::Running => ("Running", p.primary),
                StepStatus::Failed => ("Failed", p.danger),
                StepStatus::Skipped => ("Skipped", p.on_surface_variant),
                StepStatus::Idle => ("Idle", p.on_surface_variant),
            };
            ui.label(egui::RichText::new(label).small().color(color));
        });
    });
}
