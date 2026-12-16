# 07 — Diagnostics

**Crate:** `diagnostics`

## Purpose

Supporting diagnostic functionality that is useful both before and after a reflash:

- Read VIN
- Read Calibration ID
- Read DTCs (and clear them)
- Basic live data
- OBD2 mode 01/03/04/07/0A support where useful

---

## Priority Features

1. **VIN Reading** (multi-frame) — Critical for confirming you are talking to the correct vehicle
2. **Calibration ID** — Confirms the current software version
3. **Post-flash DTC scan** — Across multiple modules if possible
4. Simple OBD2 scanner for convenience

---

## Design Notes

- Should work even when the ECU is in a normal (non-programming) session
- Must handle multi-frame responses cleanly
- Should not require security access for basic reads

---

**Status:** `read_vin` (`0xF190`) and `read_calibration_id` are implemented and covered by mock multi-frame tests. DTC read/clear, live data, and OBD2 modes are not implemented. Nothing here has been run against a vehicle.