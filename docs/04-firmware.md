# 04 — Firmware Handling

**Crate:** `re-honda-firmware`

## Purpose

Handle everything related to firmware files:

- Parse `.rwd` / `.rwd.gz` (Honda 0x5A / "Z" container)
- Decrypt / encrypt the payload
- Convert between RWD and BIN
- Strict validation before any flash is allowed

---

## Real data in use

Development is driven by **public SH7058-family files** from  
[bouletmarc/HondaCalibFiles](https://github.com/bouletmarc/HondaCalibFiles):

| File | Notes |
|------|-------|
| `37805-R40-A170-M1.rwd.gz` | Real R40 family (related to CIS-C0 target) |
| `37805-R40-A220-M1.rwd.gz` | Real R40 family |

These live in `testdata/` and are exercised by unit tests and the CLI `validate` command.

---

## 0x5A ("Z") container layout

```
"Z\r\n"                 signature
header 0                unknown (preserved)
header 1                image checksum / CVN (4 bytes BE)
header 2                CAN address (1 byte)
header 3                calibration version strings
header 4                security keys (paired by index)
header 5                encryption key (3 bytes)
u32 BE                  firmware start address
u32 BE                  firmware length
bytes                   encrypted firmware
u32 LE                  sum of every preceding byte
```

Each header is: `u8 count`, then `count` × (`u8 length` + `length` bytes).

### Cipher

```
plain = (((cipher ^ k2) - k0) + k1) & 0xFF
```

Reversible for every 3-byte key.

---

## Public API (high level)

```rust
let fw = Firmware::load(Path::new("37805-R40-A170-M1.rwd.gz"))?;
println!("{}", fw.summary());
fw.validate()?;
```

`Firmware` fields:

- `format` — `Rwd5A` / `Bin` / …
- `part_number` — primary calibration version
- `calibrations` — all compatible versions from the container
- `start_address`, `size`, `data` (decrypted)
- `ecu_address` — CAN address byte
- `cvn` — calibration verification number

---

## CLI

```bash
re-honda validate testdata/37805-R40-A170-M1.rwd.gz
```

Prints format, part number, start address, size, ECU address, CVN, and the full list of compatible calibrations, then runs validation.

---

## Status

| Feature | Status |
|---------|--------|
| Parse 0x5A RWD | Done |
| Gzip support | Done |
| Decrypt payload | Done |
| File checksum verify | Done |
| CVN computation | Done |
| Real-file tests (R40) | Done |
| Serialize / rebuild RWD | Not yet |
| 0x31 format | Not yet |
| BIN ↔ RWD round-trip | Not yet |

---

**Next:** use these real parsed images to drive checksum tests, UDS session work, and the flash-engine profile for SH7058.
