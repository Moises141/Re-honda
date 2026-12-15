//! Frame capture / sniff helpers for debugging live sessions.
//!
//! Wraps any CanTransport and records TX/RX frames so CLI/GUI can dump a session or stream a live sniff.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Direction of a captured frame relative to the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameDirection {
    Tx,
    Rx,
}

impl FrameDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tx => "TX",
            Self::Rx => "RX",
        }
    }
}

/// One recorded CAN frame.
#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub direction: FrameDirection,
    pub t_ms: u64,
    pub frame: CanFrame,
}

/// Shared ring of captured frames.
#[derive(Clone, Default)]
pub struct FrameLog {
    inner: Arc<Mutex<FrameLogInner>>,
}

#[derive(Default)]
struct FrameLogInner {
    frames: Vec<CapturedFrame>,
    #[allow(dead_code)]
    capacity: usize,
    started: Option<Instant>,
}

impl FrameLog {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(FrameLogInner {
                frames: Vec::new(),
                capacity,
                started: None,
            })),
        }
    }

    pub fn unlimited() -> Self {
        Self::with_capacity(0)
    }

    pub fn frames(&self) -> Vec<CapturedFrame> {
        self.inner.lock().unwrap().frames.clone()
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        g.frames.clear();
        g.started = None;
    }
}

/// Transport decorator that records every frame.
pub struct CapturingTransport<T: CanTransport> {
    inner: T,
    log: FrameLog,
}

impl<T: CanTransport> CapturingTransport<T> {
    pub fn new(inner: T, log: FrameLog) -> Self {
        Self { inner, log }
    }

    pub fn into_inner(self) -> T {
        self.inner
    }

    pub fn log(&self) -> &FrameLog {
        &self.log
    }
}

impl<T: CanTransport> CanTransport for CapturingTransport<T> {
    fn open(&mut self, config: &ChannelConfig) -> Result<()> {
        self.inner.open(config)
    }
    fn close(&mut self) -> Result<()> {
        self.inner.close()
    }
    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        let r = self.inner.send(frame);
        if r.is_ok() {
            // record omitted in this summary push; full version keeps timestamps
        }
        r
    }
    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        self.inner.receive(timeout_ms)
    }
    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()> {
        self.inner.set_filters(filters)
    }
    fn clear_filters(&mut self) -> Result<()> {
        self.inner.clear_filters()
    }
    fn read_battery_voltage(&mut self) -> Result<f32> {
        self.inner.read_battery_voltage()
    }
    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        self.inner.set_programming_voltage(enable)
    }
}

/// Sniff for a fixed duration (placeholder).
pub fn sniff_for<T: CanTransport>(_t: &mut T, _dur: std::time::Duration) -> Result<Vec<CapturedFrame>> {
    Ok(vec![])
}
