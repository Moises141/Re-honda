# RBR Family Analysis

**Living notes for the 37805-RBR / 37820-RBR Crosstour line.**  
When in doubt, read this file instead of reconstructing from chat history.

Last updated: 2026-12-07

---

## 1. Why this family matters

| Item | Detail |
|------|--------|
| Vehicle target | 2010 Honda Crosstour V6 3.5L (J35) |
| Hardware (ECU) | **37820-RBR-Axx** (e.g. A57 FWD, A07 AWD) |
| Software (cal) | **37805-RBR-Axxx** |
| Project role | Personal / stretch target after SH7058 pipeline |
| Status | **Unsupported for flash** — profile + offline parse only; not bench-tested |

Primary *development* platform remains **SH7058 (R40)**. RBR is tracked so Crosstour work does not depend on memory.

---

## 2. Source artifacts

| File | Path | Notes |
|------|------|--------|
| Stock RWD | `testdata/37805RBR_A570M5__A1609100.rwd` | ~1.97 MB; valid `0x5A` container |
| Decrypted payload | `testdata/37805-RBR-A570.dec.bin` | 1 966 080 bytes; key `0d527e` |
| Component notes | `docs/11-rbr-memory-map.md` | Flash layout / Ghidra notes |
| Parked CAN survey | `docs/13-crosstour-can-bus.md` | 11-bit body bus, ignition on, engine off |
| Starter DBC | `docs/honda_crosstour_2010_v6.dbc` | Signal layout from that survey |
| ecu-db profiles | `crates/ecu-db` | `37805-RBR-A570`, `37805-RBR` |

---

## 3. RWD header (A570 sample) — parsed

Signature `Z\r\n`; **file checksum matches** (body sum, LE trailer).

| Header | Content |
|--------|---------|
| 0 | `00` |
| 1 | `1a 82 e5 7e` (4-byte field; CVN-related candidate) |
| 2 (ECU address) | **`0x0E`** |
| 3 (versions) | `37805-RBR-A510` … **`A570`** (7 strings) |
| 4 (security fields) | 7 × 6-byte records (`12 34 aa 55 11 11` repeated) |
| 5 (cipher key) | **`0d 52 7e`** |
| Firmware start | **`0x00020000`** |
| Firmware length | **`0x001E0000`** (1.875 MiB) |

### CAN IDs

| Direction | ID |
|-----------|-----|
| Request (tester → ECU) | `0x18DA0EF1` |
| Response (ECU → tester) | `0x18DAF10E` |

Derived as Honda standard: address byte `AA=0x0E` → `0x18DAAAF1` / `0x18DAF1AA`.

### Compatible calibration IDs in this pack

```
37805-RBR-A510
37805-RBR-A520
37805-RBR-A530
37805-RBR-A540
37805-RBR-A550
37805-RBR-A560
37805-RBR-A570
```

---

## 4. vs SH7058 (R40) — do not mix

| | SH7058 R40 | RBR A570 |
|--|------------|----------|
| ECU addr byte | often `0x10` | **`0x0E`** |
| Flash / download base | `0x8000` | **`0x20000`** |
| Payload size | `0xF8000` (~992 KiB) | **`0x1E0000`** (1.875 MiB) |
| Checksum | mod-256 @ `0x8400` | **`unknown_rbr`** |
| Pad (after decrypt) | typically `0xFF` regions | **`0xA3` (and some `0xA4`)** |

**Never** apply SH7058 checksum correction to an RBR image.

---

## 5. Addressing model

- RWD `firmware_start = 0x20000` is the **programming / UDS download base** for this payload (same *role* as `0x8000` on R40).
- File offset `0` ↔ ECU/program address **`0x20000`**.
- Span: `0x20000` … `0x200000` (end exclusive).
- Whether the CPU maps physical flash at exactly that address (vs bootloader translation) is **unconfirmed offline**.
- Re:Honda `ecu-db` uses `start_address = 0x20000`, `size = 0x1E0000` for RequestDownload / RequestUpload windows.

---

## 6. Decrypt

- Algorithm: Honda RWD **3-byte substitution** (same as R40):

  ```text
  plain = (((cipher ^ k2) - k0) + k1) & 0xFF
  key = [0x0d, 0x52, 0x7e]
  ```

- Confidence: **medium** for RBR — algorithm matches known RWD tooling and R40; RBR payload has **no clear in-image cal ASCII** to cross-check.
- **Proof test:** bench `read_memory` at `0x20000`, length `0x100`, diff vs `37805-RBR-A570.dec.bin` head.

---

## 7. Memory map (heuristic, after decrypt)

Addresses are **ECU absolute**.

