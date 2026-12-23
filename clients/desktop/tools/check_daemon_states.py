#!/usr/bin/env python3
"""Prove the daemon state adapter and the shell's Phase 3 no-fallback rule.

Four supervisor state cases: running, crashed (unexpected exit), stopped
(intended stop), and unreachable (stale state file). The --status-json adapter
still maps the recorded supervisor state, while the webview with no live
channel must show the explicit disconnected status file-free. Live connected
states are proven with the real channel by check_gui_integration.py.
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import sys
import time
from pathlib import Path

from shell_harness import (
    Probe,
    build,
    binary_meta,
    binary_path,
    cleanup,
    fresh_dir,
    hardware,
    pid_alive,
    read_state,
    status,
    ui_selftest,
    wait_state,
    write_evidence,
    write_state,
)

ASSERTIONS: list[dict] = []
SURVIVORS: list[int] = []


def track(probe: Probe, extra: list[int] | None = None) -> None:
    pids = probe.pids() + (extra or []) + [probe.process.pid]
    SURVIVORS.extend(pid for pid in cleanup(pids) if pid_alive(pid))


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def running_case(binary: Path) -> dict:
    app_data = fresh_dir("hutch-s22-running")
    probe = Probe(app_data, binary, hold_ms=90000, no_run=True)
    try:
        ready = probe.wait_ready(30)
        state = wait_state(
            app_data,
            lambda item: item.get("daemon") == "ready" and item.get("pid"),
            label="running state",
        )
        mapped = status(app_data)
        check(mapped["state"] == "running", "status maps ready+live pid to running")
        check(mapped["pid"] == state["pid"], "status reports the supervised daemon pid")
        ui = ui_selftest(app_data, "daemon", "disconnected")
        check(ui.get("passed") is True, "UI shows disconnected without a live channel")
        return {
            "app_data": str(app_data),
            "ready": ready,
            "state": state,
            "mapped": mapped,
            "ui": ui,
            "probe_tail": probe.lines[-5:],
        }
    finally:
        probe.stop()
        track(probe)


def crash_case(binary: Path) -> dict:
    app_data = fresh_dir("hutch-s22-crashed")
    probe = Probe(app_data, binary, hold_ms=90000, no_run=True)
    killed: list[int] = []
    first_failure = None
    final = None
    try:
        probe.wait_ready(30)
        wait_state(app_data, lambda item: item.get("daemon") == "ready" and item.get("pid"))
        last_pid = None
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            state = read_state(app_data) or {}
            if state.get("failure") and first_failure is None:
                first_failure = state["failure"]
            if state.get("daemon") == "failed":
                final = state
                break
            pid = state.get("pid")
            if state.get("daemon") == "ready" and pid and pid != last_pid:
                os.kill(pid, signal.SIGKILL)
                killed.append(pid)
                last_pid = pid
                time.sleep(0.5)
            else:
                time.sleep(0.05)
        check(final is not None, "the real supervisor reaches failed after its restart budget")
        check(
            first_failure is not None and first_failure.get("kind") == "unexpected_exit",
            "the first failure is recorded as unexpected_exit",
        )
        check(final.get("failure", {}).get("kind") == "unexpected_exit", "the final failure keeps unexpected_exit")
        mapped = status(app_data)
        check(mapped["state"] == "crashed", "status maps failed to crashed, never stopped")
        check(mapped["failure"]["kind"] == "unexpected_exit", "status keeps the failure kind")
        ui = ui_selftest(app_data, "daemon", "disconnected")
        check(ui.get("passed") is True, "UI stays disconnected without a live channel")
        return {
            "app_data": str(app_data),
            "killed_pids": killed,
            "first_failure": first_failure,
            "final_state": final,
            "mapped": mapped,
            "ui": ui,
            "probe_tail": probe.lines[-8:],
        }
    finally:
        probe.stop()
        track(probe, killed)


def stopped_case(binary: Path) -> dict:
    app_data = fresh_dir("hutch-s22-stopped")
    probe = Probe(app_data, binary, hold_ms=1500, no_run=True)
    try:
        probe.wait_exit(30)
        state = wait_state(app_data, lambda item: item.get("daemon") == "stopped", label="stopped state")
        check(state.get("failure") is None, "an intended stop leaves no failure")
        mapped = status(app_data)
        check(mapped["state"] == "stopped", "status maps stopped to stopped")
        check(mapped["failure"] is None, "status keeps no failure for an intended stop")
        ui = ui_selftest(app_data, "daemon", "disconnected")
        check(ui.get("passed") is True, "UI stays disconnected without a live channel")
        return {
            "app_data": str(app_data),
            "state": state,
            "mapped": mapped,
            "ui": ui,
            "probe_tail": probe.lines[-5:],
        }
    finally:
        probe.stop()
        track(probe)


def unreachable_case() -> dict:
    app_data = fresh_dir("hutch-s22-unreachable")
    write_state(
        app_data,
        {"intended": "running", "daemon": "ready", "pid": 999999, "failure": None},
    )
    mapped = status(app_data)
    check(mapped["state"] == "unreachable", "a dead recorded pid maps to unreachable")
    ui = ui_selftest(app_data, "daemon", "disconnected")
    check(ui.get("passed") is True, "UI does not present a stale file as a live state")
    malformed = fresh_dir("hutch-s22-malformed")
    path = malformed / "state" / "supervisor.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("{not json", encoding="utf-8")
    bad = status(malformed)
    check(bad["state"] == "unreachable", "a malformed state file maps to unreachable")
    return {
        "stale": {"app_data": str(app_data), "mapped": mapped, "ui": ui},
        "malformed": {"app_data": str(malformed), "mapped": bad},
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=None)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    binary = binary_path(args.binary)
    evidence = {
        "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "hardware": hardware(),
        "binary": binary_meta(binary),
        "pin_note": "the probe verifies the S1.3 size and SHA-256 pin before starting",
        "cases": {},
        "assertions": ASSERTIONS,
        "survivors": SURVIVORS,
    }
    try:
        evidence["cases"]["running"] = running_case(binary)
        print("running: mapped running, UI disconnected (no channel)")
        evidence["cases"]["crashed"] = crash_case(binary)
        print("crashed: mapped crashed, UI disconnected (no channel)")
        evidence["cases"]["stopped"] = stopped_case(binary)
        print("stopped: mapped stopped, UI disconnected (no channel)")
        evidence["cases"]["unreachable"] = unreachable_case()
        print("unreachable: mapped unreachable, UI disconnected (no channel)")
    finally:
        check(not SURVIVORS, "no probe or daemon process is left running")
        evidence["assertions"] = ASSERTIONS
        evidence["survivors"] = SURVIVORS
        path = write_evidence("daemon-states.json", evidence)
        print(f"evidence: {path}")
    print(f"{len(ASSERTIONS)} assertions passed")
    print("DAEMON STATE CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"DAEMON STATE CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
