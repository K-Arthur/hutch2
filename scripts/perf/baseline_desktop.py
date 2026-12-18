#!/usr/bin/env python3
"""Desktop first-frame clocks and request-census aggregation."""

from __future__ import annotations

import collections
import re
import time
from pathlib import Path

from perf_environment import median_p95
from perf_desktop import run_desktop


def normalize_path(path: str) -> str:
    """Replace run and approval ids in a request path for census grouping."""
    path = re.sub(r"/v1/runs/[^/?]+", "/v1/runs/{id}", path)
    return re.sub(r"/v1/approvals/[^/?]+", "/v1/approvals/{id}", path)


def census_summary(requests: list[dict]) -> dict:
    """Count requests by method/path and summarise their durations and statuses."""
    counts = collections.Counter(
        f"{item['method']} {normalize_path(item['path'])}" for item in requests
    )
    durations = [item["ms"] for item in requests if item.get("ms") is not None]
    statuses = collections.Counter(str(item.get("status")) for item in requests)
    return {
        "total_requests": len(requests),
        "by_request": dict(sorted(counts.items())),
        "statuses": dict(sorted(statuses.items())),
        "request_ms": median_p95(durations),
    }


def desktop_clocks(runs: list[dict]) -> dict:
    """Aggregate the per-launch clocks and request counts into stats."""
    keys = ("spawn_to_setup_ms", "spawn_to_first_frame_ms", "setup_to_first_frame_ms", "ipc_ms")
    clocks = {}
    for key in keys:
        values = [run[key] for run in runs if run.get(key) is not None]
        clocks[key] = median_p95(values)
    counts = [run["census"]["total_requests"] for run in runs]
    return {"clocks": clocks, "request_count": median_p95(counts)}


def measure_desktop(
    binary: Path, daemon, app_data: Path, token: str, args, log_dir: Path
) -> dict:
    """Run each desktop route for the configured number of warm launches."""
    output = {}
    routes = (("tasks", "#/activity?tab=tasks"), ("approvals", "#/approvals"))
    for route_name, route in routes:
        rows = _measure_route(binary, daemon, app_data, token, route_name, route, args, log_dir)
        output[route_name] = {"runs": rows, "summary": desktop_clocks(rows)}
    return output


def _measure_route(binary, daemon, app_data, token, route_name, route, args, log_dir) -> list:
    rows = []
    for index in range(args.warm_runs):
        time.sleep(args.spacing)
        log = log_dir / f"{route_name}-{index + 1}.log"
        row = run_desktop(binary, app_data, daemon.port, token, route, log)
        row["census"] = census_summary(row.pop("requests"))
        row["label"] = f"warm-{index + 1}"
        rows.append(row)
    return rows
