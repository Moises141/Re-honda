# Transport

The transport crate abstracts CAN adapters and provides software ISO-TP.

## Backends

- **Mock** — in-process, used by CLI/GUI simulate mode
- **GS-USB** — candleLight / CANable (feature `hw-gs-usb`)
- **SLCAN** — LAWICEL serial (feature `hw-slcan`)
- **J2534** — PassThru (scaffolding present)

## ISO-TP

Software ISO-TP handles single-frame and multi-frame transfers so cheap adapters that only move raw CAN frames can still speak UDS.

## Capture

`CapturingTransport` wraps any backend and records TX/RX frames for sniffing and post-session dumps.
