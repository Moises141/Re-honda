# 10 — Safety & Logging

## Safety defaults

| Control | Default |
|---------|---------|
| Simulate / dry-run | On |
| Pin-12 programming voltage | Off |
| Min battery voltage | 11.5 V |
| Live erase confirmation | Default **No** (when implemented) |
| Stock backup | Offered before erase; recommended |

## Logging

- CLI and GUI should surface a human-readable timeline (session, unlock, block progress).
- Optional full CAN frame logs are a goal for live sessions (export for bug reports).
- Prefer `tracing` in libraries; UI/CLI attach subscribers.

## Failure behavior

Destructive steps must fail closed: on NRC, timeout, or validation error, stop the state machine and leave a clear last-error string. Do not continue the transfer loop after an unrecoverable error.
