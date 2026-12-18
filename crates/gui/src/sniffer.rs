//! Sniffer / log view inspired by SavvyCAN, scoped to Re:Honda.
//!
//! Prototype features:
//! - overwrite mode (one row per CAN ID)
//! - highlight bytes that changed vs the previous frame of the same ID
//! - UDS / ISO-TP single-frame decode overlay
//! - ID / payload filter
//! - CSV load and save
//!
//! Live capture can feed this later. For now it ships with sample frames so
//! the view is useful without hardware.

use crate::theme::WorkshopPalette;
use egui::Ui;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameDir {
    Tx,
    Rx,
}


/// One selectable communication bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusChoice {
    pub label: String,
    /// Spec passed to the transport: `sim`, `socketcan:can0`, J2534 name or DLL path.
    pub spec: String,
    pub kind: &'static str,
}

impl BusChoice {
    pub fn simulator() -> Self {
        Self {
            label: "EcuSimulator".into(),
            spec: "sim".into(),
            kind: "sim",
        }
    }
}

/// Discover buses the user can receive on.
pub fn list_buses() -> Vec<BusChoice> {
    let mut out = vec![BusChoice::simulator()];

    // SocketCAN common names. On Linux, also scan /sys/class/net.
    let mut ifaces = vec!["can0".to_string(), "vcan0".to_string(), "slcan0".to_string()];
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.starts_with("can") || lower.starts_with("vcan") || lower.starts_with("slcan") {
                if !ifaces.iter().any(|i| i.eq_ignore_ascii_case(&name)) {
                    ifaces.push(name);
                }
            }
        }
    }
    for iface in ifaces {
        out.push(BusChoice {
            label: format!("SocketCAN {iface}"),
            spec: format!("socketcan:{iface}"),
            kind: "socketcan",
        });
    }

    for port in re_honda_transport::list_serial_ports() {
        out.push(BusChoice {
            label: format!("SLCAN {port}"),
            spec: format!("slcan:{port}"),
            kind: "slcan",
        });
    }

    for a in re_honda_transport::list_adapters() {
        out.push(BusChoice {
            label: format!("J2534 {} ({})", a.name, a.vendor),
            spec: a.path.display().to_string(),
            kind: "j2534",
        });
    }
    out
}

impl FrameDir {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tx => "TX",
            Self::Rx => "RX",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SniffFrame {
    pub t_ms: u64,
    pub direction: FrameDir,
    pub id: u32,
    pub extended: bool,
    pub data: Vec<u8>,
}

impl SniffFrame {
    fn id_str(&self) -> String {
        if self.extended {
            format!("{:08X}", self.id)
        } else {
            format!("{:03X}", self.id)
        }
    }

    fn data_hex(&self) -> String {
        self.data
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn csv_line(&self) -> String {
        format!(
            "{},{},0x{:X},{},{}",
            self.t_ms,
            self.direction.as_str(),
            self.id,
            if self.extended { 1 } else { 0 },
            self.data_hex().replace(' ', "")
        )
    }
}

/// UI state for the Logs / Sniffer tab.
#[derive(Clone, Debug)]
pub struct SnifferState {
    pub frames: Vec<SniffFrame>,
    pub overwrite: bool,
    pub changing_only: bool,
    pub show_uds: bool,
    pub filter: String,
    pub status: String,
    pub buses: Vec<BusChoice>,
    pub bus_index: usize,
    pub seconds: u32,
    pub live: bool,
    pub auto_export: bool,
    pub export_path: String,
}

impl Default for SnifferState {
    fn default() -> Self {
        let mut s = Self {
            frames: Vec::new(),
            overwrite: true,
            changing_only: false,
            show_uds: true,
            filter: String::new(),
            status: "Sniffer ready. Start live, load CSV, or use sample frames.".into(),
            buses: list_buses(),
            bus_index: 0,
            seconds: 5,
            live: false,
            auto_export: false,
            export_path: "sniff.csv".into(),
        };
        s.load_sample();
        s
    }
}

impl SnifferState {
    pub fn selected_bus(&self) -> &BusChoice {
        self.buses.get(self.bus_index).unwrap_or(&self.buses[0])
    }

    pub fn refresh_buses(&mut self) {
        let current = self.selected_bus().spec.clone();
        self.buses = list_buses();
        self.bus_index = self
            .buses
            .iter()
            .position(|b| b.spec == current)
            .unwrap_or(0);
        self.status = format!("{} buses available", self.buses.len());
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.status = "Cleared.".into();
    }

