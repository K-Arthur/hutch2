# Conversations performance budget, December 27, 2026

Measured with `scripts/perf/conversations_budget.py` against a release build of
`hutch-daemon` at the conversations commit on `agent/abc-p2-conversations`.
The fixture is the baseline harness's deterministic 20,000-record run store
plus 100 direct conversations of 20 messages each (22,200 records in all). The
engine was idle; each endpoint got 2 warm-ups and 9 fresh-connection samples,
p95 by nearest rank. Load per CPU was 0.10 on a 4-core container.

| Measure | Budget (blueprint section 5) | Median | p95 | Within |
|---|---|---|---|---|
| Daemon startup to listening | 200 ms at 20,000 records | 143.4 ms | 165.5 ms | Yes |
| `GET /v1/conversations?limit=50` | 60 ms | 0.81 ms | 1.16 ms | Yes |
| `POST /v1/conversations/{id}/messages` to 202 | 50 ms | 0.35 ms | 0.54 ms | Yes |

Raw numbers: [2026-12-27-conversations.json](./2026-12-27-conversations.json).

The list is served from the store's in-memory conversation projection, so its
cost follows the page, not the transcript. Startup rebuilds that projection
while indexing the transcript once, the same pass the run index already makes.

Not measured here: added latency before the first streamed token (phase 0
spike B measured `session/load` with 50 replayed updates at 11.6 ms on the
real engine), daemon memory per live session, and cancel-to-`turn.ended`
under a tool call; the real-engine tests cover their behaviour, not their
timing.

Run it:

```sh
cargo build --release -p hutch-daemon
python3 scripts/perf/conversations_budget.py --out docs/performance/2026-12-27-conversations.json
```
