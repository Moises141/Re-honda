# Re:Honda — Roadmap & TODO

Last updated: 2026-12-16

This document is the project memory for **what we already built** and **what comes next**. Check items off as they land; add new ones when scope grows.

---

## Achieved

### Foundations

- [x] Rust workspace with separate crates (transport, protocol, flash-engine, firmware, checksum, ecu-db, diagnostics, simulator, cli, gui)
- [x] Component docs under `docs/01`–`12`
- [x] Project rename and open-source framing (unsupported Hondas, free to edit)

### Transport

- [x] `CanTransport` trait + `CanFrame` / `ChannelConfig`
- [x] **Software ISO-TP** (single-frame, multi-frame, flow control)
- [x] `MockTransport` for hardware-free tests and GUI/CLI simulate mode
- [x] **J2534 / PassThru** backend (CLI probe; bench validation pending)
- [x] **SocketCAN** backend (Linux CLI probe; bench validation pending)
- [ ] GS-USB live link (`hw-gs-usb` does not pull the device crate yet) and a real SLCAN driver (stub only)
- [ ] Battery voltage on real adapters (J2534 pin-12 exists and stays off unless requested; SocketCAN has no pin 12)

### Protocol (UDS)

- [x] `UdsClient` on ISO-TP
- [x] Diagnostic session control (`0x10`)
- [x] TesterPresent (`0x3E`)
- [x] Security Access (`0x27`) + pluggable `SeedKeyAlgorithm`
- [x] ReadDataByIdentifier (`0x22`)
- [x] RequestDownload / TransferData / TransferExit (`0x34` / `0x36` / `0x37`)
- [x] RequestUpload + upload TransferData (`0x35` / `0x36`) for backup reads
- [x] RoutineControl (`0x31`) — erase and dependency check succeed only on status `0x00` (not confirmed on a real ECU)
- [x] NRC handling including `0x78` responsePending retries
- [x] Honda CAN ID helpers from RWD ecu_address byte (`0x18DAXXF1` / `0x18DAF1XX`)
- [ ] Honda-specific routine IDs verified on more families
- [x] Multi-frame RDBI path used by VIN and calibration-id reads (simulator tests; not bench-tested)

### Firmware & checksum

- [x] RWD `0x5A` container parse (headers, start/size, keys)
- [x] Honda 3-byte cipher decrypt
- [x] Load `.rwd` / `.rwd.gz` / raw `.bin`
- [x] SH7058 mod-256 checksum (adjustment @ `0x8400`, range `0x8000..=0xFFFFF`)
- [x] `verify_payload` / `correct_payload` for RWD-sized images
- [x] Validated residual **0** on public `37805-R40-A170` and `A220` images
- [x] `Firmware::validate()` hooks SH7058 when layout matches
- [ ] Additional families (SH7055, newer densos, etc.)
- [ ] Optional re-encrypt / write-back of modified RWD containers

### Flash engine

- [x] `FlashState` machine and `FlashOptions` (dry-run default, voltage gate, routine IDs)
- [x] Progress callbacks (state, messages, block progress)
- [x] Sequence: extended → unlock → [backup] → erase → download → transfer → post-check
- [x] `backup_to_file` before erase
- [x] CLI + GUI integration via mock
- [ ] Real erase timing / polling tuned on hardware
- [ ] Streaming transfer without truncating large images in simulate
- [ ] Recovery guidance when a step fails mid-write

### ECU database & security

- [x] Built-in profiles: R40-A170/A220, R42-A240, RBR placeholder, Civic Level41 example
- [x] `HondaAlgo1` (parameterized) + Level41 table-driven algos
- [x] `algorithm_by_id` registry
- [ ] Seed/key constants verified per part number on car
- [x] Parked ignition-on CAN survey of the 2010 Crosstour (`docs/13-crosstour-can-bus.md`). Not a flash map, and not a driven log.
- [ ] Crosstour **RBR** flash addresses, checksum, and seed/key confirmed on the ECU
- [ ] External JSON/YAML profile packs for community contributions

### CLI

- [x] `info`, `ecus`, `validate`, `checksum`, `probe`, `backup`, `flash`, `selftest`
- [x] Probe with unlock; backup to path; flash `--dry-run` / `--backup`
- [x] `probe --simulate=false` against J2534 or SocketCAN (no erase or write)
- [ ] `backup` / `flash` against a live adapter (still the in-process simulator)
- [ ] Structured log export (JSON/CSV) for bug reports

### GUI (egui)

- [x] Dark + light workshop palette (Stitch-aligned tokens)
- [x] Shell: top safety chrome, mode rail, stage, log strip
- [x] Modes: Probe, Backup, Validate, Flash, ECU database, Logs
- [x] Wired to library APIs through `session.rs` and `EcuSimulator`
- [x] Logs tab sniffer prototype (overwrite, changing-byte highlight, UDS decode, CSV load/save)
- [x] Live sniff into the Logs tab (simulator always; SocketCAN when Live). Auto-export CSV.
- [x] File pickers for firmware and backup paths
- [ ] Native confirm modal for live erase (default No)
- [ ] Live adapter picker
- [ ] Async runs so long transfers do not block the UI thread

### Testing & data

- [x] Unit tests for ISO-TP, checksum, UDS client, flash dry-run / download, GUI session helpers (as exercised in crates)
- [x] Public R40 samples as development target
- [x] GitHub Actions `cargo test --workspace` on Linux and Windows
- [x] SHA-256 manifest for the three reference `.rwd` files (`docs/12-calibration-files.md`)
- [ ] Clippy and rustfmt in CI
- [ ] Recorded CAN log replay in simulator

---

## Near-term TODO (priority order)

1. **J2534 and SocketCAN bench validation** — probe + unlock only on a harness. Keep simulate as the default.
2. **Confirm routine status `0x00`** from a real ECU log before any erase.
3. **Live backup / flash** — only after the probe logs are clean. RBR images stay unsupported.
4. **Clippy and rustfmt** in CI.
5. **Full-size simulator transfers** and negative-response recovery tests.
6. **GUI** — confirm dialog (default No), non-blocking progress, live adapter picker.
7. **GS-USB and SLCAN** — enable the real device backends.

---

## Medium-term

- Full flash on SH7058 with stock backup + verify readback  
- More seed/key algorithms from public research (documented sources only)  
- Diagnostics beyond VIN and calibration ID: DTCs and basic live data  
- Optional headless automation API (same crates, no GUI)

## Long-term

- Broad ecu-db coverage driven by community profiles  
- First-class Crosstour / RBR support if protocol matches  
- Packaging (Windows installer / Linux packages) with clear safety copy  

---

## Explicit non-goals (for now)

- Supporting every Honda ever made in v0.x  
- Replacing commercial OEM tooling for dealership workflows  
- Treating the `testdata/` RWD files as certified Honda releases (see `docs/12-calibration-files.md`)  

---

## How to use this file

- When you finish a bullet, mark `[x]` and note the date in a commit message if useful.  
- When you discover new work, add a `- [ ]` under the right section rather than scattering notes only in chat.  
- Keep **Near-term TODO** short (≤7 items) so the next session always knows where to start.
