#!/usr/bin/env python3
"""Measure ZeroClaw ACP cold start and idle resident memory.

The daemon entry is `zeroclaw acp` with ZEROCLAW_CONFIG_DIR pointing at a
scratch copy of the live config. Readiness is the JSON-RPC `initialize`
response with id 1; no provider call is made. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import select
import shutil
import subprocess
import sys
import time
from pathlib import Path

DEFAULT_BINARY = Path.home() / ".cargo/bin/zeroclaw"
DEFAULT_LIVE_CONFIG = Path.home() / ".zeroclaw/config.toml"
EXPECTED_VERSION = "zeroclaw 0.9.0 (6c78ba5)"
KEY_ENV = "ZEROCLAW_providers__models__openrouter__default__api_key"
INITIALIZE = {
    "jsonrpc": "2.0",
    "id": 1,
    "method": "initialize",
    "params": {"protocolVersion": 1, "clientCapabilities": {}},
}


def zeroclaw_pids() -> list[int]:
    pids: list[int] = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            comm = (entry / "comm").read_text().strip()
        except OSError:
            continue
        if comm == "zeroclaw":
            pids.append(int(entry.name))
    return sorted(pids)


def child_pids(pid: int) -> list[int]:
    found: list[int] = []
    for task in Path(f"/proc/{pid}/task").glob("*"):
        try:
            found.extend(int(part) for part in (task / "children").read_text().split())
        except OSError:
            continue
    return found


def process_tree(pid: int) -> list[int]:
    seen: list[int] = []
    stack = [pid]
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.append(current)
        stack.extend(child_pids(current))
    return seen


def memory_sample(pid: int) -> dict:
    total_rss = 0
    total_pss = 0
    processes = []
    for current in process_tree(pid):
        try:
            status = Path(f"/proc/{current}/status").read_text()
        except OSError:
            continue
        fields = {}
        for line in status.splitlines():
            if ":" in line:
                name, value = line.split(":", 1)
                fields[name] = value.strip()
        rss_kb = int(fields.get("VmRSS", "0 kB").split()[0])
        total_rss += rss_kb
        pss_kb = 0
        try:
            for line in Path(f"/proc/{current}/smaps_rollup").read_text().splitlines():
                if line.startswith("Pss:"):
                    pss_kb = int(line.split()[1])
                    break
        except OSError:
            pass
        total_pss += pss_kb
        processes.append(
            {
                "pid": current,
                "name": fields.get("Name", "?"),
                "rss_kb": rss_kb,
                "pss_kb": pss_kb,
                "threads": int(fields.get("Threads", "0")),
            }
        )
    return {
        "rss_kb": total_rss,
        "pss_kb": total_pss,
        "process_count": len(processes),
        "processes": processes,
    }


def spawn_acp(binary: Path, config_dir: Path) -> subprocess.Popen:
    env = dict(os.environ)
    env["ZEROCLAW_CONFIG_DIR"] = str(config_dir)
    env.pop(KEY_ENV, None)
    process = subprocess.Popen(
        [str(binary), "acp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
        env=env,
    )
    process.stdin.write(json.dumps(INITIALIZE) + "\n")
    process.stdin.flush()
    return process


def await_ready(process: subprocess.Popen, timeout: float) -> tuple[dict | None, float]:
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return None, time.monotonic()
        readable, _, _ = select.select([process.stdout], [], [], remaining)
        if not readable:
            return None, time.monotonic()
        line = process.stdout.readline()
        if not line:
            return None, time.monotonic()
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("id") == 1:
            return message, time.monotonic()


def stop_process(process: subprocess.Popen) -> int | None:
    if process.poll() is not None:
        return process.returncode
    try:
        process.stdin.close()
    except OSError:
        pass
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    return process.returncode


def wait_no_zeroclaw(timeout: float = 10.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not zeroclaw_pids():
            return True
        time.sleep(0.1)
    return not zeroclaw_pids()


def make_config(source: Path, target: Path) -> Path:
    target.mkdir(parents=True, exist_ok=True)
    copied = target / "config.toml"
    shutil.copyfile(source, copied)
    copied.chmod(0o600)
    return copied


def host_info() -> dict:
    cpu = "unknown"
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            cpu = line.split(":", 1)[1].strip()
            break
    memory_kb = 0
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemTotal:"):
            memory_kb = int(line.split()[1])
            break
    return {
        "kernel": platform.release(),
        "cpu": cpu,
        "cpu_count": os.cpu_count(),
        "memory_total_kb": memory_kb,
    }


def measure_cold_start(binary: Path, config_dir: Path, runs: int) -> list[dict]:
    results = []
    for index in range(1, runs + 1):
        if zeroclaw_pids():
            raise RuntimeError(f"ZeroClaw already running before run {index}")
        started = time.monotonic()
        process = spawn_acp(binary, config_dir)
        message, ready = await_ready(process, timeout=30)
        elapsed_ms = round((ready - started) * 1000, 1)
        ok = message is not None and "result" in message
        pid = process.pid
        exit_code = stop_process(process)
        clean = wait_no_zeroclaw()
        results.append(
            {
                "run": index,
                "ready": ok,
                "cold_start_ms": elapsed_ms,
                "pid": pid,
                "exit_code": exit_code,
                "no_process_after": clean,
            }
        )
        print(f"cold run {index}: {elapsed_ms} ms ready={ok} exit={exit_code} clean={clean}")
        time.sleep(2)
    return results


def measure_idle(
    binary: Path, config_dir: Path, samples: int, spacing: float, settle: float
) -> dict:
    if zeroclaw_pids():
        raise RuntimeError("ZeroClaw already running before idle measurement")
    process = spawn_acp(binary, config_dir)
    message, ready = await_ready(process, timeout=30)
    if message is None or "result" not in message:
        stop_process(process)
        raise RuntimeError("ACP did not answer initialize")
    ready_at = time.monotonic()
    readings = []
    for index in range(samples):
        target = ready_at + settle + index * spacing
        time.sleep(max(0.0, target - time.monotonic()))
        reading = memory_sample(process.pid)
        reading["sample"] = index + 1
        reading["seconds_after_ready"] = round(time.monotonic() - ready_at, 1)
        reading["wall_clock"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        readings.append(reading)
        print(
            f"idle sample {index + 1}: {reading['seconds_after_ready']} s after ready, "
            f"rss={reading['rss_kb']} kB pss={reading['pss_kb']} kB "
            f"procs={reading['process_count']}"
        )
    exit_code = stop_process(process)
    clean = wait_no_zeroclaw()
    return {
        "pid": process.pid,
        "ready": True,
        "exit_code": exit_code,
        "no_process_after": clean,
        "samples": readings,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--live-config", type=Path, default=DEFAULT_LIVE_CONFIG)
    parser.add_argument("--out", type=Path, default=None)
    parser.add_argument("--cold-runs", type=int, default=5)
    parser.add_argument("--samples", type=int, default=3)
    parser.add_argument("--spacing", type=float, default=60.0)
    parser.add_argument("--settle", type=float, default=5.0)
    args = parser.parse_args()

    if not args.binary.is_file():
        print(f"FAIL binary missing: {args.binary}", file=sys.stderr)
        return 1
    version = subprocess.run(
        [str(args.binary), "--version"], capture_output=True, text=True, check=True
    ).stdout.strip()
    if version != EXPECTED_VERSION:
        print(f"FAIL unexpected binary version: {version}", file=sys.stderr)
        return 1
    if zeroclaw_pids():
        print(f"FAIL ZeroClaw already running: {zeroclaw_pids()}", file=sys.stderr)
        return 1
    live_text = args.live_config.read_text()
    if "api_key" in live_text:
        print("FAIL live config contains api_key", file=sys.stderr)
        return 1

    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    out = args.out or Path.home() / ".cache/hutch-spike/s0.6" / f"measure-{stamp}"
    out.mkdir(parents=True, exist_ok=True)
    config_dir = out / "zeroclaw-config"
    config_file = make_config(args.live_config, config_dir)

    summary = {
        "started": stamp,
        "binary": str(args.binary),
        "binary_bytes": args.binary.stat().st_size,
        "binary_version": version,
        "binary_sha256": subprocess.run(
            ["sha256sum", str(args.binary)], capture_output=True, text=True, check=True
        ).stdout.split()[0],
        "config_dir": str(config_dir),
        "config_file": str(config_file),
        "host": host_info(),
        "cold_start": measure_cold_start(args.binary, config_dir, args.cold_runs),
        "idle_memory": measure_idle(
            args.binary, config_dir, args.samples, args.spacing, args.settle
        ),
    }
    summary["pids_at_end"] = zeroclaw_pids()
    summary_path = out / "summary.json"
    summary_path.write_text(json.dumps(summary, indent=2) + "\n")
    print(f"summary: {summary_path}")
    print(f"pids at end: {summary['pids_at_end']}")
    return 0 if not summary["pids_at_end"] else 2


if __name__ == "__main__":
    sys.exit(main())
