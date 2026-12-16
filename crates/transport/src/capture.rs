//! Frame capture / sniff helpers for debugging live sessions.
//!
//! Wraps any [`CanTransport`] and records TX/RX frames so CLI/GUI can dump a
//! session or stream a live sniff.

use super::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    capacity: usize,
    started: Option<Instant>,
    cursor: usize,
}

impl FrameLog {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(FrameLogInner {
                frames: Vec::new(),
                capacity,
                started: None,
                cursor: 0,
            })),
        }
    }

    pub fn unlimited() -> Self {
        Self::with_capacity(0)
    }

    pub fn frames(&self) -> Vec<CapturedFrame> {
        self.inner.lock().unwrap().frames.clone()
    }

    /// Frames appended since the last drain. Safe to call from the UI thread.
    pub fn drain_new(&self) -> Vec<CapturedFrame> {
        let mut g = self.inner.lock().unwrap();
        if g.cursor >= g.frames.len() {
            return Vec::new();
        }
        let out = g.frames[g.cursor..].to_vec();
        g.cursor = g.frames.len();
        out
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        g.frames.clear();
        g.started = None;
        g.cursor = 0;
    }

    fn record(&self, direction: FrameDirection, frame: CanFrame) {
        let mut g = self.inner.lock().unwrap();
        let started = g.started.get_or_insert_with(Instant::now);
        let t_ms = started.elapsed().as_millis() as u64;
        g.frames.push(CapturedFrame {
            direction,
            t_ms,
            frame,
        });
        if g.capacity > 0 && g.frames.len() > g.capacity {
            let drop_n = g.frames.len() - g.capacity;
            g.frames.drain(0..drop_n);
            g.cursor = g.cursor.saturating_sub(drop_n);
        }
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
            self.log.record(FrameDirection::Tx, frame.clone());
        }
        r
    }
    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        let got = self.inner.receive(timeout_ms)?;
        if let Some(frame) = &got {
            self.log.record(FrameDirection::Rx, frame.clone());
        }
        Ok(got)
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

/// Receive frames for `dur` and return them. Does not send.
pub fn sniff_for<T: CanTransport>(transport: &mut T, dur: Duration) -> Result<Vec<CapturedFrame>> {
    let log = FrameLog::unlimited();
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        let left = deadline.saturating_duration_since(Instant::now());
        match transport.receive(left.as_millis() as u32)? {
            Some(frame) => log.record(FrameDirection::Rx, frame),
            None => break,
        }
    }
    Ok(log.frames())
}
