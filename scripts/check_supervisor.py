#!/usr/bin/env python3
"""Scripted S1.3 evidence for the ZeroClaw supervisor.

Two scenarios, both against the pinned real binary in an isolated app-data
directory:

  crash    start, open an ACP session, SIGKILL the child from this script,
           assert the old run is interrupted and a fresh handshake plus run
           follow the restart.
  metrics  start, then sample settled RSS/PSS/swap 65 seconds after ready.

Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import queue
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PIN = {
    "version": "0.9.0",
    "commit": "6c78ba59bce6a3d5079cf0c0310488770e264ad4",
    "size": 49_444_960,
    "sha256": "665ea1334c9ca85fd62325dfbbdf88475982f2000cedd5c126bc05d0da715982",
}
DEFAULT_BINARY = Path.home() / ".cargo/bin/zeroclaw"
READY_BUDGET_MS = 2_000
IDLE_BUDGET_KB = 150 * 1024


def verify_binary(path: Path) -> dict:
    if not path.is_file():
        raise SystemExit(f"missing ZeroClaw binary at {path}")
    size = path.stat().st_size
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if size != PIN["size"] or digest != PIN["sha256"]:
        raise SystemExit(
            f"pin mismatch for {path}: size {size} (expected {PIN['size']}), "
            f"sha256 {digest} (expected {PIN['sha256']})"
        )
    return {"path": str(path), "size": size, "sha256": digest, **PIN}


def build_cli() -> Path:
    result = subprocess.run(
        ["cargo", "build", "--release", "-p", "hutch-daemon",
         "--bin", "hutch-daemon"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"cargo build failed:\n{result.stderr}")
    return ROOT / "target/release/hutch-daemon"


def spawn_probe(cli: Path, binary: Path, app_data: Path, hold_ms: int,
                memory_after_ms: int | None = None, no_run: bool = False) -> subprocess.Popen:
    command = [str(cli), "probe", "--source", str(binary),
               "--hold-ms", str(hold_ms), "--json"]
    if memory_after_ms is not None:
        command.extend(["--memory-after-ms", str(memory_after_ms)])
    if no_run:
        command.extend(["--no-run", "--no-health"])
    environment = dict(os.environ)
    environment["HUTCH_APP_DATA"] = str(app_data)
    return subprocess.Popen(
        command,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
        env=environment,
    )


def start_reader(process: subprocess.Popen) -> queue.Queue:
    events: queue.Queue = queue.Queue()

    def read() -> None:
        assert process.stdout is not None
        for line in process.stdout:
            events.put((time.monotonic(), line.rstrip()))
        events.put(None)

    threading.Thread(target=read, daemon=True).start()
    return events


def next_event(events: queue.Queue, deadline: float) -> tuple[float, dict] | None:
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise TimeoutError("timed out waiting for probe output")
    item = events.get(timeout=remaining)
    if item is None:
        return None
    timestamp, line = item
    try:
        payload = json.loads(line)
    except json.JSONDecodeError:
        payload = {"event": "raw", "line": line}
    return timestamp, payload


def pid_alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def process_children(pid: int) -> list[int]:
    found: list[int] = []
    task_dir = Path(f"/proc/{pid}/task")
    if not task_dir.is_dir():
        return found
    for task in task_dir.iterdir():
        try:
            text = (task / "children").read_text()
        except OSError:
            continue
        found.extend(int(value) for value in text.split())
    return found


def stop_probe(process: subprocess.Popen, pids: list[int]) -> None:
    for child in process_children(process.pid):
        if child not in pids:
            pids.append(child)
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
    for pid in pids:
        if pid_alive(pid):
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass


def collect_crash(process: subprocess.Popen, events: queue.Queue, hold_ms: int) -> dict:
    state: dict = {
        "timeline": [],
        "ready": None,
        "first_run": None,
        "second_ready": None,
        "second_run": None,
        "failure": None,
        "summary": None,
        "run_states": {},
        "killed_at": None,
        "kill_pid": None,
    }
    deadline = time.monotonic() + hold_ms / 1000 + 20
    while True:
        item = next_event(events, deadline)
        if item is None:
            break
        timestamp, payload = item
        state["timeline"].append({"at_ms": round(timestamp * 1000), "event": payload})
        name = payload.get("event")
        if name == "ready" and not payload.get("restart"):
            state["ready"] = payload
        elif name == "run" and state["first_run"] is None:
            state["first_run"] = payload
            state["kill_pid"] = state["ready"]["pid"]
            time.sleep(0.4)
            os.kill(state["kill_pid"], signal.SIGKILL)
            state["killed_at"] = time.monotonic()
        elif name == "ready" and payload.get("restart"):
            state["second_ready"] = payload
            state["second_ready_at"] = timestamp
        elif name == "run" and state["second_run"] is None:
            state["second_run"] = payload
        elif name == "run_state":
            state["run_states"][payload["run_id"]] = payload["state"]
        elif name == "failure":
            state["failure"] = payload
        elif name == "summary":
            state["summary"] = payload
    process.wait(timeout=10)
    return state


def crash_assertions(state: dict) -> list[str]:
    errors = []
    ready = state["ready"]
    first = state["first_run"]
    second_ready = state["second_ready"]
    second = state["second_run"]
    summary = state["summary"] or {}
    runs = {run["run_id"]: run for run in (summary.get("status") or {}).get("runs", [])}
    if not ready:
        errors.append("no initial ready event")
    if not first:
        errors.append("no initial run event")
    if not second_ready:
        errors.append("daemon did not become ready again after SIGKILL")
    if not second:
        errors.append("no new run was opened after the restart")
    if first and second and first.get("session_id") == second.get("session_id"):
        errors.append("the new run reused the pre-crash ACP session")
    if first and state["run_states"].get(first["run_id"]) != "interrupted":
        errors.append("the pre-crash run was not recorded as interrupted")
    if second and state["run_states"].get(second["run_id"]) != "cancelled":
        errors.append("the post-restart run did not end cancelled on the intended stop")
    if not state["failure"] or state["failure"].get("kind") != "unexpected_exit":
        errors.append("the SIGKILL was not recorded as an unexpected exit")
    if ready and second_ready and ready["pid"] == second_ready["pid"]:
        errors.append("the restart reused the old pid")
    if first and runs.get(first["run_id"], {}).get("state") != "interrupted":
        errors.append("the summary does not show the first run interrupted")
    if second and runs.get(second["run_id"], {}).get("state") != "cancelled":
        errors.append("the summary does not show the second run cancelled")
    if (summary.get("status") or {}).get("daemon") != "stopped":
        errors.append("the summary is not in the stopped state")
    if (summary.get("status") or {}).get("failure") is not None:
        errors.append("an intended stop left a failure in the summary")
    if ready and pid_alive(ready["pid"]):
        errors.append(f"old daemon pid {ready['pid']} is still alive")
    if second_ready and pid_alive(second_ready["pid"]):
        errors.append(f"new daemon pid {second_ready['pid']} is still alive")
    return errors


def crash_evidence(state: dict, errors: list[str], pin: dict, app_data: Path) -> dict:
    ready = state["ready"] or {}
    second_ready = state["second_ready"] or {}
    killed_at = state["killed_at"]
    second_at = state.get("second_ready_at")
    restart_ms = None if killed_at is None or second_at is None else round(
        (second_at - killed_at) * 1000)
    summary = state["summary"] or {}
    return {
        "scenario": "crash_recovery",
        "binary": pin,
        "app_data": str(app_data),
        "old_pid": ready.get("pid"),
        "new_pid": second_ready.get("pid"),
        "kill_signal": "SIGKILL",
        "kill_to_ready_ms": restart_ms,
        "fresh_handshake_ms": second_ready.get("start_to_ready_ms"),
        "first_run": state["first_run"],
        "second_run": state["second_run"],
        "failure": state["failure"],
        "run_states": state["run_states"],
        "summary": summary.get("status"),
        "assertions": {"passed": not errors, "errors": errors},
        "timeline": state["timeline"],
    }


def run_crash(cli: Path, binary: Path, pin: dict, hold_ms: int) -> int:
    app_data = Path(tempfile.mkdtemp(prefix="hutch-s1.3-crash-"))
    process = spawn_probe(cli, binary, app_data, hold_ms)
    events = start_reader(process)
    pids: list[int] = []
    try:
        state = collect_crash(process, events, hold_ms)
        for key in ("ready", "second_ready"):
            if state.get(key) and state[key].get("pid"):
                pids.append(state[key]["pid"])
        errors = crash_assertions(state)
        evidence = crash_evidence(state, errors, pin, app_data)
        print(json.dumps(evidence, indent=2))
        if process.returncode != 0:
            stderr = process.stderr.read() if process.stderr else ""
            print(f"probe exited {process.returncode}: {stderr}", file=sys.stderr)
            errors.append("probe did not exit cleanly")
        return 0 if not errors else 1
    finally:
        stop_probe(process, pids)
        shutil.rmtree(app_data, ignore_errors=True)


def collect_metrics(process: subprocess.Popen, events: queue.Queue, hold_ms: int) -> dict:
    state: dict = {"ready": None, "memory": None, "summary": None}
    deadline = time.monotonic() + hold_ms / 1000 + 20
    while True:
        item = next_event(events, deadline)
        if item is None:
            break
        _, payload = item
        name = payload.get("event")
        if name == "ready" and not payload.get("restart"):
            state["ready"] = payload
        elif name == "memory":
            state["memory"] = payload
        elif name == "summary":
            state["summary"] = payload
    process.wait(timeout=10)
    return state


def metrics_assertions(state: dict) -> list[str]:
    errors = []
    ready = state["ready"] or {}
    memory = state["memory"] or {}
    if not ready:
        errors.append("no ready event")
    elif ready.get("start_to_ready_ms", READY_BUDGET_MS + 1) >= READY_BUDGET_MS:
        errors.append(
            f"start-to-ready {ready.get('start_to_ready_ms')} ms is over the "
            f"{READY_BUDGET_MS} ms budget"
        )
    if not memory:
        errors.append("no memory sample")
    elif not memory.get("supported", True):
        errors.append("memory sampling is not supported on this host")
    else:
        total = memory.get("rss_kb", IDLE_BUDGET_KB + 1) + memory.get("swap_kb", 0)
        if total >= IDLE_BUDGET_KB:
            errors.append(
                f"settled RSS+swap {total} kB is over the {IDLE_BUDGET_KB} kB budget"
            )
    summary = (state["summary"] or {}).get("status") or {}
    if summary.get("daemon") != "stopped":
        errors.append("the summary is not in the stopped state")
    return errors


def metrics_evidence(state: dict, errors: list[str], pin: dict, app_data: Path) -> dict:
    memory = state["memory"] or {}
    total = memory.get("rss_kb", 0) + memory.get("swap_kb", 0)
    return {
        "scenario": "idle_metrics",
        "binary": pin,
        "app_data": str(app_data),
        "start_to_ready_ms": (state["ready"] or {}).get("start_to_ready_ms"),
        "start_to_ready_budget_ms": READY_BUDGET_MS,
        "health_checks": "paused to match the S0.6 idle definition",
        "memory": memory,
        "settled_rss_plus_swap_kb": total,
        "idle_budget_kb": IDLE_BUDGET_KB,
        "summary": (state["summary"] or {}).get("status"),
        "assertions": {"passed": not errors, "errors": errors},
    }

def run_metrics(cli: Path, binary: Path, pin: dict, hold_ms: int, sample_after_ms: int) -> int:
    app_data = Path(tempfile.mkdtemp(prefix="hutch-s1.3-metrics-"))
    process = spawn_probe(cli, binary, app_data, hold_ms, sample_after_ms,
                          no_run=True)
    events = start_reader(process)
    pids: list[int] = []
    try:
        state = collect_metrics(process, events, hold_ms)
        if state["ready"] and state["ready"].get("pid"):
            pids.append(state["ready"]["pid"])
        errors = metrics_assertions(state)
        evidence = metrics_evidence(state, errors, pin, app_data)
        print(json.dumps(evidence, indent=2))
        if process.returncode != 0:
            stderr = process.stderr.read() if process.stderr else ""
            print(f"probe exited {process.returncode}: {stderr}", file=sys.stderr)
            errors.append("probe did not exit cleanly")
        return 0 if not errors else 1
    finally:
        stop_probe(process, pids)
        shutil.rmtree(app_data, ignore_errors=True)

def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scenario", choices=["crash", "metrics"])
    parser.add_argument("--binary", default=os.environ.get("HUTCH_ZEROCLAW_BIN",
                                                           str(DEFAULT_BINARY)))
    parser.add_argument("--crash-hold-ms", type=int, default=12_000)
    parser.add_argument("--metrics-hold-ms", type=int, default=130_000)
    parser.add_argument("--sample-after-ms", type=int, default=125_000)
    arguments = parser.parse_args()
    binary = Path(arguments.binary).expanduser()
    pin = verify_binary(binary)
    cli = build_cli()
    if arguments.scenario == "crash":
        return run_crash(cli, binary, pin, arguments.crash_hold_ms)
    return run_metrics(cli, binary, pin, arguments.metrics_hold_ms,
                       arguments.sample_after_ms)


if __name__ == "__main__":
    sys.exit(main())