    /// Append one frame from a live or simulated sniff.
    pub fn append_live(&mut self, t_ms: u64, tx: bool, id: u32, extended: bool, data: Vec<u8>) {
        self.frames.push(SniffFrame {
            t_ms,
            direction: if tx { FrameDir::Tx } else { FrameDir::Rx },
            id,
            extended,
            data,
        });
        if self.frames.len() > 5000 {
            let drop_n = self.frames.len() - 5000;
            self.frames.drain(0..drop_n);
        }
        self.status = format!("Live · {} frames", self.frames.len());
    }

    pub fn maybe_auto_export(&mut self) {
        if !self.auto_export || self.export_path.trim().is_empty() {
            return;
        }
        match self.save_csv(Path::new(&self.export_path)) {
            Ok(()) => self.status = format!("Exported {} frames to {}", self.frames.len(), self.export_path),
            Err(e) => self.status = format!("Auto-export failed: {e}"),
        }
    }

    pub fn load_sample(&mut self) {
        self.frames = sample_frames();
        self.status = format!("Loaded {} sample frames.", self.frames.len());
    }

    pub fn load_csv(&mut self, path: &Path) -> Result<(), String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut frames = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("t_ms") {
                continue;
            }
            match parse_csv_line(line) {
                Some(f) => frames.push(f),
                None => return Err(format!("bad CSV line {}", i + 1)),
            }
        }
        self.frames = frames;
        self.status = format!("Loaded {} frames from {}", self.frames.len(), path.display());
        Ok(())
    }

    pub fn save_csv(&self, path: &Path) -> Result<(), String> {
        let mut out = String::from("t_ms,dir,id,ext,data\n");
        for f in &self.frames {
            out.push_str(&f.csv_line());
            out.push('\n');
        }
        fs::write(path, out).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn visible(&self) -> Vec<(usize, &SniffFrame, Option<&[u8]>)> {
        let filter = self.filter.trim().to_ascii_lowercase();
        let mut last: HashMap<(u32, bool), &[u8]> = HashMap::new();
        let mut source: Vec<(usize, &SniffFrame, Option<&[u8]>)> = self
            .frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let prev = last.insert((f.id, f.extended), f.data.as_slice());
                (i, f, prev)
            })
            .collect();

        if self.overwrite {
            let mut by_id = HashMap::new();
            for row in source {
                by_id.insert((row.1.id, row.1.extended), row);
            }
            source = by_id.into_values().collect();
            source.sort_by_key(|(i, _, _)| *i);
        }

        let mut rows = Vec::new();
        for (i, f, prev) in source {
            let changed = prev.map(|p| p != f.data.as_slice()).unwrap_or(true);

            if self.changing_only && !changed {
                continue;
            }
            if !filter.is_empty() {
                let blob = format!("{} {} {}", f.id_str(), f.data_hex(), decode_uds(f));
                if !blob.to_ascii_lowercase().contains(&filter) {
                    continue;
                }
            }
            rows.push((i, f, prev));
        }
        rows
    }
}

/// Best-effort single-frame UDS decode. Multi-frame is labeled, not reassembled.
pub fn decode_uds(frame: &SniffFrame) -> String {
    if frame.data.is_empty() {
        return String::new();
    }
    let pci = frame.data[0];
    let frame_type = pci >> 4;
    match frame_type {
        0 => {
            let len = (pci & 0x0F) as usize;
            if frame.data.len() < 1 + len || len == 0 {
                return "SF?".into();
            }
            decode_service(&frame.data[1..1 + len])
        }
        1 => "FF (multi-frame start)".into(),
        2 => "CF (consecutive)".into(),
        3 => "FC (flow control)".into(),
        _ => String::new(),
    }
}

fn decode_service(pdu: &[u8]) -> String {
    if pdu.is_empty() {
        return String::new();
    }
    let sid = pdu[0];
    if sid == 0x7F && pdu.len() >= 3 {
        return format!("NRC svc=0x{:02X} code=0x{:02X}", pdu[1], pdu[2]);
    }
    let req = sid < 0x40;
    let base = if req { sid } else { sid.wrapping_sub(0x40) };
    let name = match base {
        0x10 => "SessionControl",
        0x11 => "ECUReset",
        0x22 => "ReadDataById",
        0x27 => "SecurityAccess",
        0x31 => "RoutineControl",
        0x34 => "RequestDownload",
        0x35 => "RequestUpload",
        0x36 => "TransferData",
        0x37 => "TransferExit",
        0x3E => "TesterPresent",
        _ => "UDS",
    };
    let sub = pdu.get(1).map(|b| format!(" 0x{b:02X}")).unwrap_or_default();
    if req {
        format!("{name}{sub}")
    } else {
        format!("{name}+{sub}")
    }
}

