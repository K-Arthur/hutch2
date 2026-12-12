#!/usr/bin/env python3
"""Prove the S2.3 channel controls and truthful engine states end to end.

Restart and Stop are driven through the real UI and channel; the crash case
starts a real run, kills the pinned engine, checks the store marks the run
interrupted, waits for the supervisor to restart, and then renders that run in
the shell's run-detail view.
"""

from __future__ import annotations

import argparse
import json
import sys

from channel_harness import (
    Serve,
    base_evidence,
    build,
    evidence,
    fail,
    fresh_dir,
    kill_pid,
    run_selftest,
    survivors,
)

ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s23-engine")
    service = Serve(app_data)
    pids = service.pids()
    payload = base_evidence()
    payload["cases"] = {}
    try:
        ui = run_selftest(service, app_data, "engine", timeout=90)
        check(ui.get("passed") is True, "the UI Restart and Stop pass")
        check(
            ui.get("details", {}).get("final") == "running",
            "the engine ends the UI pass in running",
        )
        payload["cases"]["ui_restart_stop"] = {
            "steps": ui.get("steps"),
            "details": ui.get("details"),
        }
        print("ui: Restart, Stop and Restart passed")

        stopped = service.stop_engine()
        check(stopped.get("state") == "stopped", "the channel Stop reports stopped")
        check(stopped.get("failure") is None, "an intended stop records no failure")
        check(stopped.get("intended") == "stopped", "the intended state is stopped")
        started = service.start_engine()
        check(started.get("state") == "running", "the channel Restart reports running")
        check(started.get("pid") is not None, "the running state names the engine pid")
        payload["cases"]["channel_controls"] = {
            "stopped": stopped,
            "started": started,
        }
        print("channel: Stop -> stopped, Restart -> running")

        run = service.create_run(
            "Write a one-thousand-word essay about the history of lighthouse lamps, slowly."
        )
        run_id = run["id"]
        streaming = service.wait_state(run_id, {"running", "starting"}, timeout=20)
        check(streaming["run"]["state"] == "running", "the crash run reached running")
        pid = service.pid()
        check(bool(pid), "the engine pid is recorded before the kill")
        kill_pid(pid)
        interrupted = service.wait_state(run_id, {"interrupted"}, timeout=30)
        check(
            interrupted["run"]["state"] == "interrupted",
            "the store marks the run interrupted after the engine died",
        )
        restarted = service.wait_engine("running", timeout=30)
        check(restarted.get("state") == "running", "the supervisor restarted to running")
        detail = run_selftest(service, app_data, "run-detail", run_id=run_id, timeout=120)
        check(detail.get("passed") is True, "the interrupted run renders in the shell")
        check(
            detail.get("details", {}).get("state") == "interrupted",
            "the view shows interrupted",
        )
        payload["cases"]["crash"] = {
            "run_id": run_id,
            "killed_pid": pid,
            "store_state": interrupted["run"]["state"],
            "restarted": restarted,
            "ui_steps": detail.get("steps"),
            "ui_details": detail.get("details"),
        }
        print("crash: run interrupted, supervisor restarted, view shows interrupted")

        stopped = service.stop_engine()
        check(stopped.get("state") == "stopped", "the final Stop reports stopped")
        check(stopped.get("failure") is None, "the final stop leaves no failure")
        payload["cases"]["final_stop"] = stopped
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(pids)
        check(not surviving, "no channel or engine process is left running")
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = surviving
        evidence("engine-control.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("ENGINE CONTROL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"ENGINE CONTROL CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
