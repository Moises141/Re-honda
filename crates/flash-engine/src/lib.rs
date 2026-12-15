//! # re-honda-flash-engine
//!
//! Flash session orchestration: backup, erase, download.

#![warn(clippy::all)]

/// Flash state machine states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashState {
    Idle,
    Extended,
    Unlocked,
    BackedUp,
    Erased,
    Downloading,
    Done,
    Failed,
}

/// Options for a flash run.
#[derive(Debug, Clone)]
pub struct FlashOptions {
    /// Dry-run (no destructive operations).
    pub dry_run: bool,
    /// Minimum battery voltage.
    pub min_voltage: f32,
    /// Allow pin-12 programming voltage.
    pub allow_programming_voltage: bool,
}

impl Default for FlashOptions {
    fn default() -> Self {
        Self {
            dry_run: true,
            min_voltage: 11.5,
            allow_programming_voltage: false,
        }
    }
}

/// Progress callback payload.
#[derive(Debug, Clone)]
pub struct FlashProgress {
    pub state: FlashState,
    pub message: String,
    pub percent: f32,
}
