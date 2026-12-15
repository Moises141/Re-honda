//! Diagnostic session control (UDS service 0x10).

/// Diagnostic session types used by Honda ECUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SessionType {
    /// Default session.
    Default = 0x01,
    /// Programming session (required for flashing).
    Programming = 0x02,
    /// Extended diagnostic session.
    Extended = 0x03,
}

impl SessionType {
    /// Byte value sent in the UDS request.
    pub fn as_byte(self) -> u8 {
        self as u8
    }
}

/// RoutineControl (0x31) sub-functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RoutineType {
    /// StartRoutine
    Start = 0x01,
    /// StopRoutine
    Stop = 0x02,
    /// RequestRoutineResults
    RequestResults = 0x03,
}

impl RoutineType {
    /// Byte value sent in the UDS request.
    pub fn as_byte(self) -> u8 {
        self as u8
    }
}
