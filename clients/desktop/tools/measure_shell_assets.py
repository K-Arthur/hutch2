#!/usr/bin/env python3
"""Measure the shell's loaded stylesheets, scripts and assets via resource timing."""

from __future__ import annotations

import argparse
import json
import os
import time
from pathlib import Path

from perf_shell_support import (
    DEFAULT_DAEMON,
    DEFAULT_DESKTOP,
    cleanup_dir,
    run_selftest,
    seed_fixture,
    start_daemon,
)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--desktop", type=Path, default=DEFAULT_DESKTOP)
    parser.add_argument("--daemon", type=Path, default=DEFAULT_DAEMON)
    parser.add_argument("--runs", type=int, default=2)
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()
    token = f"hutch-assets-{os.getpid()}-{int(time.time())}"
    app_data = seed_fixture(200, "hutch-assets-")
    daemon = start_daemon(args.daemon, app_data, token)
    runs = []
    try:
        for index in range(args.runs):
            report = run_selftest(
                args.desktop,
                app_data,
                "shell-assets",
                url=f"http://127.0.0.1:{daemon.port}",
                token=token,
                route="#/activity?tab=tasks",
                timeout=120,
            )
            details = report.get("details") or {}
            runs.append(
                {
                    "run": index + 1,
                    "passed": report.get("passed"),
                    "exit_code": report.get("exit_code"),
                    "resource_count": details.get("resource_count"),
                    "link_stylesheets": details.get("link_stylesheets"),
                    "script_elements": details.get("script_elements"),
                    "groups": details.get("groups"),
                    "navigation": details.get("navigation"),
                    "entries": details.get("entries"),
                }
            )
        result = {
            "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            "runs": runs,
        }
        if args.out:
            args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        summary = {
            "runs": [
                {
                    "run": item["run"],
                    "passed": item["passed"],
                    "resource_count": item["resource_count"],
                    "link_stylesheets": item["link_stylesheets"],
                    "groups": item["groups"],
                    "navigation": item["navigation"],
                }
                for item in runs
            ]
        }
        print(json.dumps(summary, indent=2))
        if any(item["passed"] is not True for item in runs):
            return 1
        return 0
    finally:
        daemon.shutdown()
        cleanup_dir(app_data.parent)


if __name__ == "__main__":
    raise SystemExit(main())
