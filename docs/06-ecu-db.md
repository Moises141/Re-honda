# 06 — ECU Database

**Crate:** `re-honda-ecu-db`

## Purpose

Central registry of ECU profiles: memory maps, unlock levels, seed/key algorithms, CAN address.

## Built-in profiles (development)

| Part number | Family | ecu_addr | Checksum | Seed/key |
|-------------|--------|----------|----------|----------|
| 37805-R40-A170 | SH7058 | 0x10 | sh7058_mod256 | honda_algo1 |
| 37805-R40-A220 | SH7058 | 0x10 | sh7058_mod256 | honda_algo1 |
| 37805-R42-A240 | SH7058 | 0x10 | sh7058_mod256 | honda_algo1 |
| 37805-RBR | Unknown | 0x10 | sh7058_mod256 | honda_algo1 |
| 37805-RRA (Civic) | SH7058 | 0x10 | sh7058_mod256 | honda_level41_civic |

RBR is the **2010 Crosstour 3.5** placeholder (user’s car).

## Seed/key algorithms

| Id | Description |
|----|-------------|
| `honda_algo1` | 2-byte seed→key (UnlockECU HondaAlgo1 style, parameterized) |
| `honda_level41_civic` | Level 0x41 using published Civic 2006–2010 constants |
| `honda_level41_ridgeline` | Level 0x41 using published Ridgeline constants |

```rust
let algo = algorithm_by_id("honda_algo1").unwrap();
let key = algo.compute_key(&seed, SecurityLevel::Level01)?;
```

## Status

| Item | Status |
|------|--------|
| R40/R42 profiles from real files | Done |
| Crosstour RBR placeholder | Done |
| HondaAlgo1 + Level41 table | Done |
| Full seed/key validation on hardware | Not yet |
| More families / algos | As needed |
