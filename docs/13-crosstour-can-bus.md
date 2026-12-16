# 2010 Honda Accord Crosstour V6 3.5L — CAN Bus Reverse-Engineering Research Document

This is the **11-bit body/powertrain bus**, not the ECU flash map. Flash layout stays in [`11-rbr-memory-map.md`](11-rbr-memory-map.md). The signal database is [`honda_crosstour_2010_v6.dbc`](honda_crosstour_2010_v6.dbc).

**Capture:** SavvyCAN 243 on `socketcan can0` at 500 kbit/s. The raw `Log-1.csv` is not in this repo.  
**Vehicle:** 2010 Honda Accord Crosstour EX-L V6 3.5L. A 17-character VIN was decoded from `0x40C` and is omitted here.  
**Capture duration:** 327.14 s (`435,504` standard 11-bit frames; `0` extended frames)  
**Vehicle state:** Parked, ignition ON, engine OFF (`0 RPM`, `0.0 kph`)

---

## 1. Bus Architecture & Honda Checksum Verification

All **33 broadcast CAN IDs** in `Log-1.csv` conform to Honda's 4-bit nibble-sum checksum:

$$(\text{sum of all payload nibbles} + \text{sum of all 3 CAN ID nibbles}) \bmod 16 = 8$$

Additionally, **32 of the 33 broadcast IDs** carry a 2-bit rolling counter (`0 → 1 → 2 → 3 → 0`) in **bits `5:4` of the final byte** (`COUNTER`), with the 4-bit checksum in **bits `3:0` of the final byte** (`CHECKSUM`). The sole exception is `0x1D0` (`WHEEL_SPEEDS`), where four 15-bit wheel speed channels occupy bits `0–59`, leaving only the 4-bit `CHECKSUM` in bits `59|4@0+`.

---

## 2. Diagnostic & Reflash Traffic (`0x7DF`–`0x7E7`)

`Log-1.csv` contains **339 diagnostic request frames** and **0 ECU response frames** (`0x7E8`–`0x7EF` absent):

| CAN ID | Count | Frame Payload | Meaning |
| :--- | :---: | :--- | :--- |
| `0x7DF` | 330 | `02 01 <PID> AA AA AA AA AA` | Functional OBD-II Mode `0x01` polling across 14 PIDs (`0x01, 0x03, 0x0A, 0x0B, 0x0C, 0x0D, 0x0F, 0x10, 0x11, 0x1E, 0x2C, 0x2D, 0x5E, 0xA6`) |
| `0x7E0` | 1 | `02 09 02 AA AA AA AA AA` | Physical OBD-II Mode `0x09` PID `0x02` (VIN request to ECM/PCM) |
| `0x7E0`–`0x7E7` | 8 | `03 19 02 FF AA AA AA AA` | Physical UDS Service `0x19` (`ReadDTCInformation`), sub-function `0x02`, status mask `0xFF` |

### Alignment with `Moises141/Re-honda`
The reflash path in this repo uses 29-bit ISO-TP (`0x18DAXXF1` / `0x18DAF1XX`). This capture did not show those IDs. It showed 11-bit OBD-II requests (`0x7DF`, `0x7E0`–`0x7E7`) and no matching responses. Broadcast names below come from `opendbc` (`honda_accord_touring_2016_can.dbc`, `_honda_2017.dbc`) plus this parked log. Unmapped signals in the DBC are hypotheses until a driven capture moves them.

---

## 3. Decoded Broadcast IDs (`opendbc` Matches — 9 IDs)

