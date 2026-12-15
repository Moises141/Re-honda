# 08 — Simulator

**Crate:** `re-honda-simulator`

## Purpose

Stateful software ECU for tests and GUI/CLI simulate mode without hardware.

## Status

`EcuSimulator` implements `CanTransport` and handles:

- Diagnostic session control (`0x10`)
- TesterPresent (`0x3E`)
- Security Access seed/key (`0x27`)
- RDBI (`0x22`) dummy calibration
- Erase / results / dependencies (`0x31 FF00` / `FF01`)
- RequestDownload / Upload / TransferData / Exit (`0x34` / `0x35` / `0x36` / `0x37`)
- ISO-TP single-frame, first/consecutive frames, flow control

Logic adapted from the earlier `honda-reflash` `SimEcu` port.

## Not yet

- CLI/GUI fully switched off hand-queued `MockTransport` to this simulator
- Scriptable NRC profiles beyond built-in erase pending
- Log replay