fn parse_csv_line(line: &str) -> Option<SniffFrame> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 5 {
        return None;
    }
    let t_ms = parts[0].trim().parse().ok()?;
    let direction = match parts[1].trim().to_ascii_uppercase().as_str() {
        "TX" => FrameDir::Tx,
        "RX" => FrameDir::Rx,
        _ => return None,
    };
    let id = parse_id(parts[2].trim())?;
    let extended = parts[3].trim() == "1" || parts[3].trim().eq_ignore_ascii_case("true");
    if id > if extended { 0x1FFF_FFFF } else { 0x7FF } {
        return None;
    }
    let hex = parts[4].trim().replace(' ', "");
    if !hex.is_ascii() || hex.len() % 2 != 0 || hex.len() > 16 {
        return None;
    }
    let mut data = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        data.push(u8::from_str_radix(&hex[i..i + 2], 16).ok()?);
    }
    Some(SniffFrame {
        t_ms,
        direction,
        id,
        extended,
        data,
    })
}

fn parse_id(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    s.parse().ok().or_else(|| u32::from_str_radix(s, 16).ok())
}

fn sample_frames() -> Vec<SniffFrame> {
    vec![
        SniffFrame {
            t_ms: 12,
            direction: FrameDir::Tx,
            id: 0x18DA0EF1,
            extended: true,
            data: vec![0x02, 0x10, 0x03],
        },
        SniffFrame {
            t_ms: 18,
            direction: FrameDir::Rx,
            id: 0x18DAF10E,
            extended: true,
            data: vec![0x06, 0x50, 0x03, 0x00, 0x32, 0x01, 0xF4],
        },
        SniffFrame {
            t_ms: 40,
            direction: FrameDir::Tx,
            id: 0x18DA0EF1,
            extended: true,
            data: vec![0x02, 0x27, 0x01],
        },
        SniffFrame {
            t_ms: 52,
            direction: FrameDir::Rx,
            id: 0x18DAF10E,
            extended: true,
            data: vec![0x04, 0x67, 0x01, 0x12, 0x34],
        },
        SniffFrame {
            t_ms: 70,
            direction: FrameDir::Tx,
            id: 0x18DA0EF1,
            extended: true,
            data: vec![0x04, 0x27, 0x02, 0xAB, 0xCD],
        },
        SniffFrame {
            t_ms: 80,
            direction: FrameDir::Rx,
            id: 0x18DAF10E,
            extended: true,
            data: vec![0x03, 0x7F, 0x27, 0x35],
        },
        SniffFrame {
            t_ms: 100,
            direction: FrameDir::Rx,
            id: 0x17C,
            extended: false,
            data: vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08],
        },
        SniffFrame {
            t_ms: 110,
            direction: FrameDir::Rx,
            id: 0x17C,
            extended: false,
            data: vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x18],
        },
    ]
}

