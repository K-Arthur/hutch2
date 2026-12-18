#!/usr/bin/env python3
"""Live-size capture, bracket check and markdown report for the baseline."""

from __future__ import annotations

import json
import time
from pathlib import Path


def now_iso() -> str:
    """Return the current local ISO-like timestamp used in reports."""
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


def live_size(path: Path) -> dict:
    """Count the live transcript's records and byte size without parsing it."""
    if not path.exists():
        return {"available": False, "path": str(path)}
    records = 0
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            records += block.count(b"\n")
    return {
        "available": True,
        "records": records,
        "bytes": path.stat().st_size,
        "captured_at": now_iso(),
    }


def bracket_check(live: dict, fixtures: list[dict]) -> dict:
    """Check that the fixture record and byte ranges bracket the live store."""
    if not live.get("available"):
        return {"bracketed": False, "reason": "live transcript missing"}
    records = [item["records"] for item in fixtures]
    sizes = [item["bytes"] for item in fixtures]
    return {
        "bracketed": min(records) <= live["records"] <= max(records)
        and min(sizes) <= live["bytes"] <= max(sizes),
        "record_range": [min(records), max(records)],
        "byte_range": [min(sizes), max(sizes)],
    }


def _fixture_section(result: dict) -> list[str]:
    lines = [
        "# Hutch performance baseline, 2026-12-18", "",
        f"Generated {result['generated_at']}. Protocol: {result['protocol']['notes']}", "",
        "## Fixtures and live reference", "",
        "| Fixture | Records | Bytes | Runs | sha256 |", "|---:|---:|---:|---:|---|",
    ]
    for item in result["fixtures"]:
        lines.append(
            f"| {item['records']} | {item['records']} | {item['bytes']} | {item['runs']} | "
            f"`{item['sha256'][:16]}…` |"
        )
    live = result["live_transcript"]
    if live.get("available"):
        bracket = result["bracket"]
        lines += [
            "",
            f"Live transcript: {live['records']} records, {live['bytes']} bytes. "
            f"Fixture range brackets it: {bracket['bracketed']} "
            f"(records {bracket.get('record_range')}, bytes {bracket.get('byte_range')}).",
        ]
    return lines


def _startup_section(result: dict) -> list[str]:
    lines = ["", "## Daemon startup", "", "| Records | Median ms | p95 ms |", "|---:|---:|---:|"]
    for size, item in result["daemon_startup"].items():
        stats = item["stats"]
        lines.append(f"| {size} | {stats['median']} | {stats['p95']} |")
    return lines


def _endpoint_section(result: dict) -> list[str]:
    lines = [
        "", "## Endpoint latency", "",
        "| Endpoint | Records | Median ms | p95 ms | Scaling slope | Shape |",
        "|---|---:|---:|---:|---:|---|",
    ]
    for name, by_size in result["endpoints"].items():
        shape = result["scaling"][name]
        for size in result["protocol"]["sizes"]:
            stats = by_size[str(size)]["stats"]
            lines.append(
                f"| `{name}` | {size} | {stats['median']} | {stats['p95']} | "
                f"{shape['log_log_slope']} | {shape['shape']} |"
            )
    return lines


def _desktop_section(result: dict) -> list[str]:
    lines = [
        "", "## Desktop first frame and request census", "",
        "| Size | Route | Clock | Median ms | p95 ms | Requests median |",
        "|---:|---|---|---:|---:|---:|",
    ]
    for size, routes in result["desktop"].items():
        for route, item in routes.items():
            summary = item["summary"]
            for clock, stats in summary["clocks"].items():
                lines.append(
                    f"| {size} | {route} | {clock} | {stats['median']} | {stats['p95']} | "
                    f"{summary['request_count']['median']} |"
                )
            lines.extend(_census_rows(size, route, item["runs"]))
    return lines


def _census_rows(size: str, route: str, runs: list[dict]) -> list[str]:
    return [
        f"| {size} | {route} | census {run['label']} | "
        f"{run['census']['total_requests']} | {run['census']['request_ms']['p95']} | "
        f"`{json.dumps(run['census']['by_request'], sort_keys=True)}` |"
        for run in runs
    ]


def _load_section(result: dict) -> list[str]:
    lines = [
        "", "## Machine load during measurement", "",
        "| Phase | load1 | load/CPU | CPU busy |", "|---|---:|---:|---:|",
    ]
    for sample in result["load_samples"]:
        lines.append(
            f"| {sample['phase']} | {sample['load1']} | {sample['load_per_cpu']} | "
            f"{sample['cpu_busy_fraction']} |"
        )
    return lines


def markdown(result: dict) -> str:
    """Render the full baseline result dictionary as markdown."""
    lines = []
    lines += _fixture_section(result)
    lines += _startup_section(result)
    lines += _endpoint_section(result)
    lines += ["", "## Parked-approval soak", ""]
    lines.append(json.dumps(result.get("soak", {"skipped": True}), indent=2))
    lines += _desktop_section(result)
    lines += _load_section(result)
    return "\n".join(lines) + "\n"
