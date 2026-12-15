# Re:Honda — Roadmap & TODO

Last updated: 2026-12-14

This document tracks what is already built and what comes next.

## Achieved

- Rust workspace with separate crates
- Software ISO-TP, UDS client, RWD parse, SH7058 checksum
- CLI and egui GUI scaffolding
- GS-USB and SLCAN transport backends (feature-gated)
- Frame capture / sniff support
- RBR family analysis notes

## Near-term

1. Live probe against bench ECU (RBR-A55)
2. Seed/key and checksum confirmation for RBR
3. Branch protection and CI
4. Diagnostic mode filter in the GUI (later)

See the full local docs for details.
