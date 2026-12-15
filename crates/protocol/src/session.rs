//! Diagnostic session control (UDS service 0x10).

/// Diagnostic session types used by Honda ECUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SessionType {
    Default = 0x01,
    Programming = 0x02,
    Extended = 0x03,
}

impl SessionType {
    pub fn as_byte(self) -> u8 {
        self as u8
    }
}

/// RoutineControl (0x31) sub-functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RoutineType {
    Start = 0x01,
    Stop = 0x02,
    RequestResults = 0x03,
}

impl RoutineType {
    pub fn as_byte(self) -> u8 {
        self as u8
    }
}
