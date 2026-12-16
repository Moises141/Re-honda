# Re:Honda — Optimization & Cleanup TODO

Follow-up optimizations and cleanup items identified after getting the workspace compiling across all 10 crates. See [ROADMAP.md](ROADMAP.md) for the broader project roadmap.

**Status check (2026-12-06):** Cross-referenced against the synced `crates/` tree. Items below that are still open remain unchecked. Compile-path fixes that already landed are listed at the bottom so we do not confuse them with this optimization list.

---

## 1. Deduplicate Mock UDS Scripting via `EcuSimulator`

- [x] Replace the placeholder `EcuSimulator` in `crates/simulator/src/lib.rs` with a stateful UDS `CanTransport` implementation.  
  *Done: session/unlock/erase/download/upload/transfer + ISO-TP SF/FF/CF (2026-12-06).*
- [x] Remove the duplicated `MockTransport` frame-queuing boilerplate and the `0x100`-byte firmware truncation workaround in `crates/gui/src/session.rs` and `crates/cli/src/main.rs`.  
  *Done: CLI/GUI probe/backup/flash use `EcuSimulator` (2026-12-06).*
- [ ] Add full-size simulated transfer and negative-response (`NRC`) / recovery test cases.  
  *Not started (blocked on a real simulator).*

## 2. Move GUI Flash / Probe Runs Off the UI Thread

- [ ] Run `run_flash` (and probe/backup operations) in `crates/gui/src/session.rs` on a background worker thread instead of blocking the `egui` UI thread.  
  *Still synchronous on the UI thread from `app.rs`.*
- [ ] Stream `FlashProgress` events over a channel for live UI progress updates instead of replaying `ProgressMirror` after completion.  
  *`ProgressMirror` + `Arc<Mutex<_>>` is used (and is `Send`), but results are still applied after `session.run` returns — not live streaming.*

## 3. Wire Hardware Transport & Diagnostics Stubs

- [x] Implement a real J2534 / PassThru `CanTransport` backend (keeping mock/simulator as the safe default).  
  *Done: full libloading bind (PROTOCOL_CAN), open/send/recv/filters/pin-12, CLI `adapters` + `probe --simulate=false --adapter`. Untested on hardware until bench harness. GUI live still simulator.*
- [ ] Add a native confirmation modal (defaulting to No) before live erase in the GUI.  
  *No confirm dialog; erase is still a direct button path (mock only).*
- [x] Implement `read_vin()` and `read_calibration_id()` in `crates/diagnostics/src/lib.rs`.  
  *Done: multi-frame mock tests. DTC and live data are still absent. Not run on a vehicle.*

## 4. Clippy & Code Hygiene Cleanups

- [ ] Remove no-op `drop(...)` calls in `crates/gui/src/session.rs` (`run_probe`) and `crates/cli/src/main.rs`.  
  *`drop(client)` / `drop(session)` still present (needed for borrow order before `mock.sent_frames()` — could be scoped blocks instead).*
- [ ] Apply remaining Clippy suggestions (`.div_ceil()`, `std::iter::repeat_n`, `contains()` in `crates/protocol/src/client.rs`, and removing unnecessary integer casts in `crates/firmware/src/cipher.rs` and `crates/ecu-db/src/seedkey.rs`).  
  *Not applied in the synced tree.*
- [ ] Either wire up or remove the `dead_code` items in `re-honda-gui` (`StepStatus::label` in `crates/gui/src/session.rs` and unread `WorkshopPalette` fields in `crates/gui/src/theme.rs`).  
  *`StepStatus::label` exists; palette fields are mostly used via theme application — still worth a clippy pass.*

---

## Transplant progress (honda-reflash → Re:Honda crates)

- [x] Stateful `EcuSimulator` as `CanTransport` (`crates/simulator`)
- [x] Broader checksum helpers: `RomLayout`, `byte_sum_residual`, `correct_byte_sum`
- [x] `Key01Params` + expanded level-41 registry in `ecu-db`
- [x] `transport::j2534` scaffold (`J2534Transport`, adapter list/resolve)
- [x] Wire CLI/GUI to prefer simulator over hand-queued `MockTransport`
- [x] Complete J2534 `libloading` PassThru open/send/recv (bench validation pending)
- [x] SocketCAN `CanTransport` for Linux (`socketcan:can0`, `vcan0`, `slcan0`); Windows `open` explains that it needs Linux
- [x] Erase and dependency check require routine status `0x00` (assumption until a real ECU log)
- [x] GitHub Actions test workflow (Linux and Windows). Clippy and rustfmt are not in that workflow yet.

## Already done (compile / workspace path — not part of the list above)

These were fixed so all 10 crates check cleanly; they are **not** substitutes for the optimization items:

- [x] `Firmware::from_rwd` — CVN computed before moving `firmware` (no partial move)
- [x] `SeedKeyAlgorithm + ?Sized` on unlock / flash `run` (dyn from `algorithm_by_id` works)
- [x] `UnsupportedAlgorithm` re-exported + unit test; removed unused `sum_mod256` test helper
- [x] Diagnostics crate: no `thiserror` dependency; manual `Display` / `Error`
- [x] GUI progress callback: `Arc<Mutex<ProgressMirror>>` instead of raw `*mut` (satisfies `Send`)
- [x] `StepStatus: Default` with `#[default] = Idle`
- [x] CLI top-level `CanFrame` import for `sf_positive`
- [x] Workspace docs (`docs/01`–`12`), `README`, `ROADMAP` synced (2026-12-16)

**Bottom line:** The simulator, J2534 probe path, SocketCAN probe path, and VIN/calibration reads are in place and untested on hardware. Still open: full-size simulator transfers, GUI background runs, the live-erase confirm dialog, DTC/live data, and the clippy cleanups in §4.
