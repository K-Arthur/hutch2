# Performance baseline harness

The performance programme starts here: synthetic fixture stores at fixed sizes,
a load-gated measurement protocol, and dated baselines that later fixes must
beat. This harness changes no product behaviour.

## Layout

- `fixture_store.py` / `fixture_records.py` / `fixture_payloads.py` build
  deterministic 20-record runs. Every tenth run has a decided approval; the
  last run has one pending approval and does not end. `--verify` rebuilds twice
  and asserts byte identity.
- `measure_baseline.py` orchestrates the run. `baseline_fixture.py`,
  `baseline_endpoints.py`, `baseline_desktop.py` and `baseline_report.py` hold
  seeding, endpoint/startup sampling, desktop clocks/census and rendering.
- `perf_environment.py` has load sampling and fresh-connection HTTP/SSE timers;
  `perf_daemon.py` runs the daemon; `perf_proxy.py` is the request-census proxy;
  `perf_desktop.py` launches one shell; `perf_support.py` re-exports them.
- `baseline_soak.py` starts a real scripted-ACP parked approval, holds an
  approvals long-poll and samples daemon CPU and pending-list latency.
- `check_harness.py` is the fast determinism self-check run by `check.sh`.

## Fixture sizes and protocol

The referenced lane findings files (`findings-P3-daemon.md` and
`findings-P1-desktop.md`) were not present in this worktree, so the protocol
parameters below are the stricter choices recorded in the review synthesis and
the existing first-frame scripts: fresh connections, warm repeats, p95 nearest
rank, and the separate spawn/setup/first-frame/IPC clocks.

The default sizes are 1,000 / 2,000 / 4,000 records (50 / 100 / 200 runs); the
lower size brackets the live transcript's record count and byte size, and the
upper size exercises the scaling shape without making the quadratic baseline
take hours. Each endpoint gets 2 warmups and 9 measured fresh-connection
samples; p95 uses nearest rank. Each desktop route gets 3 warm launches
(`#/activity?tab=tasks` and `#/approvals`) with the daemon already listening and
page cache not dropped. The soak runs for 10 seconds at the largest fixture
size. Every phase samples `/proc/loadavg`, load per CPU and CPU busy, and aborts
when load per CPU exceeds `--max-load-per-cpu` (default 2.0) or CPU busy exceeds
`--max-cpu-busy` (default 0.75), so a busy machine cannot silently pollute the
recorded baseline.

## Run it

```sh
cargo build --release -p hutch-daemon -p hutch-desktop
python3 scripts/perf/fixture_store.py --records 1000 --out /tmp/hutch-perf-1000 --verify
python3 scripts/perf/fixture_store.py --records 4000 --out /tmp/hutch-perf-4000 --verify
python3 scripts/perf/measure_baseline.py \
  --out docs/performance/2026-12-18-baseline.json \
  --report docs/performance/2026-12-18-baseline.md
```

The latest baseline is [docs/performance/2026-12-18-baseline.md](../../docs/performance/2026-12-18-baseline.md).
The generator and measurement scripts use only the Python standard library and
the existing daemon/desktop binaries; no live personal history is read beyond
one byte/line count for the bracket check.
