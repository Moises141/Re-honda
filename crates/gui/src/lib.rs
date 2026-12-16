//! # re-honda-gui
//!
//! Thin graphical frontend for Re:Honda (**egui** / **eframe**).
//!
//! Probe, Backup, and Flash call into `protocol`, `flash-engine`, and
//! `firmware` through a mock transport until a live J2534 backend exists.

#![warn(clippy::all)]

mod app;
mod session;
mod sniffer;
mod theme;
mod views;

pub use app::ReHondaApp;

/// Run the native GUI window (blocks until closed).
pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Re:Honda")
            .with_inner_size([1100.0_f32, 720.0_f32])
            .with_min_inner_size([800.0_f32, 560.0_f32]),
        ..Default::default()
    };

    eframe::run_native(
        "Re:Honda",
        options,
        Box::new(|cc| Ok(Box::new(ReHondaApp::new(cc)))),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))?;

    Ok(())
}
