# 01 — Transport Layer

**Crate:** `re-honda-transport`

## Purpose

The transport layer is the lowest level of Re:Honda. It is responsible for talking to the physical J2534 adapter and providing a clean, reliable interface for higher layers to send and receive CAN frames and ISO-TP messages.

This is where the critical fix from the original CIS-C0 fork lives: **software ISO-TP over a raw CAN channel**.

---

## Goals

- Abstract away different J2534 adapters behind a common trait
- Provide both raw CAN and **software ISO-TP**
- Correctly handle 11-bit and 29-bit CAN IDs
- Support the specific quirks of common low-cost adapters (especially GODIAG)
- Be fully testable without real hardware (via `MockTransport`)

---

## Core Types

```rust
pub trait CanTransport: Send {
    fn open(&mut self, config: &ChannelConfig) -> Result<()>;
    fn close(&mut self) -> Result<()>;
    fn send(&mut self, frame: &CanFrame) -> Result<()>;
    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>>;
    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()>;
    fn clear_filters(&mut self) -> Result<()>;
    fn read_battery_voltage(&mut self) -> Result<f32>;
    fn set_programming_voltage(&mut self, enable: bool) -> Result<()>;
}
```

```rust
pub struct IsoTp<'a, T: CanTransport + ?Sized> { ... }

impl IsoTp<'_, T> {
    pub fn send(&mut self, data: &[u8], tx_id: u32, rx_id: u32) -> Result<()>;
    pub fn receive(&mut self, rx_id: u32, tx_id: u32) -> Result<Vec<u8>>;
}
```

---

## Software ISO-TP

Many cheap J2534 adapters (notably GODIAG) have broken or incomplete ISO 15765 implementations. They hang on multi-frame messages and can leave an ECU erased.

Re:Honda therefore implements ISO-TP entirely in software on top of a raw CAN channel.

### Supported features

| Feature                    | Status      | Notes                                      |
|----------------------------|-------------|--------------------------------------------|
| Single Frame (SF)          | Done        | ≤ 7 bytes payload                          |
| First Frame + Consecutive  | Done        | Up to 4095 bytes                           |
| Flow Control (CTS / WAIT / OVFLW) | Done | Basic WAIT handling                        |
| Block Size                 | Done        | 0 = unlimited                              |
| STmin                      | Done        | Millisecond granularity                    |
| 29-bit (extended) IDs      | Done        | Default for modern Hondas                  |
| 11-bit IDs                 | Done        | Configurable                               |
| Extended addressing        | Not yet     | Rarely needed for Honda UDS                |

### Typical Honda IDs (example)

```
Tx (tester → ECU) : 0x18DA10F1
Rx (ECU → tester) : 0x18DAF110
```

### Usage example

```rust
let mut transport = /* some CanTransport */;
let mut isotp = IsoTp::with_defaults(&mut transport);

// Send a UDS DiagnosticSessionControl
isotp.send(&[0x10, 0x03], 0x18DA10F1, 0x18DAF110)?;

// Receive the response
let response = isotp.receive(0x18DAF110, 0x18DA10F1)?;
```

---

## Safety Features at This Layer

- Battery voltage reading (higher layers refuse to proceed if < 11.5 V)
- Programming voltage (Pin 12) — **disabled by default**
- Clear, typed errors so callers can decide what to do

---

## Testing

The crate ships with a `MockTransport` and a comprehensive set of ISO-TP unit tests:

- Single-frame send / receive
- Multi-frame send (with Flow-Control)
- Multi-frame receive (reassembly)
- Timeout when FC never arrives
- Empty payload rejection

```bash
cargo test -p re-honda-transport
```

---

## SocketCAN

`transport::socketcan` is the Linux network-interface backend (`can0`, `vcan0`, `slcan0`). It sends classic CAN 2.0 frames. Software ISO-TP stays in-process. The interface bitrate is configured with `ip link`, not by this crate. Battery voltage and pin 12 are not available on this path.

```bash
re-honda probe --simulate=false --adapter socketcan:can0 --unlock
re-honda probe --simulate=false --adapter vcan0
```

On Windows and macOS the same spec parses, and `open` returns an error naming Linux.

## Future Work

- Bench-test J2534 and SocketCAN (probe and unlock only)
- Turn on `hw-gs-usb` so the GS-USB code talks to a real dongle
- Replace the SLCAN stub with a serial driver
- Tactrix OpenPort quirks beyond generic PassThru
- Automatic adapter detection
- Optional extended addressing support
- More sophisticated WAIT / STmin handling

---

**Status:** Software ISO-TP is unit-tested on the mock transport. J2534 and SocketCAN implement `CanTransport` and are selectable from `re-honda probe`. Both are untested on hardware. Simulate remains the default. GS-USB returns "not compiled in" until its feature links the device crate. SLCAN is a stub.


## J2534 live path

`J2534Transport` loads a vendor DLL/SO via `libloading` and speaks **PROTOCOL_CAN**
(raw frames) so software ISO-TP remains in-process.

```bash
re-honda adapters
re-honda probe --simulate=false --adapter "OpenPort" --unlock
# or
re-honda probe --simulate=false --adapter C:\path\to\op20pt32.dll --unlock
```

Pin-12 programming voltage is implemented but must only be used intentionally.
Battery voltage IOCTL is not mapped for all vendors yet.