| Hex ID | Dec | Rate | DLC | Name (Sender) | Observed Values in `Log-1.csv` |
| :--- | :---: | :---: | :---: | :--- | :--- |
| `0x158` | 344 | 99.94 Hz | 8 | `POWERTRAIN_DATA` (`PCM`) | `XMISSION_SPEED = 0.0 kph` |
| `0x17C` | 380 | 99.94 Hz | 8 | `POWERTRAIN_DATA2` (`PCM`) | `ENGINE_RPM = 0`, `PEDAL_GAS = 0`, `GAS_PRESSED = 0`, `BRAKE_PRESSED = 0` |
| `0x188` | 392 | 99.94 Hz | 6 | `STEERING_SENSORS` (`EPS`) | `STEER_ANGLE = 0.0 deg`, `STEER_ANGLE_RATE = 0 deg/s` |
| `0x1A4` | 420 | 49.97 Hz | 8 | `VSA_STATUS` (`VSA`) | `USER_BRAKE` static (`0x0000`), `ESP_DISABLED = 0` |
| `0x1D0` | 464 | 49.97 Hz | 8 | `WHEEL_SPEEDS` (`VSA`) | `FL/FR/RL/RR = 0.0 kph` (checksum only, no counter) |
| `0x294` | 660 | 24.99 Hz | 8 | `SCM_COMMANDS` (`SCM`) | `RIGHT_BLINKER = 0`, `LEFT_BLINKER = 0`, `WIPERS_SPEED = 0` |
| `0x324` | 804 | 9.99 Hz | 8 | `CRUISE` (`PCM`) | Byte 0 = `69–71` (`29–31 °C` with `-40 °C` offset) |
| `0x405` | 1029 | 3.33 Hz | 8 | `DOORS_STATUS` (`BDY`) | All doors & trunk closed (`0`) |
| `0x40C` | 1036 | 3.33 Hz | 8 | `VIN_40C` (`BDY`) | Multiplexed ASCII (`mux 01–03`, bytes 1–6). The decoded VIN is omitted. |

---

## 4. Unmapped IDs With Live Changing Payloads (9 IDs)

### Previously Analyzed Changing IDs (6 IDs)
| Hex ID | Rate | DLC | Observed Behavior & Inferred Meaning |
| :--- | :---: | :---: | :--- |
| `0x095` | 97.58 Hz | 8 | Bytes 0–1 toggle `0x7FC0` (`511`) / `0x8000` (`512`), a 10-bit zero-centered sensor (`-1` / `0`); byte 3 toggles `0x34` / `0x38`. |
| `0x136` | 99.94 Hz | 8 | Byte 3 (`0x13–0x14`) and byte 5 (`0x5E–0x62`) exhibit minor ADC noise around `20` and `96`. |
| `0x13F` | 99.94 Hz | 8 | Bytes 0–1 jitter `0x0271–0x0283` (`625–643`); bytes 2–3 constant `0xFF6C` (`-148`). |
| `0x3D7` | 5.00 Hz | 8 | Alternates every 200 ms between `B0 C1 22 D1 01 00 00 [06\|24]` and `B0 00 00 00 00 00 00 [51\|7F]`; bit 6 of byte 7 is a phase flag. |
| `0x6C1` | 3.33 Hz | 1 | Pure `(COUNTER << 4) \| CHECKSUM` heartbeat (`0x05, 0x14, 0x23, 0x32`). |
| `0x6E5` | 3.33 Hz | 1 | Pure `(COUNTER << 4) \| CHECKSUM` heartbeat (`0x0F, 0x1E, 0x2D, 0x3C`). |

### Additional Live Changing IDs (3 IDs)
| Hex ID | Rate | DLC | Observed Payload | Behavior & Cross-Reference |
| :--- | :---: | :---: | :--- | :--- |
| `0x164` | 99.94 Hz | 8 | `02 00 40 69 [16\|17] 00 00 [CC]` | `METER_164` (Gauge Control Module). Byte 4 toggles `0x16`/`0x17` (9,082 transitions; average drifts `22.32 → 22.61`). On 2010 CR-Z, bit 0 is headlight switch and bytes 6–7 are vehicle speed (`00 00` parked). |
| `0x1AA` | 49.97 Hz | 8 | `7F FF 00 00 00 00 [67–69] [CC]` | `VSA_1AA` (VSA/ABS). Bytes 0–1 are `0x7FFF` (`32767`, neutral/unused sentinel); byte 6 jitters `103–105` (mean `103.7`). |
| `0x374` | 9.99 Hz | 7 | `[3B→3A] 00 00 00 00 00 [CC]` | `METER_374` (7-byte precursor to `STALK_STATUS`). Byte 0 steps from `0x3B` (`59`) to `0x3A` (`58`) at `t = 155.25–163.05 s` (9 hysteresis transitions). |

