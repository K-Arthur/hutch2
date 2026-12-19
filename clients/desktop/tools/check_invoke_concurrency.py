#!/usr/bin/env python3
"""Trace a cheap Tauri invoke while a delayed heavy invoke is in flight."""

from __future__ import annotations

import argparse
import json
import os
import time
from pathlib import Path

from perf_shell_support import (
    DEFAULT_DAEMON,
    DEFAULT_DESKTOP,
    RouteProxy,
    cleanup_dir,
    run_selftest,
    seed_fixture,
    start_daemon,
)

HEAVY_PATH = "/v1/runs?limit=50"


def delay_rule(delay_ms: float):
    def rule(method: str, path: str) -> float:
        if method == "GET" and path == HEAVY_PATH:
            return delay_ms / 1000.0
        return 0.0

    return rule


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--desktop", type=Path, default=DEFAULT_DESKTOP)
    parser.add_argument("--daemon", type=Path, default=DEFAULT_DAEMON)
    parser.add_argument("--delay-ms", type=float, default=1200.0)
    parser.add_argument("--record-only", action="store_true")
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()
    for path in (args.desktop, args.daemon):
        if not path.exists():
            raise SystemExit(f"missing binary: {path}")
    token = f"hutch-invoke-{os.getpid()}-{int(time.time())}"
    app_data = seed_fixture(200, "hutch-invoke-")
    daemon = start_daemon(args.daemon, app_data, token)
    proxy = RouteProxy(daemon.port, delay_rule(args.delay_ms))
    try:
        report = run_selftest(
            args.desktop,
            app_data,
            "invoke-concurrency",
            url=proxy.url,
            token=token,
            route="#/activity?tab=tasks",
            timeout=120,
        )
        requests = proxy.stop()
        heavy = [item for item in requests if item["method"] == "GET" and item["path"] == HEAVY_PATH]
        result = {
            "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            "delay_ms": args.delay_ms,
            "report": report,
            "heavy_requests": heavy,
            "requests_during_trace": [
                {
                    "method": item["method"],
                    "path": item["path"],
                    "arrival_ms": item["arrival_ms"],
                    "delay_ms": item.get("delay_ms", 0.0),
                    "headers_ms": item.get("headers_ms"),
                    "status": item.get("status"),
                }
                for item in requests
            ],
        }
        details = report.get("details") or {}
        result["trace"] = details
        if args.out:
            args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(result, indent=2))
        if not args.record_only and report.get("passed") is not True:
            return 1
        return 0
    finally:
        try:
            proxy.stop()
        finally:
            daemon.shutdown()
            cleanup_dir(app_data.parent)


if __name__ == "__main__":
    raise SystemExit(main())
