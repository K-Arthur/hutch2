#!/usr/bin/env python3
"""Prove S2.9's real presence pass against the real engine and store.

The live pass starts a real run from the shell, parks it on S1.6's approval
queue, decides it through the channel, and settles it completed. A second real
run is killed mid-flight; the store reads interrupted and presence reads failed.
Fresh shell processes then prove the same terminal states on first paint.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from channel_harness import (
    BINARY,
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    kill_pid,
    run_selftest,
    survivors,
)
from channel_fixtures import write_live_provider
from shell_harness import ROOT, SHELL

ASSERTIONS: list[dict] = []
EXPECTED_SEQUENCE = ["idle", "working", "waiting", "working", "done"]
SURFACES = {"roster", "assistant-page", "chat-list"}
AVATAR = {
    "idle": "idle",
    "working": "working",
    "waiting": "waiting",
    "done": "asleep",
    "failed": "blocked",
}
LABEL = {
    "idle": "Idle",
    "working": "Working",
    "waiting": "Waiting on you",
    "done": "Done",
    "failed": "Failed",
}


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def write_policy(app_data: Path, workspace: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [
                {"id": "ws", "value": str(workspace), "auto_allow": False},
                {"id": "sleep-arg", "value": "2", "auto_allow": False},
            ],
            "commands": [
                {"id": "echo", "value": "echo", "auto_allow": False},
                {"id": "sleep", "value": "sleep", "auto_allow": True},
            ],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "policy.json").write_text(
        json.dumps(document, indent=2) + "\n", encoding="utf-8"
    )



def write_config(config_dir: Path, live_config: Path) -> Path:
    live = tomllib.loads(live_config.read_text(encoding="utf-8"))
    provider = live["providers"]["models"]["openrouter"]["default"]
    text = f"""schema_version = 4

[tools]
optional = ["*"]

[providers.models.openrouter.default]
model = {json.dumps(provider["model"])}
context_window = {int(provider.get("context_window", 1048576))}
temperature = {float(provider.get("temperature", 0.2))}
max_tokens = 512

[agents.default]
model_provider = "openrouter.default"
risk_profile = "default"
runtime_profile = "default"

[risk_profiles.default]
level = "supervised"
workspace_only = true
allowed_commands = ["echo", "sleep"]
allowed_tools = ["shell"]
always_ask = ["shell"]
require_approval_for_medium_risk = true
block_high_risk_commands = true

