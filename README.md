# Re:Honda

**Open-source Honda/Acura ECU reflash tool — written in Rust.**

Re:Honda is a modular rewrite focused on ECUs that existing tools leave behind.

> Make reflashing **unsupported** and poorly supported Honda & Acura ECUs possible, reliable, and free for anyone to use and improve.

**License:** MIT OR Apache-2.0

Primary development target: Renesas SH7058 (public R40-family files).  
Personal stretch target: 2010 Crosstour RBR family (37820-RBR / 37805-RBR).

---

## Community help wanted

This project is intentionally open so others can add support for the Hondas and Acuras that still lack free, reliable reflash tools.

If you have:
- Bench or vehicle access to another platform (SH7055, SH7058 variants, later Denso, etc.)
- Public RWD/BIN samples with clear provenance
- Seed/key constants, checksum algorithms, or memory maps you are free to share
- Experience with J2534, GS-USB, SLCAN, or UDS on Honda ECUs

please open an issue or pull request. Small, well-documented additions (a new ecu-db profile, a checksum, a transport quirk) are especially welcome.

Forks are encouraged. All changes to `main` go through pull requests so the project stays safe for everyone.

---

## What works today

- Modular Rust workspace
- Software ISO-TP and UDS client
- RWD parse + 3-byte cipher decrypt
- SH7058 mod-256 checksum
- CLI and egui GUI scaffolding (dry-run / simulate by default)
- GS-USB and SLCAN transport backends (feature-gated)
- Frame capture / sniff helpers

Live hardware flashing and full Crosstour RBR support are still in progress.

---

## Quick start

```bash
cargo run -p re-honda -- info
cargo run -p re-honda -- probe --unlock
# Live sniff (needs --features hw-gs-usb or hw-slcan)
cargo run -p re-honda --features hw-gs-usb -- sniff --seconds 10 --adapter gs_usb
```

---

## Safety

Dry-run / simulate is the default. Programming voltage stays off unless explicitly allowed. Always take a stock backup before any erase. Reflashing can brick an ECU — use at your own risk.

---

## Contributing

1. Prefer small crates and tests.
2. New ECU support = profile in `ecu-db` + any family-specific checksum/seed-key + docs.
3. Keep dry-run and mock paths working.
4. Do not commit secrets or copyrighted calibration packs you do not have rights to redistribute.

See [ROADMAP.md](ROADMAP.md) and the docs/ folder for more detail.
