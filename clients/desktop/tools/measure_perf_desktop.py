#!/usr/bin/env python3
"""Desktop request census, first frames and idle-traffic trace at fixture sizes.

Reuses the PERF-BASELINE fixture, daemon runner, request proxy and census
normalisation from scripts/perf. Measures the Tasks, Activity, main chat and
Approvals routes at each fixture size, plus an idle window on the backlog
fixture that appends one run.ended record to prove the sidebar refresh path.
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

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "clients" / "desktop"
sys.path.insert(0, str(ROOT / "scripts" / "perf"))

import fixture_store  # noqa: E402
from baseline_desktop import census_summary, desktop_clocks  # noqa: E402
from baseline_fixture import now_iso, policy_file  # noqa: E402
from perf_daemon import Daemon  # noqa: E402
from perf_desktop import parse_first_frame_log, run_desktop  # noqa: E402
from perf_environment import median_p95  # noqa: E402
from perf_proxy import RequestProxy  # noqa: E402

DEFAULT_DAEMON = Path("/home/karthur/CodingProjects/hutch/target/release/hutch-daemon")
DEFAULT_DESKTOP = Path("/home/karthur/CodingProjects/hutch/target/release/hutch-desktop")
DEFAULT_OUT = DESKTOP / "PERF-DESKTOP-RESULTS.json"
DEFAULT_REPORT = DESKTOP / "PERF-DESKTOP-RESULTS.md"
ROUTES = (
    ("tasks", "#/activity?tab=tasks"),
    ("activity", "#/activity"),
    ("chat", "#/chat/main"),
    ("approvals", "#/approvals"),
)
BUDGET_MS = 1000.0
STAGE_RE = re.compile(r"^\d+ stage name=([a-z-]+) at=(\d+) received=(\d+)$")
STAGE_CLOCKS = ("skeleton_ms", "boot_ms", "skeleton_to_boot_ms", "boot_to_screen_ms")


def _add_stage_clocks(row: dict, log: Path) -> None:
    ats = {}
    if log.exists():
        for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
            match = STAGE_RE.match(line)
            if match:
                ats[match.group(1)] = int(match.group(2))
    skeleton, boot, frame = ats.get("skeleton"), ats.get("boot"), row.get("at")
    if skeleton is not None:
        row["skeleton_ms"] = skeleton - row["spawn"]
    if boot is not None:
        row["boot_ms"] = boot - row["spawn"]
    if skeleton is not None and boot is not None:
        row["skeleton_to_boot_ms"] = boot - skeleton
    if boot is not None and frame is not None:
        row["boot_to_screen_ms"] = frame - boot


def _prepare_fixture(base: Path, records: int) -> None:
    base.mkdir(parents=True, exist_ok=True)
    fixture_store.write_store(records, base)
    policy_file(base)


def _measure_routes(binary: Path, daemon: Daemon, base: Path, token: str, args, log_dir: Path) -> dict:
    for index in range(args.warmups):
        time.sleep(args.spacing)
        warm_log = log_dir / f"warmup-{index + 1}.log"
        run_desktop(binary, base, daemon.port, token, ROUTES[0][1], warm_log)
    out = {}
    for name, route in ROUTES:
        rows = []
        for index in range(args.warm_runs):
            time.sleep(args.spacing)
            log = log_dir / f"{name}-{index + 1}.log"
            row = run_desktop(binary, base, daemon.port, token, route, log)
            _add_stage_clocks(row, log)
            row["census"] = census_summary(row.pop("requests"))
            row["label"] = f"warm-{index + 1}"
            rows.append(row)
        summary = desktop_clocks(rows)
        for key in STAGE_CLOCKS:
            summary["clocks"][key] = median_p95([r[key] for r in rows if r.get(key) is not None])
        out[name] = {"runs": rows, "summary": summary}
    return out


def measure_census(args) -> dict:
    sizes = [int(value) for value in args.sizes.split(",") if value]
    root = Path(tempfile.mkdtemp(prefix="hutch-perf-desktop-"))
    token = f"hutch-desktop-perf-{os.getpid()}-{int(time.time())}"
    result = {
        "sizes": {},
        "budget_ms": BUDGET_MS,
        "warmups": args.warmups,
        "warm_runs": args.warm_runs,
    }
    try:
        for size in sizes:
            base = root / f"fixture-{size}"
            _prepare_fixture(base, size)
            log_dir = root / f"logs-{size}"
            log_dir.mkdir()
            daemon = Daemon(args.daemon, base, token)
            try:
                result["sizes"][str(size)] = _measure_routes(
                    args.desktop, daemon, base, token, args, log_dir
                )
            finally:
                daemon.shutdown()
        return result
    finally:
        shutil.rmtree(root, ignore_errors=True)


def _ended_record(lines: list[str]) -> tuple[str, dict]:
    records = [json.loads(line) for line in lines]
    run_ids = [record.get("run_id") for record in records if record.get("run_id")]
    if not run_ids:
        raise RuntimeError("fixture has no run to end")
    last_run = run_ids[-1]
    max_seq = max(
        (record.get("run_seq", 0) for record in records
         if record.get("run_id") == last_run and isinstance(record.get("run_seq"), int)),
        default=0,
    )
    ts = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    store_seq = len(lines) + 1
    record = {
        "schema_version": "1.2.0",
        "store_seq": store_seq,
        "event_id": f"evt-{store_seq:06d}",
        "run_id": last_run,
        "run_seq": max_seq + 1,
        "session_id": f"session-{last_run}",
        "type": "run.ended",
        "occurred_at": ts,
        "recorded_at": ts,
        "source": {"kind": "hutch", "ref": "perf-fixture", "seq": None, "direction": None},
        "payload": {
            "stop_reason": "end_turn",
            "content": f"Idle trace ended {last_run}.",
            "chunk_count": 1,
            "content_matches": True,
            "ended_at": ts,
            "cost_summary": {
                "run_total_usd": 0.009,
                "priced_tokens": 340,
                "unpriced_tokens": 0,
                "pricing_available": True,
            },
            "terminal": True,
        },
    }
    return last_run, record


def _append_run_ended(app_data: Path) -> tuple[str, float]:
    path = app_data / "transcript" / "events.jsonl"
    lines = path.read_text(encoding="utf-8").splitlines()
    run_id, record = _ended_record(lines)
    with path.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps(record, separators=(",", ":")) + "\n")
    return run_id, time.time() * 1000.0


def _idle_env(app_data: Path, proxy_port: int, token: str, route: str, log: Path) -> dict:
    env = os.environ.copy()
    env["HUTCH_SHELL_LOG"] = str(log)
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{proxy_port}"
    env["HUTCH_CHANNEL_TOKEN"] = token
    env["HUTCH_INITIAL_ROUTE"] = route
    env.pop("HUTCH_SHELL_EXIT_AFTER_FRAME_MS", None)
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    return env


def _wait_first_frame(process: subprocess.Popen, log: Path, timeout: float = 40.0) -> dict:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        parsed = parse_first_frame_log(log)
        if parsed["received"] is not None:
            return parsed
        if process.poll() is not None:
            raise RuntimeError(f"desktop exited before first frame: {log}")
        time.sleep(0.05)
    raise RuntimeError(f"desktop did not paint first frame: {log}")


def _wait_presence(process: subprocess.Popen, log: Path, run_id: str, after_ms: float, timeout: float = 5.0):
    deadline = time.monotonic() + timeout
    needle = f"latest={run_id}:completed"
    while time.monotonic() < deadline:
        if log.exists():
            for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
                if needle not in line:
                    continue
                stamp = int(line.split(" ", 1)[0])
                if stamp >= after_ms:
                    return stamp
        if process.poll() is not None:
            break
        time.sleep(0.05)
    raise RuntimeError(f"presence did not report {run_id}:completed after state change")


def measure_idle(args) -> dict:
    root = Path(tempfile.mkdtemp(prefix="hutch-perf-idle-"))
    token = f"hutch-idle-{os.getpid()}-{int(time.time())}"
    base = root / f"fixture-{args.idle_records}"
    _prepare_fixture(base, args.idle_records)
    daemon = Daemon(args.daemon, base, token)
    proxy = RequestProxy(daemon.port)
    log = root / "idle.log"
    process = None
    try:
        env = _idle_env(base, proxy.port, token, "#/activity?tab=tasks", log)
        process = subprocess.Popen(
            [str(args.desktop)], cwd=ROOT, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        parsed = _wait_first_frame(process, log)
        settle_end = parsed["received"] + args.settle_seconds * 1000.0
        time.sleep(max(0.0, (settle_end - time.time() * 1000.0) / 1000.0))
        idle_start = time.time() * 1000.0
        change_at = idle_start + args.change_after * 1000.0
        time.sleep(max(0.0, (change_at - time.time() * 1000.0) / 1000.0))
        run_id, changed_ms = _append_run_ended(base)
        presence_ms = _wait_presence(process, log, run_id, changed_ms)
        idle_end = idle_start + args.idle_seconds * 1000.0
        time.sleep(max(0.0, (idle_end - time.time() * 1000.0) / 1000.0))
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        requests = proxy.stop()
        window = [
            item for item in requests
            if idle_start <= item["arrival_ms"] <= time.time() * 1000.0
        ]
        census = census_summary(window)
        result = {
            "records": args.idle_records,
            "seconds": args.idle_seconds,
            "settle_seconds": args.settle_seconds,
            "total_requests": census["total_requests"],
            "by_request": census["by_request"],
            "request_ms": census["request_ms"],
            "state_change": {
                "run_id": run_id,
                "changed_at_ms": round(changed_ms, 3),
                "presence_updated_after_ms": round(presence_ms - changed_ms, 3),
                "latest_state": f"{run_id}:completed",
            },
            "state_change_log": [
                line for line in log.read_text(encoding="utf-8", errors="replace").splitlines()
                if "presence change" in line and run_id in line
            ],
        }
        if census["total_requests"] > args.max_idle_requests:
            raise RuntimeError(
                f"idle window made {census['total_requests']} requests: {census['by_request']}"
            )
        if presence_ms - changed_ms > args.max_presence_ms:
            raise RuntimeError(
                f"presence updated {round(presence_ms - changed_ms, 1)} ms after the state change"
            )
        return result
    finally:
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        proxy.stop()
        daemon.shutdown()
        shutil.rmtree(root, ignore_errors=True)


def _census_markdown(census: dict) -> list[str]:
    lines = [
        "", "## Per-screen request census and first frame", "",
        "| Size | Route | Clock | Median ms | p95 ms | Requests median |",
        "|---:|---|---|---:|---:|---:|",
    ]
    for size, routes in census.get("sizes", {}).items():
        for route, item in routes.items():
            summary = item["summary"]
            for clock, stats in summary["clocks"].items():
                lines.append(
                    f"| {size} | {route} | {clock} | {stats['median']} | {stats['p95']} | "
                    f"{summary['request_count']['median']} |"
                )
            for run in item["runs"]:
                lines.append(
                    f"| {size} | {route} | census {run['label']} | "
                    f"{run['census']['total_requests']} | {run['census']['request_ms']['p95']} | "
                    f"`{json.dumps(run['census']['by_request'], sort_keys=True)}` |"
                )
    lines += ["", "## First-frame budget", ""]
    for size, routes in census.get("sizes", {}).items():
        for route, item in routes.items():
            stats = item["summary"]["clocks"].get("spawn_to_first_frame_ms", {})
            median = stats.get("median")
            p95 = stats.get("p95")
            passed = median is not None and p95 is not None and p95 < census["budget_ms"]
            lines.append(
                f"- {size} {route}: median {median} ms, p95 {p95} ms, "
                f"budget {census['budget_ms']:.0f} ms: {'pass' if passed else 'over'}"
            )
    return lines


def _idle_markdown(idle: dict) -> list[str]:
    change = idle["state_change"]
    lines = [
        "", "## Idle request volume on the backlog fixture", "",
        f"- Fixture records: {idle['records']}; idle window: {idle['seconds']} s",
        f"- Requests during the window: {idle['total_requests']}",
        f"- Presence refresh after the appended run.ended: "
        f"{change['presence_updated_after_ms']} ms (`{change['latest_state']}`)",
        "", "| Path | Requests |", "|---|---:|",
    ]
    for path, count in idle["by_request"].items():
        lines.append(f"| `{path}` | {count} |")
    return lines


def write_report(result: dict, out: Path, report: Path) -> None:
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    lines = [
        "# Hutch desktop performance results, 2026-12-18", "",
        f"Generated {result.get('generated_at', now_iso())}. "
        "Protocol: PERF-BASELINE fixture stores, one unrecorded warmup launch per size, "
        "fresh desktop launch per warm sample, request proxy census by normalised path; "
        "idle window after the first frame settles.",
    ]
    if "census" in result:
        lines += _census_markdown(result["census"])
    if "idle" in result:
        lines += _idle_markdown(result["idle"])
    report.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=("census", "idle", "all"), default="all")
    parser.add_argument("--daemon", type=Path, default=DEFAULT_DAEMON)
    parser.add_argument("--desktop", type=Path, default=DEFAULT_DESKTOP)
    parser.add_argument("--sizes", default="1000,2000,4000")
    parser.add_argument("--warmups", type=int, default=1)
    parser.add_argument("--warm-runs", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=1.0)
    parser.add_argument("--idle-records", type=int, default=4000)
    parser.add_argument("--idle-seconds", type=float, default=300.0)
    parser.add_argument("--settle-seconds", type=float, default=2.0)
    parser.add_argument("--change-after", type=float, default=30.0)
    parser.add_argument("--max-idle-requests", type=int, default=20)
    parser.add_argument("--max-presence-ms", type=float, default=3000.0)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--report", type=Path, default=DEFAULT_REPORT)
    args = parser.parse_args()
    missing = [str(path) for path in (args.daemon, args.desktop) if not path.exists()]
    if missing:
        raise SystemExit(f"missing binaries: {', '.join(missing)}; build them first")
    result = {}
    if args.out.exists():
        result = json.loads(args.out.read_text(encoding="utf-8"))
    result["generated_at"] = now_iso()
    if args.mode in ("census", "all"):
        result["census"] = measure_census(args)
    if args.mode in ("idle", "all"):
        result["idle"] = measure_idle(args)
    write_report(result, args.out, args.report)
    print(args.report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
