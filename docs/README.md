# docs

Product documentation: architecture notes, decisions, runbooks, and the notes
for the check suite. Slice and plan material stays at the repo root.

The Phase 0 spike record stays under [`spike/`](spike/) and is not rewritten; it
is the evidence the S0.8 verdict rests on. `BUILD-PLAN.md` and
`HUTCH-REBOOT-PLAN.md` at the root are synced by Muse, so build sessions do not
edit them here. Dated performance baselines live in
[`performance/`](performance/), produced by the harness in
[`scripts/perf/`](../scripts/perf/README.md).

The push-only relay forwarder (S4.1) lives in [`../relay/`](../relay/) with its
protocol and runbook in [relay/README.md](../relay/README.md) and the build
record in [relay/S4.1-STATE-BACK.md](../relay/S4.1-STATE-BACK.md).

Accounts and Relay + Sync (S4.2) live in [`../accounts/`](../accounts/) with
routes in [accounts/README.md](../accounts/README.md) and the build record and
differences in [accounts/S4.2-STATE-BACK.md](../accounts/S4.2-STATE-BACK.md).
