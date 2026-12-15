//! Mock transport for testing without real hardware.

use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// A simple in-memory mock transport useful for unit and integration tests.
#[derive(Default)]
pub struct MockTransport {
    connected: bool,
    tx_queue: VecDeque<CanFrame>,
    rx_queue: Arc<Mutex<VecDeque<CanFrame>>>,
    battery_voltage: f32,
    programming_voltage: bool,
}

impl MockTransport {
    /// Create a new mock transport.
    pub fn new() -> Self {
        Self {
            connected: false,
            tx_queue: VecDeque::new(),
            rx_queue: Arc::new(Mutex::new(VecDeque::new())),
            battery_voltage: 12.6,
            programming_voltage: false,
        }
    }

    /// Push a frame that will be returned by the next `receive` call.
    pub fn push_rx_frame(&self, frame: CanFrame) {
        self.rx_queue.lock().unwrap().push_back(frame);
    }

    /// Get all frames that have been sent (in order).
    pub fn sent_frames(&self) -> Vec<CanFrame> {
        self.tx_queue.iter().cloned().collect()
    }

    /// Clear the sent-frame history.
    pub fn clear_sent(&mut self) {
        self.tx_queue.clear();
    }

    /// Set the simulated battery voltage.
    pub fn set_battery_voltage(&mut self, voltage: f32) {
        self.battery_voltage = voltage;
    }

    /// Whether programming voltage is currently enabled.
    pub fn programming_voltage_enabled(&self) -> bool {
        self.programming_voltage
    }
}

impl CanTransport for MockTransport {
    fn open(&mut self, _config: &ChannelConfig) -> Result<()> {
        self.connected = true;
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        self.connected = false;
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        self.tx_queue.push_back(frame.clone());
        Ok(())
    }

    fn receive(&mut self, _timeout_ms: u32) -> Result<Option<CanFrame>> {
        if !self.connected {
            return Err(TransportError::NotConnected);
        }
        Ok(self.rx_queue.lock().unwrap().pop_front())
    }

    fn set_filters(&mut self, _filters: &[CanFilter]) -> Result<()> {
        Ok(())
    }

    fn clear_filters(&mut self) -> Result<()> {
        Ok(())
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        Ok(self.battery_voltage)
    }

    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        self.programming_voltage = enable;
        Ok(())
    }
}
