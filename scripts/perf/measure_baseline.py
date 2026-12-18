#!/usr/bin/env python3
"""Measure Hutch's performance baseline on synthetic fixture stores.

Records per-endpoint median/p95 and scaling slopes, daemon startup time, the
parked-approval soak, and desktop first-frame clocks with a request census.
Machine load is sampled before and after every phase and the run aborts when
the load or CPU-busy ceiling is exceeded, so polluted readings are not saved.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from baseline_desktop import measure_desktop  # noqa: E402
from baseline_endpoints import (  # noqa: E402
    measure_endpoints,
    scaling_shape,
    startup_baseline,
)
from baseline_fixture import now_iso, record_load, seed_fixture  # noqa: E402
from baseline_report import bracket_check, live_size, markdown  # noqa: E402
from baseline_soak import soak  # noqa: E402
from perf_daemon import Daemon  # noqa: E402
from perf_environment import ROOT, load_state  # noqa: E402

DEFAULT_SIZES = (1000, 2000, 4000)
DEFAULT_LIVE = Path.home() / ".local" / "share" / "hutch" / "transcript" / "events.jsonl"
PERF_DIR = ROOT / "docs" / "performance"
RESULTS = PERF_DIR / "2026-12-18-baseline.json"
REPORT = PERF_DIR / "2026-12-18-baseline.md"


def _parse_args():
    parser = argparse.ArgumentParser()
    parser.add_argument("--sizes", default=",".join(map(str, DEFAULT_SIZES)))
    parser.add_argument("--daemon", type=Path, default=ROOT / "target" / "release" / "hutch-daemon")
    parser.add_argument("--desktop", type=Path, default=ROOT / "target" / "release" / "hutch-desktop")
    parser.add_argument("--live-store", type=Path, default=DEFAULT_LIVE)
    parser.add_argument("--samples", type=int, default=9)
    parser.add_argument("--warmups", type=int, default=2)
    parser.add_argument("--startup-trials", type=int, default=3)
    parser.add_argument("--warm-runs", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=1.0)
    parser.add_argument("--soak-seconds", type=int, default=10)
    parser.add_argument("--soak-records", type=int, default=0)
    parser.add_argument("--max-load-per-cpu", type=float, default=2.0)
    parser.add_argument("--max-cpu-busy", type=float, default=0.75)
    parser.add_argument("--skip-desktop", action="store_true")
    parser.add_argument("--skip-soak", action="store_true")
    parser.add_argument("--out", type=Path, default=RESULTS)
    parser.add_argument("--report", type=Path, default=REPORT)
    return parser.parse_args()


def _check_binaries(args) -> None:
    missing = [] if args.daemon.exists() else [str(args.daemon)]
    if not args.skip_desktop and not args.desktop.exists():
        missing.append(str(args.desktop))
    if missing:
        raise SystemExit(f"missing binaries: {', '.join(missing)}; build them first")


def _result_skeleton(args, sizes) -> dict:
    return {
        "generated_at": now_iso(),
        "protocol": {
            "sizes": sizes,
            "samples": args.samples,
            "warmups": args.warmups,
            "startup_trials": args.startup_trials,
            "warm_runs": args.warm_runs,
            "soak_seconds": args.soak_seconds,
            "max_load_per_cpu": args.max_load_per_cpu,
            "max_cpu_busy": args.max_cpu_busy,
            "daemon": str(args.daemon),
            "desktop": str(args.desktop),
            "notes": "fresh loopback connection per request; warm repeats; p95 is nearest-rank; "
                     "desktop route clocks are spawn/setup/first_frame IPC plus a proxy request census.",
        },
        "host": {
            "cpu_count": os.cpu_count(),
            "load": load_state(),
            "kernel": os.uname().release,
        },
        "fixtures": [],
        "daemon_startup": {},
        "endpoints": {},
        "desktop": {},
        "load_samples": [],
    }


def _prepare_fixtures(root: Path, sizes: list[int], result: dict) -> dict:
    fixture_paths = {}
    for size in sizes:
        base = root / f"fixture-{size}"
        base.mkdir(parents=True)
        fixture = seed_fixture(base, size)
        result["fixtures"].append(fixture)
        fixture_paths[size] = base
    return fixture_paths


def _measure_size(size, base, args, token, load_samples, result, root) -> None:
    limits = (args.max_load_per_cpu, args.max_cpu_busy)
    record_load(load_samples, f"{size}:startup", *limits)
    result["daemon_startup"][str(size)] = startup_baseline(
        args.daemon, base, token, args.startup_trials
    )
    record_load(load_samples, f"{size}:endpoints", *limits)
    daemon = Daemon(args.daemon, base, token)
    try:
        runs = size // 20
        result["endpoints"][str(size)] = measure_endpoints(daemon.port, token, runs, args)
        if not args.skip_desktop:
            _measure_size_desktop(size, daemon, base, token, args, load_samples, result, root)
    finally:
        daemon.shutdown()
    record_load(load_samples, f"{size}:end", *limits)


def _measure_size_desktop(size, daemon, base, token, args, load_samples, result, root) -> None:
    limits = (args.max_load_per_cpu, args.max_cpu_busy)
    record_load(load_samples, f"{size}:desktop", *limits)
    log_dir = root / f"logs-{size}"
    log_dir.mkdir(parents=True, exist_ok=True)
    result["desktop"][str(size)] = measure_desktop(
        args.desktop, daemon, base, token, args, log_dir
    )
    record_load(load_samples, f"{size}:desktop-end", *limits)


def _transpose_endpoints(result: dict, sizes: list[int]) -> None:
    names = list(result["endpoints"][str(sizes[0])])
    result["endpoints"] = {
        name: {str(size): result["endpoints"][str(size)][name] for size in sizes}
        for name in names
    }


def _measure_all(args, sizes, root, result, load_samples) -> None:
    fixture_paths = _prepare_fixtures(root, sizes, result)
    result["live_transcript"] = live_size(args.live_store)
    result["bracket"] = bracket_check(result["live_transcript"], result["fixtures"])
    token = f"hutch-perf-{os.getpid()}-{int(time.time())}"
    for size in sizes:
        _measure_size(size, fixture_paths[size], args, token, load_samples, result, root)
    _transpose_endpoints(result, sizes)
    result["scaling"] = {
        name: scaling_shape(sizes, by_size)
        for name, by_size in result["endpoints"].items()
    }
    if not args.skip_soak:
        limits = (args.max_load_per_cpu, args.max_cpu_busy)
        record_load(load_samples, "soak:start", *limits)
        result["soak"] = soak(args.daemon, args.soak_records, token, args.soak_seconds, args)
        record_load(load_samples, "soak:end", *limits)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    args.report.write_text(markdown(result), encoding="utf-8")
    print(args.report)


def main() -> int:
    """Parse options, run all baseline phases and write JSON plus markdown."""
    args = _parse_args()
    sizes = [int(value) for value in args.sizes.split(",") if value]
    if args.soak_records == 0:
        args.soak_records = max(sizes)
    _check_binaries(args)
    result = _result_skeleton(args, sizes)
    root = Path(tempfile.mkdtemp(prefix="hutch-perf-baseline-"))
    try:
        _measure_all(args, sizes, root, result, result["load_samples"])
        return 0
    finally:
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
