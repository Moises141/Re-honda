**Canonical RBR write-up:** [`RBR_Family_Analysis.md`](../RBR_Family_Analysis.md) (root of repo).

The 11-bit body-bus survey is separate: [`13-crosstour-can-bus.md`](13-crosstour-can-bus.md) and [`honda_crosstour_2010_v6.dbc`](honda_crosstour_2010_v6.dbc). Those IDs are not flash addresses.

# 11 — 37805-RBR memory map notes

Source file: `testdata/37805RBR_A570M5__A1609100.rwd`  
Also decrypted payload: `testdata/37805-RBR-A570.dec.bin` (for offline analysis)

## RWD header (parsed)

| Field | Value |
|-------|--------|
| Signature | `Z\r\n` (0x5A) |
| File checksum | Matches (body sum LE) |
| Header 0 | `00` |
| Header 1 | `1a82e57e` (4-byte field / CVN-related) |
| Header 2 (ECU addr) | **`0x0E`** |
| Header 3 (versions) | `37805-RBR-A510` … **`A570`** (7 entries) |
| Header 4 (security key fields) | 7×6-byte records (`12 34 aa 55 11 11`) |
| Header 5 (cipher key) | **`0d 52 7e`** |
| Firmware start | **`0x00020000`** |
| Firmware length | **`0x001E0000`** (1 966 080 bytes) |

CAN IDs: request `0x18DA0EF1`, response `0x18DAF10E`.

## Comparison to SH7058 (R40)

| | SH7058 R40 | RBR A570 sample |
|--|------------|-----------------|
| ECU addr | often `0x10` | `0x0E` |
| Flash start | `0x8000` | `0x20000` |
| Payload size | `0xF8000` (~992 KiB) | `0x1E0000` (1.875 MiB) |
| Checksum | mod-256 @ `0x8400` | **unknown** (do not apply SH7058) |

## Offline region sketch (after 3-byte decrypt)

Addresses = `0x20000 + offset` in ECU space.

| Offset range | ECU abs (approx) | Notes from entropy scan |
|--------------|------------------|-------------------------|
| `0x00000–0x1FFFF` | `0x20000–0x3FFFF` | Mixed entropy — likely code / structured |
| `0x20000–0x3FFFF` | `0x40000–0x5FFFF` | Low entropy island |
| `0x40000–0x18FFFF` | `0x60000–0x1AFFFF` | Sustained mid/high entropy — main body |
| `0x190000–0x1DFFFF` | `0x1B0000–0x1FFFFF` | Low entropy tail (padding / unused?) |

Whole-image sum mod 256 ≠ 0 with SH7058 rules — **RBR needs its own checksum research**.

## Profile status

- `ecu-db`: `37805-RBR-A570` + family prefix `37805-RBR` (`EcuFamily::Rbr`)
- Seed/key: provisional `honda_algo1` until bench probe
- Checksum id: `unknown_rbr`
- `tested: false`

## Next probes (bench)

1. Live `probe --part RBR` with ECU addr `0x0E` (session only, then unlock).  
2. Log NRCs for seed/key.  
3. Only after unlock is solid: carefully map read windows — never erase until checksum is understood.

## Calibration / data region analysis (A570 decrypt)

Addresses are **ECU absolute** (`0x20000 + file offset`). Payload decrypted with RWD key `0d527e` (standard Honda 3-byte permute). Treat structure as **working hypothesis** until bench reads confirm.

### Coarse map

| ECU range | Size | Role (heuristic) |
|-----------|------|------------------|
| `0x020000–0x021000` | 4 KiB | Structured head — repeating 16-byte records (`4C A4 … 84 A4 A4 A4`), likely vector/descriptor table, not free-form cal |
| `0x021000–0x044000` | ~140 KiB | **DATA band A** — mid entropy, non-fill; first major live region |
| `0x044000–0x060000` | ~108 KiB | **PAD** — almost pure `0xA3` |
| `0x060000–0x1A3000` | ~1.26 MiB | **DATA band B (primary)** — main code + calibration body |
| `0x1A3000–0x1A5000` | ~8 KiB | Short pad / separator (`0xA4`-ish) |
| `0x1A5000–0x1B5000` | ~64 KiB | **DATA band C** — secondary island; denser table-like windows |
| `0x1B5000–0x200000` | ~300 KiB | **PAD** — pure `0xA3` tail to end of RWD image |

Flash window advertised by RWD ends at **`0x200000`**.

### Pad signature

Unused areas are **not** `0xFF`. After decrypt they are dominated by **`0xA3`** (and sometimes `0xA4`). That matters for:

- checksum research (pad value enters the sum),
- “blank” detection (don’t assume erased-FF),
- diffing tunes (ignore pad when comparing).

### Where calibration *tables* likely live

Honda axis/table definitions are not labeled in the binary. Offline heuristics point at:

1. **Band B (`0x060000–0x1A3000`)** — primary place for program + embedded cal.  
2. **Band C (`0x1A5000–0x1B5000`)** — smaller, higher “table-ish” 256-byte windows (mid entropy, high u16 variance), good first place to hunt 2D maps.  
3. **Band A (`0x021000–0x044000`)** — secondary data; may be config, tables, or code.

No long clean monotonic u16 axis runs showed up in a shallow scan (common when axes are s16, non-uniform spacing, or interleaved with map data).

### Sample “table-ish” windows (heuristic only)