pub fn show_sniffer(ui: &mut Ui, p: &WorkshopPalette, state: &mut SnifferState) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut state.overwrite, "Overwrite");
        ui.checkbox(&mut state.changing_only, "Changing only");
        ui.checkbox(&mut state.show_uds, "UDS decode");
        ui.label("Filter");
        ui.add(
            egui::TextEdit::singleline(&mut state.filter)
                .hint_text("ID, hex, or service")
                .desired_width(160.0),
        );
        ui.separator();
        ui.label("Bus");
        let label = state.selected_bus().label.clone();
        egui::ComboBox::from_id_salt("bus_picker")
            .selected_text(label)
            .width(220.0)
            .show_ui(ui, |ui| {
                for (i, bus) in state.buses.iter().enumerate() {
                    ui.selectable_value(&mut state.bus_index, i, &bus.label);
                }
            });
        if ui.button("Refresh").clicked() {
            state.refresh_buses();
        }
        ui.label("Sec");
        ui.add(egui::DragValue::new(&mut state.seconds).range(1..=60));
        ui.checkbox(&mut state.auto_export, "Auto-export");
        ui.add(egui::TextEdit::singleline(&mut state.export_path).desired_width(120.0));
        if ui.button("Sample").clicked() {
            state.load_sample();
        }
        if ui.button("Clear").clicked() {
            state.clear();
        }
        if ui.button("Load CSV…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .pick_file()
            {
                if let Err(e) = state.load_csv(&path) {
                    state.status = format!("Load failed: {e}");
                }
            }
        }
        if ui.button("Save CSV…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("sniff.csv")
                .add_filter("CSV", &["csv"])
                .save_file()
            {
                match state.save_csv(&path) {
                    Ok(()) => state.status = format!("Saved {}", path.display()),
                    Err(e) => state.status = format!("Save failed: {e}"),
                }
            }
        }
    });
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(&state.status)
            .small()
            .color(p.on_surface_variant),
    );
    ui.add_space(6.0);

    let rows = state.visible();
    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("sniffer_grid")
            .striped(true)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                header(ui, p, "t (ms)");
                header(ui, p, "Dir");
                header(ui, p, "ID");
                header(ui, p, "Data");
                if state.show_uds {
                    header(ui, p, "Decode");
                }
                ui.end_row();

                for (_i, frame, prev) in rows {
                    ui.label(
                        egui::RichText::new(format!("{}", frame.t_ms))
                            .monospace()
                            .color(p.on_surface_variant),
                    );
                    let dir_color = if frame.direction == FrameDir::Tx {
                        p.primary
                    } else {
                        p.success
                    };
                    ui.label(
                        egui::RichText::new(frame.direction.as_str())
                            .monospace()
                            .color(dir_color),
                    );
                    ui.label(
                        egui::RichText::new(frame.id_str())
                            .monospace()
                            .color(p.on_surface),
                    );
                    data_cell(ui, p, frame, prev);
                    if state.show_uds {
                        ui.label(
                            egui::RichText::new(decode_uds(frame))
                                .small()
                                .color(p.on_surface_variant),
                        );
                    }
                    ui.end_row();
                }
            });
    });
}

fn header(ui: &mut Ui, p: &WorkshopPalette, text: &str) {
    ui.label(egui::RichText::new(text).strong().color(p.on_surface));
}

fn data_cell(ui: &mut Ui, p: &WorkshopPalette, frame: &SniffFrame, prev: Option<&[u8]>) {
    ui.horizontal(|ui| {
        for (i, b) in frame.data.iter().enumerate() {
            let changed = prev.map(|old| old.get(i) != Some(b)).unwrap_or(false);
            let color = if changed { p.warning } else { p.on_surface };
            ui.label(
                egui::RichText::new(format!("{b:02X}"))
                    .monospace()
                    .color(color),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_session_and_nrc() {
        let frames = sample_frames();
        assert!(decode_uds(&frames[0]).contains("SessionControl"));
        assert!(decode_uds(&frames[5]).contains("NRC"));
    }

    #[test]
    fn csv_round_trip() {
        for frame in sample_frames() {
            let parsed = parse_csv_line(&frame.csv_line()).unwrap();
            assert_eq!(parsed.id, frame.id);
            assert_eq!(parsed.extended, frame.extended);
            assert_eq!(parsed.data, frame.data);
        }
    }

    #[test]
    fn loads_decimal_ids_from_older_saves() {
        assert_eq!(parse_csv_line("1,RX,380,0,00").unwrap().id, 0x17C);
        assert_eq!(parse_csv_line("1,RX,416943857,1,00").unwrap().id, 0x18DA0EF1);
    }

    #[test]
    fn rejects_malformed_rows_without_panicking() {
        assert!(parse_csv_line("1,RX,0x17C,0,a€").is_none());
        assert!(parse_csv_line("1,RX,0x800,0,00").is_none());
        assert!(parse_csv_line("1,RX,0x17C,0,000000000000000000").is_none());
    }

    #[test]
    fn overwrite_mode_keeps_previous_payload_for_highlighting() {
        let mut state = SnifferState::default();
        state.overwrite = true;
        let rows = state.visible();
        let (_, frame, prev) = rows.iter().find(|r| r.1.id == 0x17C).unwrap();
        assert_eq!(frame.t_ms, 110);
        assert_eq!(prev.unwrap()[7], 0x08);
    }
}
