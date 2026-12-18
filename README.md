# Re:Honda

**Open-source Honda/Acura ECU reflash tool — written in Rust.**

Re:Honda is a modular rewrite focused on ECUs that existing tools leave behind:

> Make reflashing **unsupported** and poorly supported Honda & Acura ECUs possible, reliable, and free for anyone to use and improve.

We prioritize correctness and safety over feature count, full transparency (log every CAN frame when you need to), and a codebase that is easy to extend.

**License:** MIT OR Apache-2.0

---

## Status (2026-12)

You can parse SH7058 RWD files, verify checksums, run UDS over software ISO-TP, and exercise probe, backup, and flash from the CLI or egui GUI. Simulate / dry-run is still the default.

Live **probe** can use a J2534 PassThru library or, on Linux, a SocketCAN interface. Neither path has been tested on a vehicle. Backup and flash still run against the in-process simulator. Erase and the dependency check accept only an explicit routine status of `0x00`.

Primary development target: **Renesas SH7058 (1 MB)** using public calibrations (e.g. `37805-R40-*`).  
Personal / stretch target: **2010 Crosstour 3.5 V6** (`37820-RBR` / `37805-RBR` family) — still unsupported; profiles are placeholders.

---

## What works today

| Area | Done |
|------|------|
| Workspace of focused crates | Yes |
| Software ISO-TP (SF / FF / CF / FC) | Yes |
| UDS client (session, tester present, 0x27, 0x22, 0x34/36/37, 0x31, 0x35) | Yes |
| RWD 0x5A parse + 3-byte cipher decrypt | Yes (real R40 files) |
| SH7058 mod-256 checksum @ 0x8400 | Yes (verified residual 0 on public images) |
| Flash state machine + dry-run | Yes |
| Erase (`0x31 FF00`) + dependency check (`FF01`) | Yes; success is status `0x00` only |
| Stock backup before erase (RequestUpload) | Yes (mock) |
| Seed/key pluggable algos + ecu-db profiles | Yes (HondaAlgo1, Level41 tables) |
| CLI (`re-honda`) | Yes |
| GUI (`re-honda-gui`, egui, dark/light) | Yes (wired to same library APIs) |
| J2534 / PassThru | CLI probe; **untested on hardware** |
| SocketCAN | CLI probe on Linux (`can0`, `vcan0`); **untested on hardware** |
| SLCAN | GUI live sniff (listen-only), build with `--features hw-slcan`; **untested on hardware** |
| GS-USB | In tree; live open is not enabled yet |
| Crosstour RBR full support | **Not yet** (do not flash RBR images) |

---

## Architecture

```
re-honda/
├── crates/
│   ├── transport/       # CAN, ISO-TP, mock, J2534, SocketCAN
│   ├── protocol/        # UDS + security access
│   ├── flash-engine/    # Session orchestration, backup, erase, download
│   ├── firmware/        # RWD/BIN load, decrypt, validate
│   ├── checksum/        # SH7058 and future algorithms
│   ├── ecu-db/          # Part numbers, memory maps, seed/key ids
│   ├── diagnostics/     # Placeholder (VIN/DTC later)
│   ├── simulator/       # Placeholder ECU state machine
│   ├── cli/             # `re-honda` binary
│   └── gui/             # `re-honda-gui` (egui thin client)
├── docs/                # Per-crate design notes
├── testdata/            # RWD samples used by development (see docs/12)
├── ROADMAP.md           # Achievements + TODO
└── README.md
```

The GUI and CLI are **thin**. Logic lives in libraries so new UIs or scripts can reuse the same paths.

---

## Quick start

```bash
# CLI
cargo run -p re-honda -- info
cargo run -p re-honda -- ecus
cargo run -p re-honda -- probe --unlock
cargo run -p re-honda -- backup stock.bin --part R40-A170
cargo run -p re-honda -- validate path/to/37805-R40-A170-M1.rwd.gz
cargo run -p re-honda -- flash path/to/file.rwd.gz --dry-run
cargo run -p re-honda -- flash path/to/file.rwd.gz --backup backups/stock.bin

# Live probe only (no erase or write). Simulate remains the default.
cargo run -p re-honda -- probe --simulate=false --adapter "OpenPort" --unlock
cargo run -p re-honda -- probe --simulate=false --adapter socketcan:can0 --unlock

# GUI (dark theme default, Simulate mode default)
cargo run -p re-honda-gui
```

Public SH7058 samples used during development come from community collections such as [bouletmarc/HondaCalibFiles](https://github.com/bouletmarc/HondaCalibFiles) (place files under `testdata/` as needed).

---

## Safety

- **Dry-run / simulate is the default** in both CLI flash options and the GUI.
- Programming voltage (pin 12) stays **off** unless explicitly allowed. J2534 can drive it; SocketCAN cannot.
- Battery voltage is checked before destructive mock sequences (threshold 11.5 V).
- Stock **backup** is a first-class step before erase when requested.
- Confirmation for live erase/write should always default to **No** (GUI design + future live path).

Reflashing can brick an ECU. Use at your own risk. This software is provided without warranty.

---

## Documentation

| Doc | Topic |
|-----|--------|
| [ROADMAP.md](ROADMAP.md) | Achieved work + TODO roadmap |
| [docs/01-transport.md](docs/01-transport.md) | ISO-TP / adapters |
| [docs/02-protocol.md](docs/02-protocol.md) | UDS services |
| [docs/03-flash-engine.md](docs/03-flash-engine.md) | Flash state machine |
| [docs/04-firmware.md](docs/04-firmware.md) | RWD format |
| [docs/05-checksum.md](docs/05-checksum.md) | SH7058 checksum |
| [docs/06-ecu-db.md](docs/06-ecu-db.md) | Profiles & seed/key |
| [docs/07-diagnostics.md](docs/07-diagnostics.md) | VIN and calibration ID |
| [docs/08-simulator.md](docs/08-simulator.md) | In-process ECU |
| [docs/09-gui.md](docs/09-gui.md) | egui workshop UI |
| [docs/10-safety-logging.md](docs/10-safety-logging.md) | Safety & logging notes |
| [docs/11-rbr-memory-map.md](docs/11-rbr-memory-map.md) | Crosstour flash layout |
| [docs/12-calibration-files.md](docs/12-calibration-files.md) | Reference file hashes |
| [docs/13-crosstour-can-bus.md](docs/13-crosstour-can-bus.md) | Crosstour 11-bit CAN survey |
| [docs/honda_crosstour_2010_v6.dbc](docs/honda_crosstour_2010_v6.dbc) | Starter DBC for that survey |

---

## Contributing

1. Prefer small crates and tests over one-off scripts.
2. New ECU support = profile in `ecu-db` + any family-specific checksum/seed-key + docs.
3. Keep dry-run and mock paths working when you touch flash or protocol.
4. Do not commit secrets, stolen OEM tooling, or copyrighted calibration packs you do not have rights to redistribute.

---

## Lineage

Inspired by community work such as CIS-C0 / bouletmarc Honda reflash tooling and public RWD research (e.g. maximus64-style format notes). Re:Honda is a **Rust rewrite** with a different architecture, not a line-for-line port.

---

## Disclaimer

For educational and enthusiast use on vehicles you own. Follow local law. Authors are not responsible for damage to vehicles, ECUs, or data loss.
