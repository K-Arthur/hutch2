# daemon

Hutch's local daemon core: the long-running service that supervises the
ZeroClaw daemon, owns run lifecycle and the transcript store, and serves the
versioned C1 client API. Product code lands here from S1.3 onward.

Not here: policy decisions (`policy/`), contract definitions (`contracts/`), or
any client UI (`clients/`).

## Supervisor (S1.3)

- `src/supervisor/` — install, start, stop, health check, update, log capture,
  and the intended-state machine. Readiness is always the ACP `initialize`
  result, never process existence. An exit is a failure only when the intended
  state was running; a requested stop is always clean.
- `src/main.rs` — the `hutch-daemon` probe CLI: `install`, `probe`, `update`,
  `status`, `logs`, `version`.
- Pin: `src/supervisor/pin.rs` (ZeroClaw 0.9.0, commit `6c78ba5…`, 49,444,960
  bytes, SHA-256 `665ea13…`). The active and previous pins are recorded in
  `<app-data>/installed.json`; binaries live in `<app-data>/bin/`.
- Logs: `<app-data>/logs/zeroclaw.log`, exposed through the supervisor and the
  `logs` command. App-data defaults to `~/.local/share/hutch` on Linux and can
  be overridden with `HUTCH_APP_DATA`.
- Scripted evidence against the real pinned binary:
  `scripts/check_supervisor.py crash` and
  `scripts/check_supervisor.py metrics`.