| ECU range | Size | Role |
|-----------|------|------|
| `0x020000–0x021000` | 4 KiB | **Head descriptors** — 16-byte records, not vectors |
| `0x021000–0x044000` | ~140 KiB | **Data band A** |
| `0x044000–0x060000` | ~108 KiB | **Pad `0xA3`** |
| `0x060000–0x1A3000` | ~1.26 MiB | **Band B — primary body** (code + main cal) |
| `0x1A3000–0x1A5000` | ~8 KiB | Short pad / separator |
| `0x1A5000–0x1B5000` | ~64 KiB | **Band C** — secondary data; best table-hunt zone |
| `0x1B5000–0x200000` | ~300 KiB | **Pad `0xA3`** to end of image |

### Head pattern (`0x020000`)

```text
4C A4 xx xx  84 A4 A4 A4  84 A4 A4 A4  84 A4 A4 A4
```

Repeating fixed-size entries (descriptor table). **Not** a classic SuperH reset/interrupt vector table.

### Pad signature

Unused flash in this decrypt is dominated by **`0xA3`**, not `0xFF`. Implications:

- Checksum research must account for pad value.
- Diff tools should ignore pad when comparing tunes.
- “Blank” detection must not assume erased-FF.

### Table-ish candidates (heuristic only)

Band C cluster: `0x1A5A00`, `0x1A5B00`, `0x1A6000`, `0x1A6200`, `0x1A6800`  
Also seen: `0x074F00`, `0x0CE500`, `0x10C200`, `0x112700`, `0x13FF00`, `0x19B800`  

These are **not** named fuel/ignition maps — only offline entropy/variance hits.

### Tail / checksum footer

No obvious CRC32-style trailer at EOF (still `0xA3` pad). Checksum may sit **inside** a data band or use a non-obvious window. Whole-image sum mod 256 ≠ 0 under SH7058 rules.

---

## 8. MCU / disassembly (open)

- SH-2 vs SH-2A: **unresolved offline** (no clean vector table; no strong string evidence).
- Ghidra suggestion:
  1. Load `37805-RBR-A570.dec.bin` at base **`0x20000`**
  2. Try SuperH SH-2 and SH-2A on **band B only**
  3. Exclude `0xA3` pad ranges
  4. Mark head as 16-byte struct array, not code
- If both ISAs look wrong → prioritize bench readback over deeper offline RE.

---

## 9. ecu-db profiles

| Part number | Family | Addr | Start | Size | Checksum id | Seed/key | Tested |
|-------------|--------|------|-------|------|-------------|----------|--------|
| `37805-RBR-A570` | `Rbr` | `0x0E` | `0x20000` | `0x1E0000` | `unknown_rbr` | `honda_algo1` (provisional) | no |
| `37805-RBR` | `Rbr` | `0x0E` | `0x20000` | `0x1E0000` | `unknown_rbr` | `honda_algo1` | no |

Enum: `EcuFamily::Rbr`.

---

## 10. UDS notes for RBR

Same Honda-style stack as the rest of Re:Honda:

- ISO-TP on CAN 500k, 29-bit IDs above  
- Session: extended `10 03` → unlock → programming `10 02` before any erase/download  
- Security: `27 01` / `27 02` (algo **unproven** on RBR)  
- Download base/size from this analysis: **`0x20000` / `0x1E0000`**  
- Erase routines (`31 … FF00`) — **do not run** until unlock + checksum known  

### Bench order (safe)

1. `probe --part RBR` simulator  
2. Live session only: `probe --part RBR --simulate=false --adapter …`  
3. Optional unlock; log seed length and NRCs (`35` = wrong key)  
4. Optional RDBI  
5. Small upload read: `0x20000`, `0x100` bytes — diff vs decrypt  
6. **No erase / no full write**

Example:

```bash
cargo run -p re-honda -- probe --part RBR --unlock
cargo run -p re-honda -- probe --part RBR --simulate=false --adapter "<dll>"
```

---

## 11. Confidence summary

| Claim | Confidence |
|-------|------------|
| RWD parse (addr, start, size, key, cal list) | **High** |
| Pad = `0xA3` | **High** |
| Head = 16-byte descriptors | **High** |
| Band B/C = code + cal body | **Medium** (entropy) |
| Cipher correct for RBR payload | **Medium** (needs readback) |
| `honda_algo1` unlock works on RBR | **Low** (guess) |
| SH-2 / SH-2A identity | **Unknown** |
| Checksum algorithm | **Unknown** |

---

## 12. Open questions

1. Correct seed/key algorithm and constants for 37820-RBR / 37805-RBR  
2. Checksum algorithm and adjustment location  
3. MCU family and flash CPU map vs programming address  
4. Meaning of header-1 `1a82e57e` and header-4 six-byte fields  
5. Named calibration tables (fuel, ignition, …)  
6. Whether A510–A560 packs share the same map as A570  

---

## 13. Related docs

| Doc | Topic |
|-----|--------|
| `docs/11-rbr-memory-map.md` | Extended map / Ghidra detail |
| `docs/02-protocol.md` | UDS services |
| `docs/04-firmware.md` | RWD format |
| `docs/06-ecu-db.md` | Profile system |
| `README.md` / `ROADMAP.md` | Project-wide status |

---

*Append new bench findings here with dates. Prefer updating this file over relying on chat memory.*
