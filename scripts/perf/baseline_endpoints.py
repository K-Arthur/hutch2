#!/usr/bin/env python3
"""Endpoint, scaling and daemon-startup measurements for the baseline."""

from __future__ import annotations

import math
from pathlib import Path

from baseline_fixture import call
from perf_daemon import Daemon
from perf_environment import median_p95, sse_first_event


def endpoint_specs(runs: int) -> list[tuple[str, str, str]]:
    """Return endpoint names, paths and transport kinds for a fixture size."""
    completed = f"run-{runs - 2:05d}"
    pending_approval = f"approval-run-{runs - 1:05d}"
    return [
        ("GET /v1/runs?limit=50", "/v1/runs?limit=50", "http"),
        ("GET /v1/runs/{id}", f"/v1/runs/{completed}", "http"),
        ("GET /v1/runs/{id}/detail", f"/v1/runs/{completed}/detail", "http"),
        ("GET /v1/runs/{id}/transcript", f"/v1/runs/{completed}/transcript?after=0", "http"),
        ("GET /v1/approvals", "/v1/approvals", "http"),
        ("GET /v1/approvals/{id}", f"/v1/approvals/{pending_approval}", "http"),
        ("GET /v1/spend", "/v1/spend", "http"),
        ("GET /v1/runs/{id}/events (first event)", f"/v1/runs/{completed}/events?after=0", "sse"),
    ]


def _sample(port: int, token: str, path: str, kind: str) -> float:
    if kind == "sse":
        return sse_first_event(port, token, path)
    elapsed, _ = call(port, token, "GET", path)
    return elapsed


def measure_endpoints(port: int, token: str, runs: int, args) -> dict:
    """Warm up and sample every endpoint on a running daemon."""
    results = {}
    for name, path, kind in endpoint_specs(runs):
        for _ in range(args.warmups):
            _sample(port, token, path, kind)
        samples = [_sample(port, token, path, kind) for _ in range(args.samples)]
        results[name] = {
            "stats": median_p95(samples),
            "samples_ms": [round(value, 3) for value in samples],
        }
    return results


def startup_baseline(binary: Path, app_data: Path, token: str, trials: int) -> dict:
    """Start and stop the daemon repeatedly and record listen-ready time."""
    samples = []
    for _ in range(trials):
        daemon = Daemon(binary, app_data, token)
        samples.append(daemon.startup_ms)
        daemon.shutdown()
    return {"stats": median_p95(samples), "samples_ms": [round(value, 3) for value in samples]}


def scaling_shape(sizes: list[int], by_size: dict) -> dict:
    """Fit a log-log slope of median latency against fixture record count."""
    xs = [math.log(size) for size in sizes]
    ys = [math.log(max(by_size[str(size)]["stats"]["median"], 0.001)) for size in sizes]
    x_mean = sum(xs) / len(xs)
    y_mean = sum(ys) / len(ys)
    denom = sum((x - x_mean) ** 2 for x in xs)
    slope = 0.0 if denom == 0 else sum(
        (x - x_mean) * (y - y_mean) for x, y in zip(xs, ys)
    ) / denom
    return {"log_log_slope": round(slope, 3), "shape": _shape(slope)}


def _shape(slope: float) -> str:
    if slope < 0.5:
        return "sublinear"
    if slope <= 1.25:
        return "linear"
    if slope <= 1.75:
        return "superlinear"
    return "quadratic or worse"
