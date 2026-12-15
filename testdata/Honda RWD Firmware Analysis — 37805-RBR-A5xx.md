# Honda RWD Firmware Analysis

## File: 37805RBR\_A570M5\_\_A1609100.rwd

## 1. File Identity

| Field | Value |
| --- | --- |
| Format | Honda "RWD" reflash container (Z-format, signature `5A 0D 0A`), used by Honda's J2534 Rewrite (HDS) tool |
| File size | 1,966,282 bytes |
| Module | 37805 — PCM/ECU |
| Compatible part numbers | 37805-RBR-A510, A520, A530, A540, A550, A560, A570 (this file updates any of these to A570) |
| Payload size | 0x1E0000 (1,966,080 bytes / 1.875 MiB) |
| Checksum (file trailer) | Verified — equals the little-endian 32-bit sum of all preceding bytes |

## 2. Microcontroller (confirmed)

The target is a **Freescale/Motorola MPC55xx family microcontroller** (e200z6 PowerPC core — e.g. MPC5554/MPC5566 class), as identified by the user. This is confirmed by the decrypted payload:

- Big-endian 32-bit PowerPC instruction words throughout
- A valid **interrupt/exception vector table at address 0x0**, consisting of `b` (branch) instructions, e.g. `48 00 42 D0` at offset 0
- 8,054 occurrences of `blr` (`4E 80 00 20`), 3,444 `mflr r0`, 4,415 `mtlr r0`, and 3,477 `stwu r1,-x(r1)` stack-frame prologues — all standard PowerPC/e200 function patterns
- Embedded strings: `TinyOSEK 1.1 (OSEK OS 2.2.2 COM 3.0.3 OIL 2.5)` and `TinyOS 1.0.4` — the firmware runs on the **TinyOSEK real-time operating system**, standard in automotive PowerPC ECUs
- Internal part-family strings such as `  MPCH7FxBC320 `, `  MPCH7FxFE322 `, etc. — consistent with Freescale MPC55xx part naming

## 3. Flash Layout

| Payload offset | Size | Content |
| --- | --- | --- |
| `0x000000`–`0x024590` | \~146 KiB | **Bootloader / base OS firmware block** (per user), containing the vector table and low-level startup code |
| `0x024590`–`0x03FFF8` | \~111 KiB | Erased (0xFF fill) |
| `0x040000` | — | Application start marker: `00 00 ED FA` / `12 34 AB D3` sequence at the 256 KiB boundary |
| `0x040000`–`0x194DB8` | \~1.3 MiB | Main application code and calibration tables |
| `0x194DB8`–`0x1E0000` | \~301 KiB | Erased (0xFF fill), with a `01 23 45 67 89 AB CD EF` sentinel/test pattern just before it |

About 77% of the 1.875 MiB flash is populated; the rest is erased/reserved space, which is normal and expected.

## 4. Decryption

The payload is encrypted with a simple per-byte substitution cipher: `e = (((i − k3) XOR k2) + k1) mod 256`.

The three key bytes (`k1=0x0D, k2=0x52, k3=0x7E`) are stored **in the file's own header** (header field 5), so no external key material was needed. This matches the scheme used by the open-source `rwd-xray` project (Honda/Acura calibration extractor), adapted here to this file's specific header layout.

Decryption was verified by:

- Erased flash correctly resolving to `0xFF` and zero-fill to `0x00`
- Recovery of a valid, well-formed PowerPC vector table and consistent instruction idioms across the whole code region
- Recovery of plain-text identification strings, most notably:

> `REL_TK_HondaY8Y_H1_570_y8yh5710`

This string (appearing twice) encodes the Honda internal release tag, matching the **A570** part number in the filename, and a version/footer tag `57 10 00 09` found in the last 12 bytes of the firmware image — consistent with calibration version "57.10.00.09" or similar internal versioning.

## 5. Safety / Integrity Assessment

**What this analysis supports:**

- The file is **not corrupted** — its checksum is valid.
- The decrypted contents are **structurally genuine Honda PCM firmware** — a real PowerPC/e200 vector table, real OSEK OS strings, Honda-specific internal release tags, and a layout (boot block / erased gap / application+calibration / erased gap / version footer) consistent with how Honda organizes these images. There is no indication of injected code, corrupted structure, or non-Honda content.
- The compatible-part-number list and release tag are internally consistent with the filename (A510–A570 family, A570 release).

