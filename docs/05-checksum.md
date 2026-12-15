# 05 — Checksum

**Crate:** `re-honda-checksum`

## SH7058 (1 MB)

| Property | Value |
|----------|-------|
| Coverage | `0x8000 ..= 0xFFFFF` |
| Adjustment byte | `0x8400` |
| Rule | sum of bytes ≡ 0 (mod 256) |
| Id | `sh7058_mod256` |

### RWD payloads

Public Honda RWD files for this family ship **only** the region `0x8000..0xFFFFF` (0xF8000 bytes). Helpers:

- `Sh7058Checksum::verify_payload(payload)`
- `Sh7058Checksum::correct_payload(payload)`

Adjustment byte inside the payload is at offset `0x400`.

### Real-file verification

Against `bouletmarc/HondaCalibFiles`:

| File | Residual | Result |
|------|----------|--------|
| `37805-R40-A170-M1.rwd.gz` | 0x00 | **VALID** |
| `37805-R40-A220-M1.rwd.gz` | 0x00 | **VALID** |

`Firmware::validate()` automatically runs this check when `start==0x8000` and `len==0xF8000`.