[runtime_profiles.default]
"""
    config_dir.mkdir(parents=True, exist_ok=True)
    path = config_dir / "config.toml"
    path.write_text(text, encoding="utf-8")
    tomllib.loads(path.read_text(encoding="utf-8"))
    return path


def selftest_env(service: Serve, app_data: Path, extra: dict[str, str]) -> dict[str, str]:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{service.port}"
    env["HUTCH_CHANNEL_TOKEN"] = service.token
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    env.update(extra)
    return env


def start_selftest(
    service: Serve, app_data: Path, name: str, extra: dict[str, str]
) -> subprocess.Popen[str]:
    return subprocess.Popen(
        [str(SHELL), "--selftest", name, "--app-data", str(app_data)],
        cwd=ROOT,
        env=selftest_env(service, app_data, extra),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def parse_report(name: str, stdout: str) -> dict:
    for line in reversed(stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            return value
    raise AssertionError(f"selftest {name} produced no report: {stdout[-1200:]}")


def list_runs(service: Serve) -> list[dict]:
    status, runs = service.request("GET", "/v1/runs?limit=20")
    if status != 200:
        raise RuntimeError(f"run list failed: {status} {runs}")
    return runs


def wait_new_run(service: Serve, known: set[str], timeout: float = 90) -> str:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for run in list_runs(service):
            if run.get("id") not in known and run.get("terminal") is not True:
                return str(run["id"])
        time.sleep(0.1)
    raise AssertionError("the second run never appeared")


def check_surfaces(snapshots: dict, state: str) -> None:
    rows = snapshots.get(state) or []
    check(len(rows) == len(SURFACES), f"{state}: all three presence surfaces rendered")
    check({row["surface"] for row in rows} == SURFACES, f"{state}: the three named surfaces")
    for row in rows:
        check(row["state"] == state, f"{state}: {row['surface']} reads {row['state']}")
        check(
            row["avatar_state"] == AVATAR[state],
            f"{state}: {row['surface']} uses avatar state {AVATAR[state]}",
        )
        check(
            row["avatar_label"] == LABEL[state],
            f"{state}: {row['surface']} carries the word {LABEL[state]}",
        )
        check(
            LABEL[state] in row["avatar_name"],
            f"{state}: {row['surface']} avatar is named with the state",
        )


def live_pass(service: Serve, app_data: Path) -> dict:
    report = run_selftest(
        service,
        app_data,
        "presence",
        timeout=300,
        extra_env={"HUTCH_INITIAL_ROUTE": "#/assistants"},
    )
    if report.get("passed") is not True:
        print(json.dumps(report, indent=2), file=sys.stderr)
    check(report.get("passed") is True, "the live presence selftest passed")
    details = report.get("details") or {}
    sequence = details.get("sequence") or []
    check(sequence == EXPECTED_SEQUENCE, f"rendered sequence {sequence} is the real events order")
    for state in ["idle", "working", "waiting", "done"]:
        check_surfaces(details.get("snapshots") or {}, state)
    resumed = (details.get("snapshots") or {}).get("resumed") or []
    check(
        len(resumed) == len(SURFACES) and all(row["state"] == "working" for row in resumed),
        "the decision returned all three surfaces to working",
    )
    run_id = details.get("run_id")
    detail = service.detail(run_id)
    check(
        detail["run"]["state"] == "completed" and detail["run"]["terminal"] is True,
        "the first run is completed and terminal in the store",
    )
    approval_id = details.get("approval_id")
    status, approval = service.request("GET", f"/v1/approvals/{approval_id}")
    check(status == 200 and approval.get("state") == "approved", "the approval is approved")
    check(approval.get("decision") == "approve_once", "the decision was approve_once")
    print(f"live: {run_id} idle -> working -> waiting -> working -> done, approval {approval_id}")
    return {
        "run_id": run_id,
        "approval_id": approval_id,
        "sequence": sequence,
        "store_state": detail["run"]["state"],
        "approval_state": approval.get("state"),
        "approval_decision": approval.get("decision"),
        "snapshots": details.get("snapshots"),
        "steps": report.get("steps"),
    }


def failed_pass(service: Serve, app_data: Path, known: set[str]) -> dict:
    process = start_selftest(
        service,
        app_data,
        "presence-failed",
        {"HUTCH_INITIAL_ROUTE": "#/assistants"},
    )
    killed = None
    run_id = None
    try:
        run_id = wait_new_run(service, known)
        service.wait_state(run_id, {"running"}, timeout=30)
        time.sleep(1.0)
        detail = service.detail(run_id)
        check(detail["run"]["state"] == "running", "the second run is still working before the kill")
        killed = service.pid()
        check(bool(killed), "the engine pid is recorded before the kill")
        kill_pid(killed)
        interrupted = service.wait_state(run_id, {"interrupted", "failed"}, timeout=60)
        check(
            interrupted["run"]["state"] == "interrupted",
            "the store marks the killed run interrupted",
        )
        stdout, stderr = process.communicate(timeout=180)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
    report = parse_report("presence-failed", stdout)
    if report.get("passed") is not True:
        print(json.dumps(report, indent=2), file=sys.stderr)
    check(report.get("passed") is True, "the interrupted-run presence selftest passed")
    details = report.get("details") or {}
    sequence = details.get("sequence") or []
    check(sequence == ["done", "working", "failed"], f"failed sequence {sequence} is done, working, failed")
    for state in ["fresh", "working", "failed"]:
        expected = "done" if state == "fresh" else state
        rows = (details.get("snapshots") or {}).get(state) or []
        check(len(rows) == len(SURFACES), f"{expected}: all three presence surfaces rendered")
        check(
            all(row["state"] == expected for row in rows),
            f"{expected}: all three surfaces agree",
        )
    check(details.get("store_state") in {"interrupted", "failed"}, "the second run failed in the store")
    service.wait_engine("running", timeout=60)
    print(f"failed: {run_id} done -> working -> failed; killed pid {killed}")
    return {
        "run_id": run_id,
        "killed_pid": killed,
        "sequence": sequence,
        "store_state": details.get("store_state"),
        "snapshots": details.get("snapshots"),
        "steps": report.get("steps"),
        "stderr": stderr[-800:],
    }


def fresh_pass(service: Serve, app_data: Path) -> dict:
    report = run_selftest(
        service,
        app_data,
        "presence-fresh",
        timeout=60,
        extra_env={
            "HUTCH_INITIAL_ROUTE": "#/assistants",
            "HUTCH_SELFTEST_PRESENCE_STATE": "failed",
        },
    )
    if report.get("passed") is not True:
        print(json.dumps(report, indent=2), file=sys.stderr)
    check(report.get("passed") is True, "the fresh-open presence selftest passed")
    details = report.get("details") or {}
    check(details.get("expected") == "failed", "the fresh shell expected failed")
    check(details.get("store_state") == "interrupted", "the store's latest run is interrupted")
    rows = details.get("snapshots") or []
    check(len(rows) == len(SURFACES), "fresh open rendered all three surfaces")
    check(all(row["state"] == "failed" for row in rows), "fresh open read failed on all three")
    print("fresh: a new shell process painted failed from the store on first open")
    return {
        "expected": details.get("expected"),
        "store_state": details.get("store_state"),
        "snapshots": rows,
        "steps": report.get("steps"),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--live-config", type=Path, default=Path.home() / ".zeroclaw" / "config.toml")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s29-presence")
    workspace = fresh_dir("hutch-s29-workspace")
    config_dir = fresh_dir("hutch-s29-config")
    write_policy(app_data, workspace)
    write_live_provider(app_data)
    write_config(config_dir, args.live_config)
    service = Serve(app_data, config_dir=config_dir)
    payload = base_evidence()
    payload["app_data"] = str(app_data)
    payload["workspace"] = str(workspace)
    payload["config_dir"] = str(config_dir)
    payload["scope_config"] = {
        "allowed_tools": ["shell"],
        "always_ask": ["shell"],
        "allowed_commands": ["echo", "sleep"],
    }
    pids = service.pids()
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        live = live_pass(service, app_data)
        known = {run["id"] for run in list_runs(service)}
        failed = failed_pass(service, app_data, known)
        fresh = fresh_pass(service, app_data)
        payload.update({"live": live, "failed": failed, "fresh": fresh})
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(sorted(set(pids)))
        check(not surviving, "no channel, engine or shell process is left running")
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = surviving
        evidence("presence.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("PRESENCE CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"PRESENCE CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
