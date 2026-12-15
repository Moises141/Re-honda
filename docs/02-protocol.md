# Protocol

UDS client on top of ISO-TP.

Services implemented:
- 0x10 DiagnosticSessionControl
- 0x3E TesterPresent
- 0x27 SecurityAccess (pluggable seed/key)
- 0x22 ReadDataByIdentifier
- 0x34/0x36/0x37 RequestDownload / TransferData / TransferExit
- 0x31 RoutineControl (erase scaffolding)
- 0x35 RequestUpload (backup)

Honda CAN IDs are derived from the RWD ECU address byte.
