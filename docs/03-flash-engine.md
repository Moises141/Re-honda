# 03 — Flash Engine

**Crate:** `re-honda-flash-engine`

## Purpose

High-level orchestrator for a reflash session. Takes a validated `Firmware`, a live
`UdsClient`, and `FlashOptions`, then runs the state machine:

```
Idle → Connected → SessionExtended → SecurityUnlocked
  → (dry-run stops here)
  → ProgrammingSession → Erased → DownloadAccepted
  → Transferring → TransferComplete → Finished
```

## FlashOptions

| Field | Default | Meaning |
|-------|---------|---------|
| `dry_run` | `true` | Unlock only — never erase or write |
| `min_voltage` | `11.5` | Abort if battery below this |
| `allow_programming_voltage` | `false` | Pin 12 gate |
| `security_level` | `Level01` | 0x01/0x02 for .rwd |
| `max_block_size` | `0` | 0 = use ECU value from 0x34 |

## Sequence

1. **Preflight** — voltage + `Firmware::validate()`
2. **Extended session** `10 03` + TesterPresent
3. **Security Access** via pluggable `SeedKeyAlgorithm`
4. **Dry-run exit** if requested
5. **Programming session** `10 02`
6. **Backup** (optional) — RequestUpload `35` + TransferData read → stock `.bin`
7. **Erase** — RoutineControl `31 01 FF00` + poll results
8. **RequestDownload** `34` (addr/size from firmware metadata)
9. **TransferData** `36` loop (block sequence counter)
10. **TransferExit** `37`
11. **Post-check** — RoutineControl `31 01 FF01` (dependencies)

## CLI

```bash
# Unlock only against mock ECU
re-honda flash path/to/37805-R40-A170-M1.rwd.gz --dry-run

# Full download sequence on MOCK (first 4 KiB if image is large)
re-honda flash path/to/file.rwd.gz
```

Live J2534 path is not wired yet — the CLI always uses `MockTransport` for now.

## Status

| Step | Status |
|------|--------|
| State machine + progress | Done |
| Safety gates (voltage, dry-run) | Done |
| Unlock via ecu-db algorithms | Done |
| RequestDownload / TransferData / Exit | Done (UDS scaffolding) |
| Erase routine 0x31 FF00 | Done (start + poll) |
| Post-transfer check 0x31 FF01 | Done |
| Stock backup (RequestUpload) | Done |
| CLI `backup` + `flash --backup` | Done |
| Real adapter | Not yet |
| Full 1 MB transfer on mock without truncation | Later (streaming FC) |