ECU addresses worth a closer look in a hex editor / tuner tool:

- `0x1A5A00`, `0x1A5B00`, `0x1A6000`, `0x1A6200`, `0x1A6800` (band C cluster)
- `0x074F00`, `0x07F300`, `0x0AF200`, `0x0CE500`
- `0x10C200`, `0x112700`, `0x115400`, `0x13FF00`
- `0x19B800`, `0x19F400`

These are **candidates**, not named maps (fuel, ignition, etc. still unknown).

### Head pattern (file `+0`)

```text
4C A4 62 D4  84 A4 A4 A4  84 A4 A4 A4  84 A4 A4 A4
4C A4 47 28  84 A4 A4 A4  ...
```

Repeating **16-byte** slots with a fixed prefix `4C A4` — consistent with a pointer/descriptor table at the image base, not RPM/load axes.

### Implications for Re:Honda

- Memory map in `ecu-db` (`start=0x20000`, `size=0x1E0000`) matches the RWD.  
- Checksum work should **exclude or specially treat** `0xA3` pad, or discover the OEM algorithm on the real layout.  
- Bench **read_memory** probes should target band B/C first, not the pad.  
- Do not apply SH7058 `0x8400` adjustment to this image.


## Head / tail island inspection

### Head (`ECU 0x020000`, file `+0`)

Not a classic SuperH reset vector table (no VBR-style PC/SP pairs landing in-image).

Instead: **tight 16-byte records**:

```text
4C A4 xx xx  84 A4 A4 A4  84 A4 A4 A4  84 A4 A4 A4
```

- Byte0–1 stable prefix `4C A4`
- Byte2–3 vary (`62 D4`, `47 28`, `47 3C`, `47 10`, …) — look like discriminators or short offsets
- Remaining 12 bytes mostly `84 A4 A4 A4` filler inside the record

First ~4 KiB is almost entirely this pattern → **descriptor/table of fixed-size entries**, not interrupt vectors and not calibration axes.

**ASCII / ID strings:** no clear `37805-RBR-…`, `Honda`, or cal-ID strings in the decrypt. Readable ASCII hits look like noise. Cal IDs live in the **RWD header**, not obviously mirrored in the payload.

**In-image pointers:** no dense field of `u32` values in `[0x20000, 0x200000)` in the head or the start of band B (sampled). Either:

- pointers use a different base / width,
- code is not flat SH with absolute flash addresses, or
- **decrypt still needs bench confirmation** (see below).

### Tail

| Region | Finding |
|--------|---------|
| End of band B ~`0x1A3000` | Transitions into `A4`/`A3`-ish padding |
| Band C `0x1A5000–0x1B5000` | Structured mid-entropy data (best table hunt zone) |
| `0x1B5000–0x200000` | Flat **`0xA3` pad** to image end |
| Last 256 bytes | Still pad — **no checksum footer** standing out at EOF |

Footer-ish non-pad bytes immediately before pad boundaries are short and not an obvious CRC32 trailer; checksum may be **inside** a data band or computed over a window we have not identified.

### Ghidra load recommendation

Until a live readback confirms bytes:

1. Load `37805-RBR-A570.dec.bin` as raw binary.  
2. Load address **`0x00020000`** (match RWD `firmware_start`).  
3. Try language **SuperH:SH-2** and **SuperH:SH-2A** on band B (`0x60000+`) — compare which yields saner function starts.  
4. Do **not** trust auto analysis on the `0xA3` pad; exclude `0x44000–0x60000` and `0x1B5000–0x200000`.  
5. Mark head `0x20000–0x21000` as a **custom 16-byte struct array**, not code.

If neither SH-2 nor SH-2A disassembly looks coherent on band B, treat MCU family as **unconfirmed** and prioritize a bench `read_memory` of `0x20000` (256 bytes) vs this file.

---

## Addressing: `0x20000` relative vs absolute

| Question | Answer from this RWD |
|----------|----------------------|
| What does `firmware_start = 0x20000` mean? | Address used in the **RWD / download path** for the payload base (same field SH7058 uses as `0x8000`). |
| Where does the image live in the file? | File offset `0` ↔ ECU/program address **`0x20000`**. |
| Span? | `0x20000 + 0x1E0000 = 0x200000` (exclusive end). |
| Is `0x20000` an offset inside a larger MCU map? | **Unknown from the file alone.** It is the **programming base** Honda put in the container. CPU physical/virtual flash base could be the same or translated by the bootloader. |
| Relation to SH7058 `0x8000` | Different product: R40 payload starts at `0x8000` size `0xF8000`. RBR starts at `0x20000` size `0x1E0000`. **Do not mix maps.** |

**Working rule for Re:Honda:** treat `memory_map.start_address = 0x20000` and `size = 0x1E0000` as the **UDS RequestDownload / RequestUpload** window from this RWD. CPU identity (SH-2 vs SH-2A vs other) stays **TBD** until disassembly or documentation is confirmed.

### Confidence notes

- Header parse, size, key, cal list: **high** (container checksum OK).  
- Pad = `0xA3`: **high** (huge runs).  
- Head = 16-byte descriptors: **high**.  
- Band B/C = code + cal: **medium** (entropy only).  
- Cipher correctness for RBR: **medium** — same algorithm as R40, but no in-payload cal strings/vectors to cross-check; **bench readback is the proof**.  
- SH-2 vs SH-2A: **unresolved** offline.

