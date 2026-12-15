# 02 — Protocol Layer (UDS)

**Crate:** `re-honda-protocol`

## Purpose

UDS (ISO 14229) services on top of the ISO-TP transport. Consumes ECU
metadata extracted from real RWD files (CAN address, calibrations, keys).

---

## Architecture

```
Firmware (RWD) ──► ecu_address, start, size, keys
                         │
                         ▼
                   UdsConfig
                         │
                         ▼
              UdsClient<'_, CanTransport>
                         │
                         ▼
                    IsoTp (transport)
                         │
                         ▼
                   J2534 / Mock
```

---

## CAN addressing (Honda)

RWD header 2 stores a single byte `XX`:

| Direction | CAN ID        |
|-----------|---------------|
| Request   | `0x18DAXXF1`  |
| Response  | `0x18DAF1XX`  |

Helpers: `honda_request_id(xx)`, `honda_response_id(xx)`.

---

## Implemented services

| Service | SID  | Status |
|---------|------|--------|
| Diagnostic Session Control | 0x10 | Done |
| Tester Present | 0x3E | Done |
| Security Access | 0x27 | Done (pluggable seed/key) |
| Read Data By Identifier | 0x22 | Done |
| Request Download | 0x34 | Scaffolding |
| Transfer Data | 0x36 | Scaffolding |
| Request Transfer Exit | 0x37 | Scaffolding |
| Routine Control | 0x31 | Not yet |

NRC 0x78 (response pending) is handled automatically with retries.

---

## Usage with real RWD metadata

```rust
use re_honda_firmware::Firmware;
use re_honda_protocol::{UdsClient, UdsConfig, SessionType, SecurityLevel};
use re_honda_transport::mock::MockTransport; // or real adapter

let fw = Firmware::load("testdata/37805-R40-A170-M1.rwd.gz")?;
let mut transport = /* open J2534 or mock */;
let mut client = UdsClient::for_ecu(&mut transport, fw.ecu_address);

client.enter_extended_session()?;
client.tester_present(false)?;
// client.unlock(&algo, SecurityLevel::Level01)?;
// client.enter_programming_session()?;
```

---

## Seed / key

```rust
pub trait SeedKeyAlgorithm {
    fn compute_key(&self, seed: &[u8], level: SecurityLevel) -> Result<Vec<u8>>;
    fn name(&self) -> &str;
}
```

Levels:
- `Level01` (0x01/0x02) — typical for .rwd write
- `Level41` (0x41/0x42) — full ROM on some older ECUs

Concrete algorithms will live in `ecu-db` once we extract them from public sources / RWD security-key tables.

---

## Status

| Feature | Status |
|---------|--------|
| UdsClient + ISO-TP | Done |
| Session / TesterPresent / RDBI | Done |
| Security Access flow | Done |
| NRC handling + 0x78 | Done |
| Download sequence API | Scaffolding |
| Real seed/key algorithms | Next (ecu-db) |
| Hardware integration test | Later |



## Routine Control & Upload (added)

| Service | SID | Use |
|---------|-----|-----|
| RoutineControl | 0x31 | Erase (`FF00`), dependencies (`FF01`) |
| RequestUpload | 0x35 | Read ECU memory for stock backup |
| TransferData | 0x36 | Both download (write) and upload (read) |

`UdsClient::erase_flash`, `read_memory`, `check_programming_dependencies` wrap these.
