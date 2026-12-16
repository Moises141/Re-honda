# Calibration reference files

Tests and development need known calibration files. Record their hashes so
everyone can confirm they have the same bytes.

| File | Bytes | SHA-256 | Trailer sum | Matches `.gz` |
|------|-------|---------|-------------|---------------|
| `37805-R40-A170-M1.rwd` | 1015986 | `e3be18efed3cf50783931626315cbd010436d65ff7d64bd700a7d1aa1e6d0ad2` | pass | yes |
| `37805-R40-A220-M1.rwd` | 1015890 | `b027c00e02a36f8d7f1a2f99f41bbc1fe0839d21cc5d6280159e386317804d6f` | pass | yes |
| `37805RBR_A570M5__A1609100.rwd` | 1966282 | `e5cf01d520f710db7e31dd062ddffabf4a757773f2b4c6f22b4bc3f6bb8091ba` | pass | yes |

Trailer sum: the last 4 bytes equal the little-endian 32-bit sum of all earlier bytes.

**What this does not prove:** that a file is an unmodified Honda release. That
needs a match against a second independent source, such as an official download
or a read from a stock ECU. Neither has been done here. A matching checksum only
shows the file is internally consistent.

## Where the files are

The three `.rwd` files and their `.gz` copies are in `testdata/` in this repository. The hashes above are how you check that your copy matches these bytes. A matching hash does not make the file an official Honda release.

RBR images still have no payload checksum check. Do not flash them.