**What this analysis cannot certify:**

- Static inspection of the binary cannot confirm that the **calibration logic itself** (fuel maps, ignition timing, torque limits, etc.) is correct or safe for a specific engine/vehicle build — that requires either Honda's own validation or comparison against a known-good reference calibration for the exact VIN/ECU part number.
- It cannot confirm the file came from an authorized Honda source rather than a copy of a genuine file — a bit-perfect copy of real firmware would pass every check performed here even if obtained outside official channels.
- It does not replace the J2534 tool's own part-number/VIN compatibility check performed at flash time.

**Recommendation:** Nothing found here indicates the file is unsafe or tampered with. Before flashing to a vehicle, still confirm the exact ECU part number currently installed matches one of the seven compatible numbers listed above, use a stable power supply during the flash, and do not interrupt the process.

## 6. Diagnostic-Safe Service IDs (for a read-only tool)

This section is for building a diagnostic tool that reads data without ever triggering a reflash. It's based on the standardized ISO 14229 (UDS) service set, which Honda's PCM implements like virtually all modern ECUs.

### Service ID table

| Hex | Service | Write risk |
| --- | --- | --- |
| `0x10` | DiagnosticSessionControl | Depends on sub-function. Sub `0x01` (default) and `0x03` (extended) are safe/read-oriented. Sub `0x02` (**programming session**) is the gateway into reflash mode — never send this sub-function. |
| `0x22` | ReadDataByIdentifier | Read-only. Safe. |
| `0x19` | ReadDTCInformation | Read-only. Safe. |
| `0x14` | ClearDiagnosticInformation | Writes (clears DTC memory). Low risk, but not read-only — gate behind explicit user confirmation. |
| `0x3E` | TesterPresent | No-op heartbeat. Safe. |
| `0x2F` | InputOutputControlByIdentifier | Can write to live I/O / actuators. Avoid unless actuator tests are specifically intended. |
| `0x27` | SecurityAccess | Not destructive on its own, but it's the seed/key exchange that **unlocks** the write services below. Do not implement seed/key handling at all — without it, the tool structurally cannot reach the reflash services even by accident. |
| `0x2E` | WriteDataByIdentifier | Write. Omit entirely. |
| `0x31` | RoutineControl | Write risk — used to trigger erase, checksum, and flash-programming routines. Omit, or allow-list only known-safe (non-erase) routine IDs if ever needed. |
| `0x34` | RequestDownload | Reflash entry point. Omit entirely. |
| `0x36` | TransferData | Writes raw flash data. Omit entirely. |
| `0x37` | RequestTransferExit | Closes a flash transfer; irrelevant without 0x34/0x36. Omit. |
| `0x11` | ECUReset | Not a flash write, but can disrupt an in-progress flash elsewhere on the bus. Safe to include for normal diagnostic use (e.g. reset after a session). |

**Practical rule:** implement an **allow-list**, not a block-list — only `0x10` (sub `01`/`03`), `0x22`, `0x19`, `0x3E`, and optionally `0x14`/`0x11`. Never implement `0x27`, `0x2E`, `0x31`, `0x34`, `0x36`, or `0x37`. Since every write/reflash path requires security access (`0x27`) first, leaving that one service out closes off the entire write path even if another part of the tool misbehaves.

### Why a physical-address blocklist isn't reliable here

The flash layout mapped earlier in this document (boot block `0x000000`–`0x024590`, application/calibration `0x040000`–`0x194DB8`) describes **offsets inside the .rwd container file**, not necessarily the **physical flash addresses** the ECU's bootloader expects in a UDS `RequestDownload` request. J2534 reflash tools send an address+length pair resolved internally by the ECU's own flash driver, and that mapping isn't guaranteed to match the file's layout one-to-one.

A scan of the decrypted boot block (`0x0`–`0x24590`) for 32-bit address constants (`lis`/`ori` immediate-load pairs matching the known boundaries) found no clean match — the real bounds-check logic is likely built through a lookup table or relocatable base register rather than a bare immediate value, so a verified address table can't be responsibly derived from static inspection alone.

**Recommendation:** rely on the service-ID allow-list above rather than an address blocklist. If the exact address windows used by Honda's own J2534 tool are needed, the authoritative source is a bus trace (CAN/K-Line log) of a real HDS reflash session showing the actual `RequestDownload`/`TransferData` frames — that is more trustworthy than inferring addresses from static firmware bytes.
