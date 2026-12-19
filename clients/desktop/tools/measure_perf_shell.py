#!/usr/bin/env python3
"""Measure shell boot stages, first screen and onboarding catalog cache.

Reads stage lines from the frame log: setup, skeleton paint, boot data ready and
the existing first_frame screen mark, so boot and screen costs are reported
separately. Onboarding cold/warm launches record the provider catalog source
(spawn vs disk cache).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from perf_shell_support import (
    DEFAULT_DAEMON,
    DEFAULT_DESKTOP,
    ROOT,
    cleanup_dir,
    seed_fixture,
    start_daemon,
)

STAGE_RE = re.compile(r"^(\d+) stage name=([a-z-]+) at=(\d+) received=(\d+)$")
FRAME_RE = re.compile(r"^(\d+) first_frame at=(\d+) received=(\d+)$")
SETUP_RE = re.compile(r"^(\d+) app: setup$")
CATALOG_RE = re.compile(
    r"^(\d+) provider_catalog source=([a-z]+)(?: ms=([0-9.]+))?(?: (.*))?$"
)
ROUTES = (
    ("tasks", "#/activity?tab=tasks"),
    ("activity", "#/activity"),
    ("chat", "#/chat/main"),
    ("approvals", "#/approvals"),
)


def parse_log(path: Path) -> dict:
    setup = None
    stages: dict[str, dict] = {}
    first_frame = None
    catalog: list[dict] = []
    if path.exists():
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            match = SETUP_RE.match(line)
            if match:
                setup = int(match.group(1))
            match = STAGE_RE.match(line)
            if match:
                stages[match.group(2)] = {
                    "at": int(match.group(3)),
                    "received": int(match.group(4)),
                }
            match = FRAME_RE.match(line)
            if match:
                first_frame = {
                    "at": int(match.group(2)),
                    "received": int(match.group(3)),
                }
            match = CATALOG_RE.match(line)
            if match:
                catalog.append(
                    {
                        "received": int(match.group(1)),
                        "source": match.group(2),
                        "ms": float(match.group(3)) if match.group(3) else None,
                        "note": match.group(4),
                    }
                )
    return {
        "setup": setup,
        "stages": stages,
        "first_frame": first_frame,
        "catalog": catalog,
    }


def launch(
    binary: Path,
    app_data: Path,
    route: str,
    log: Path,
    daemon_port: int | None = None,
    token: str | None = None,
) -> dict:
    if log.exists():
        log.unlink()
    env = os.environ.copy()
    env["HUTCH_SHELL_LOG"] = str(log)
    env["HUTCH_SHELL_EXIT_AFTER_FRAME_MS"] = "300"
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_INITIAL_ROUTE"] = route
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    if daemon_port is not None:
        env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{daemon_port}"
        env["HUTCH_CHANNEL_TOKEN"] = token or ""
    else:
        env["HUTCH_NO_DAEMON_SPAWN"] = "1"
        env.pop("HUTCH_DAEMON_URL", None)
        env.pop("HUTCH_CHANNEL_TOKEN", None)
    spawn = int(time.time() * 1000)
    process = subprocess.Popen(
        [str(binary)],
        cwd=ROOT,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        process.wait(timeout=120)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
        raise RuntimeError(f"shell did not exit after first frame; see {log}")
    parsed = parse_log(log)
    if not parsed["first_frame"]:
        raise RuntimeError(f"no first_frame line in {log}")
    skeleton = parsed["stages"].get("skeleton")
    boot = parsed["stages"].get("boot")
    frame = parsed["first_frame"]
    setup = parsed["setup"]
    row = {
        "spawn": spawn,
        "setup_ms": setup - spawn if setup else None,
        "skeleton_ms": skeleton["at"] - spawn if skeleton else None,
        "boot_ms": boot["at"] - spawn if boot else None,
        "screen_ms": frame["at"] - spawn,
        "first_frame_received_ms": frame["received"] - spawn,
        "screen_ipc_ms": frame["received"] - frame["at"],
        "catalog": parsed["catalog"],
    }
    if skeleton and boot:
        row["skeleton_to_boot_ms"] = boot["at"] - skeleton["at"]
        row["boot_to_screen_ms"] = frame["at"] - boot["at"]
    if setup and skeleton:
        row["setup_to_skeleton_ms"] = skeleton["at"] - setup
    return row


def stats(values: list[float]) -> dict:
    if not values:
        return {"median": None, "min": None, "max": None, "n": 0}
    ordered = sorted(values)
    return {
        "median": round(ordered[len(ordered) // 2], 3),
        "min": round(ordered[0], 3),
        "max": round(ordered[-1], 3),
        "n": len(ordered),
    }


def summarise(rows: list[dict]) -> dict:
    clocks = {}
    for key in (
        "setup_ms",
        "skeleton_ms",
        "boot_ms",
        "screen_ms",
        "first_frame_received_ms",
        "skeleton_to_boot_ms",
        "boot_to_screen_ms",
    ):
        values = [row[key] for row in rows if row.get(key) is not None]
        clocks[key] = stats(values)
    return {"clocks": clocks, "runs": rows}


def measure_stages(args) -> dict:
    sizes = [int(value) for value in args.sizes.split(",") if value]
    result: dict = {"sizes": {}}
    for size in sizes:
        app_data = seed_fixture(size, "hutch-shell-stages-")
        token = f"hutch-shell-stage-{os.getpid()}-{int(time.time())}-{size}"
        daemon = start_daemon(args.daemon, app_data, token)
        log_dir = app_data.parent / "logs"
        log_dir.mkdir()
        try:
            size_out = {}
            for route_name, route in ROUTES:
                if args.routes and route_name not in args.routes.split(","):
                    continue
                for warm in range(args.warmups):
                    launch(args.desktop, app_data, route, log_dir / f"warm-{route_name}-{warm}.log", daemon.port, token)
                rows = []
                for index in range(args.warm_runs):
                    time.sleep(args.spacing)
                    log = log_dir / f"{route_name}-{index + 1}.log"
                    rows.append(launch(args.desktop, app_data, route, log, daemon.port, token))
                size_out[route_name] = summarise(rows)
            result["sizes"][str(size)] = size_out
        finally:
            daemon.shutdown()
            cleanup_dir(app_data.parent)
    return result


def measure_onboarding(args) -> dict:
    app_data = seed_fixture(200, "hutch-shell-onboarding-")
    log_dir = app_data.parent / "logs"
    log_dir.mkdir()
    try:
        cold = launch(args.desktop, app_data, "#/onboarding", log_dir / "cold.log")
        warm = []
        for index in range(args.warm_runs):
            time.sleep(args.spacing)
            warm.append(launch(args.desktop, app_data, "#/onboarding", log_dir / f"warm-{index + 1}.log"))
        cold_sources = [item["source"] for item in cold["catalog"]]
        warm_sources = [item["source"] for row in warm for item in row["catalog"]]
        cold_spawn_ms = [item["ms"] for item in cold["catalog"] if item["source"] == "spawn"]
        payload = {
            "cold": summarise([cold]),
            "warm": summarise(warm),
            "catalog": {
                "cold_sources": cold_sources,
                "warm_sources": warm_sources,
                "cold_spawn_ms": cold_spawn_ms,
                "warm_spawned": any(source == "spawn" for source in warm_sources),
                "cold_spawned": any(source == "spawn" for source in cold_sources),
            },
        }
        return payload
    finally:
        cleanup_dir(app_data.parent)


def markdown(result: dict) -> str:
    lines = ["# Desktop shell stage results", ""]
    if "stages" in result:
        lines += [
            "## Stage clocks on PERF-BASELINE fixtures (ms from process spawn)",
            "",
            "| Size | Route | Samples | Setup | Skeleton | Boot | Screen | Skeleton→boot | Boot→screen |",
            "|---:|---|---:|---:|---:|---:|---:|---:|---:|",
        ]
        for size, routes in result["stages"]["sizes"].items():
            for route, item in routes.items():
                c = item["clocks"]
                lines.append(
                    f"| {size} | {route} | {c['screen_ms']['n']} | "
                    f"{c['setup_ms']['median']} | {c['skeleton_ms']['median']} | "
                    f"{c['boot_ms']['median']} | {c['screen_ms']['median']} | "
                    f"{c['skeleton_to_boot_ms']['median']} | {c['boot_to_screen_ms']['median']} |"
                )
    if "onboarding" in result:
        onboarding = result["onboarding"]
        cold = onboarding["cold"]["clocks"]
        warm = onboarding["warm"]["clocks"]
        catalog = onboarding["catalog"]
        lines += [
            "",
            "## Onboarding cold and warm opens",
            "",
            "| Open | Skeleton | Boot | Screen | Catalog source | Catalog spawn ms |",
            "|---|---:|---:|---:|---|---:|",
            f"| cold | {cold['skeleton_ms']['median']} | {cold['boot_ms']['median']} | "
            f"{cold['screen_ms']['median']} | {', '.join(catalog['cold_sources']) or 'none'} | "
            f"{', '.join('%.1f' % v for v in catalog['cold_spawn_ms']) or 'none'} |",
            f"| warm median | {warm['skeleton_ms']['median']} | {warm['boot_ms']['median']} | "
            f"{warm['screen_ms']['median']} | {', '.join(sorted(set(catalog['warm_sources']))) or 'none'} | 0 |",
        ]
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=("stages", "onboarding", "all"), default="all")
    parser.add_argument("--desktop", type=Path, default=DEFAULT_DESKTOP)
    parser.add_argument("--daemon", type=Path, default=DEFAULT_DAEMON)
    parser.add_argument("--sizes", default="1000")
    parser.add_argument("--routes", default="")
    parser.add_argument("--warmups", type=int, default=1)
    parser.add_argument("--warm-runs", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=0.5)
    parser.add_argument("--out", type=Path, default=None)
    parser.add_argument("--report", type=Path, default=None)
    args = parser.parse_args()
    for path in (args.desktop, args.daemon):
        if not path.exists():
            raise SystemExit(f"missing binary: {path}")
    result: dict = {"generated_at": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
    if args.mode in ("stages", "all"):
        result["stages"] = measure_stages(args)
    if args.mode in ("onboarding", "all"):
        result["onboarding"] = measure_onboarding(args)
    if args.out:
        args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    report = markdown(result)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    print(report)
    warm_spawned = result.get("onboarding", {}).get("catalog", {}).get("warm_spawned", False)
    if warm_spawned:
        print("onboarding warm open spawned the catalog CLI", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