---

## 5. Static Unmapped IDs & ECU Scheduler Grouping (15 IDs)

### All-Zero Static Keepalives (8 IDs)
- **100 Hz:** `0x039` (DLC 2, `XXX_1` in 2016 Accord DBC), `0x0E5` (DLC 4), `0x13A` (DLC 8)
- **10 Hz:** `0x333` (DLC 7)
- **5 Hz (`0x3C3`, `0x3C5`, `0x3C6`, `0x3C7`, DLC 8):** Four 8-byte all-zero frames from the same ECU interleaved on alternating 100 ms ticks (`0x3C5`/`0x3C6` at `+62.2 ms`, `0x3C3`/`0x3C7` at `+161.1 ms`), characteristic of 4-channel status blocks (e.g., TPMS, parking sensors, or SRS) inactive while parked.

### Non-Zero Static Payloads (7 IDs)
| Hex ID | Rate | DLC | Static Payload | Notes & Scheduler Group |
| :--- | :---: | :---: | :--- | :--- |
| `0x305` | 10.00 Hz | 2 | `80 [CC]` | 2-byte `SEATBELT_STATUS` (`BDY`); bit 7 (`0x80`) = `SEATBELT_DRIVER_LAMP` (unbuckled). |
| `0x1DC` | 49.97 Hz | 4 | `02 00 00 [CC]` | Matches `XXX_5` (`476`, DLC 4) in 2016 Accord DBC. |
| `0x401` | 3.30 Hz | 7 | `00 00 00 03 00 00 [CC]` | Asynchronous `302.5 ms` period (separate ECU). |
| `0x377` | 10.00 Hz | 8 | `00 CF 82 67 C1 00 01 [CC]` | Fires in `41.2–42.5 ms` burst with `0x374`, `0x378`, `0x428` (`METER` / `BDY`). |
| `0x378` | 10.00 Hz | 8 | `08 21 04 12 1D 20 00 [CC]` | Same `41.2–42.5 ms` `METER` / `BDY` scheduler burst. |
| `0x428` | 3.33 Hz | 7 | `03 09 00 00 56 8F [CC]` | Same `41.2–42.5 ms` burst; matches `XXX_28` (`1064`, DLC 7) in 2016 Accord DBC. |
| `0x454` | 3.33 Hz | 6 | `22 E9 02 15 5F [CC]` | Fires at `+162.3 ms` alongside `0x3C3`/`0x3C7`; matches `XXX_31` (`1108`) in 2016 Accord DBC. |

---

## 6. Recommended Next-Capture Test Sequence

To isolate the remaining static bits in the 18 unmapped IDs, record a 60–90 second log with **one control toggled every 5 seconds**:
1. **Engine start + idle** (separates `0x136`, `0x13F`, `0x377`, `0x378`, `0x454` powertrain/alternator states).
2. **Driver & passenger seatbelt buckle/unbuckle** (verifies `0x305` and any passenger bit).
3. **Headlights OFF → Parking → Low Beam → High Beam → Fog** (verifies `0x164` byte 0 and `0x374`).
4. **Brake pedal press & `P → R → N → D → S` shift** (isolates `0x1AA`, `0x1DC`, `0x13A`, `0x0E5`).
5. **Slow roll forward + left/right steering lock** (isolates `0x095`, `0x164` speed, `0x1AA` yaw/lateral, and `0x3C3–0x3C7`).
