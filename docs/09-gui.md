# 09 — GUI

**Crate:** `re-honda-gui`  
**Toolkit:** egui + eframe

## Purpose

Thin client over the library crates. Probe / Backup / Flash call real APIs
(`UdsClient`, `FlashSession`, `Firmware`) through **MockTransport** until J2534 exists.

## Wired flows

| Mode | Libraries | Behavior |
|------|-----------|----------|
| Probe | protocol + transport | Extended session, optional unlock, RDBI cal ID |
| Backup | protocol | Unlock → programming → `read_memory` → `.bin` |
| Flash | firmware + flash-engine + protocol | `FlashSession::run` (dry-run or full mock) |
| Validate | firmware | File pick + `Firmware::validate` summary |
| ECU database | ecu-db | Live list of built-in profiles |

## Run

```bash
cargo run -p re-honda-gui
```

## Safety

- Simulate / Dry-Run default  
- Flash dry-run default (unlock only)  
- Pin-12 always shown OFF in chrome until live path exists  

