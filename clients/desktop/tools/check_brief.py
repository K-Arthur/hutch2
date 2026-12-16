#!/usr/bin/env python3
"""Prove the desktop main chat reads GET /v1/brief from a real daemon.

A scripted ACP source, real supervisor, policy gate, watchers, scheduler,
channel and transcript store produce a real morning brief. The desktop shell
renders it line for line, opens the waiting approval from its line and decides
it there. The harness also proves the 404 no-brief-yet state and the
stopped/unreachable daemon states with no fixture brief content.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path

from channel_harness import (
    DAEMON,
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    run_selftest,
)
from shell_harness import cleanup, ui_selftest, write_state

ASSERTIONS: list[dict] = []

SCRIPT = r'''#!/usr/bin/env python3
import json, sys
if "--version" in sys.argv:
    print("s2.4-scripted-acp"); sys.exit(0)
def emit(value): print(json.dumps(value), flush=True)
session = None; count = 0; pending = None
for line in sys.stdin:
    line = line.strip()
    if not line: continue
    try: message = json.loads(line)
    except json.JSONDecodeError: continue
    method = message.get("method"); request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        count += 1; session = "sess-%d" % count
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        count += 1
        sid = message.get("params", {}).get("sessionId", session)
        text = message.get("params", {}).get("prompt", "")
        if "APPROVAL_WRITE" not in text:
            emit({"jsonrpc": "2.0", "id": request_id, "result": {
                "sessionId": sid, "stopReason": "end_turn", "content": "done"}})
            continue
        raw = {"tool": "write_file", "path": "notes.txt"}
        call_id = "call-%d" % count; perm_id = "perm-%d" % count
        pending = {"sid": sid, "prompt_id": request_id, "perm_id": perm_id,
                   "call_id": call_id, "tool": "write_file"}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid, "update": {"sessionUpdate": "tool_call",
            "toolCallId": call_id, "name": "write_file", "title": "Action",
            "rawInput": raw, "status": "pending", "kind": "execute",
            "content": [{"type": "content", "content": {"type": "text", "text": "path: notes.txt"}}]}}})
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
              "params": {"sessionId": sid,
              "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                          {"optionId": "reject-once"}],
              "toolCall": {"toolCallId": "approval-%d" % count, "name": "write_file",
              "title": "Action", "kind": "execute", "status": "pending", "rawInput": raw,
              "content": [{"type": "content", "content": {"type": "text", "text": "path: notes.txt"}}]}}})
    elif method is None and pending and request_id == pending["perm_id"]:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        allowed = outcome in ("allow-once", "allow-always")
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": pending["sid"], "update": {"sessionUpdate": "tool_call_update",
            "toolCallId": pending["call_id"],
            "status": "completed" if allowed else "failed",
            "name": pending["tool"], "rawOutput": "ok" if allowed else "Denied by user"}}})
        emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
            "sessionId": pending["sid"], "stopReason": "end_turn", "content": "done"}})
        pending = None
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def write_policy(app_data: Path, workspace: Path) -> Path:
    workspace.mkdir(parents=True, exist_ok=True)
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0", "workspace": str(workspace), "park_ttl_seconds": 600,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
            "domains": [{"id": "loopback", "value": "127.0.0.1", "private": True,
                         "include_subdomains": False, "auto_allow": False}],
        },
        "caps": {}, "profile_by_bot": {},
    }
    path = directory / "policy.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return path


def write_source(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(SCRIPT, encoding="utf-8")
    path.chmod(0o755)
    return path


def write_watchers(app_data: Path, watched: Path) -> None:
    directory = app_data / "watchers"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "schema_version": "1.0.0", "poll_seconds": 1,
        "wake_bar": {"min_changed_items": 99},
        "sources": [{"id": "watched-docs", "kind": "folder", "path": str(watched), "bot_id": "hutch"}],
    }
    (directory / "config.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")


def write_schedules(app_data: Path) -> None:
    directory = app_data / "scheduler"
    directory.mkdir(parents=True, exist_ok=True)
    document = {"expression": "* * * * *", "timezone": "America/Vancouver"}
    for name in ("brief", "digest"):
        (directory / f"{name}.json").write_text(
            json.dumps(document, indent=2) + "\n", encoding="utf-8"
        )


def cli_run(app_data: Path, run_id: str) -> dict:
    completed = subprocess.run(
        [str(DAEMON), "run", "--run-id", run_id, "--app-data", str(app_data), "--json"],
        capture_output=True, text=True, check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError(f"run {run_id} read failed: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def of_type(events: list[dict], kind: str) -> list[dict]:
    return [event for event in events if event.get("type") == kind]


def wait_approval(service: Serve, run_id: str, timeout: float = 30) -> dict:
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        status, approvals = service.request("GET", "/v1/approvals")
        last = approvals
        if status == 200:
            found = next((item for item in approvals
                          if item.get("run_id") == run_id and item.get("state") == "pending"), None)
            if found:
                return found
        time.sleep(0.2)
    raise RuntimeError(f"run {run_id} never parked a pending approval: {last}")


def wait_brief(service: Serve, approval_id: str, timeout: float = 150) -> dict:
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        status, body = service.request("GET", "/v1/brief")
        if status == 200:
            last = body
            approvals = body.get("waiting_approvals") or []
            changes = body.get("overnight_changes") or []
            has_approval = any((line.get("source") or {}).get("id") == approval_id for line in approvals)
            has_watch = any((line.get("source") or {}).get("kind") == "folder" for line in changes)
            if has_approval and has_watch:
                return body
        time.sleep(0.5)
    raise RuntimeError(f"the brief never included the parked approval and watch diff: {last}")


def create_rule(service: Serve) -> str:
    expires = (datetime.now(timezone.utc) + timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
    body = {"action_class": "write", "scope_kind": "action_class", "scope_value": "write",
            "expires_at": expires, "max_uses": 10}
    status, created = service.request("POST", "/v1/standing-rules", body)
    if status != 201:
        raise RuntimeError(f"standing rule create failed: {status} {created}")
    rule_id = created["id"]
    status, revoked = service.request("POST", f"/v1/standing-rules/{rule_id}/revoke", {})
    if status != 200 or revoked.get("state") != "revoked":
        raise RuntimeError(f"standing rule revoke failed: {status} {revoked}")
    return rule_id


def start_parked_run(service: Serve, prompt: str) -> tuple[str, dict]:
    status, run = service.request("POST", "/v1/runs", {"prompt": prompt, "bot_id": "hutch"})
    if status != 201:
        raise RuntimeError(f"run create failed: {status} {run}")
    run_id = run.get("id") or run.get("run_id")
    return run_id, wait_approval(service, run_id)


def verify_store(app_data: Path, brief: dict, details: dict) -> dict:
    approval_id = details["decision"]["approval_id"]
    line = next(item for item in brief["waiting_approvals"]
                if (item.get("source") or {}).get("id") == approval_id)
    run_id = line["source"]["run_id"]
    events = cli_run(app_data, run_id)["events"]
    decided = of_type(events, "approval.decided")
    executed = of_type(events, "tool.executed")
    check(len(decided) == 1 and (decided[0].get("payload") or {}).get("decision") == "approve_once",
          "store records exactly one approve_once decision for the brief approval")
    check(len(executed) == 1, "store records exactly one tool execution for the approved run")
    check(details["decision"]["run_state"] == "completed", "the decided run settled completed")
    check(details["decision"]["approval_id"] == approval_id, "selftest decided the brief's approval id")
    return {"run_id": run_id, "approval_id": approval_id, "decided": len(decided), "executed": len(executed)}


def production_case(source: Path) -> dict:
    app_data = fresh_dir("hutch-brief")
    workspace = fresh_dir("hutch-brief-workspace")
    watched = app_data / "watched"
    watched.mkdir(parents=True, exist_ok=True)
    (watched / "keep.txt").write_text("plan v1\n", encoding="utf-8")
    (watched / "gone.txt").write_text("gone v1\n", encoding="utf-8")
    write_policy(app_data, workspace)
    write_watchers(app_data, watched)
    write_schedules(app_data)
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    try:
        time.sleep(1.5)
        (watched / "keep.txt").write_text("plan v2\n", encoding="utf-8")
        (watched / "gone.txt").unlink()
        (watched / "fresh.txt").write_text("fresh v1\n", encoding="utf-8")
        service.start_engine()
        service.wait_engine("running", timeout=60)
        rule_id = create_rule(service)
        run_id, approval = start_parked_run(service, "APPROVAL_WRITE park for the morning brief")
        check(approval.get("state") == "pending", "the brief approval is pending before the brief")
        brief = wait_brief(service, approval["id"])
        status, live = service.request("GET", "/v1/brief")
        check(status == 200 and live == brief, "GET /v1/brief returned the produced brief")
        check(any((line.get("source") or {}).get("id") == approval["id"]
                  for line in brief["waiting_approvals"]),
              "waiting_approvals carries the real approval id")
        check(any((line.get("source") or {}).get("id") == approval["id"]
                  for line in brief["priorities"]),
              "priorities carries the approval priority line")
        check(any((line.get("source") or {}).get("kind") == "run"
                  for line in brief["overnight_changes"]),
              "overnight_changes carries a run line with its source link")
        check(brief["standing_rules"]["counts"]["created"] == 1
              and brief["standing_rules"]["counts"]["revoked"] == 1,
              "standing-rules audit counts match the created and revoked rule")
        check(rule_id in brief["standing_rules"]["source"]["rule_ids"],
              "audit line names the standing rule id")
        report = run_selftest(service, app_data, "brief", timeout=180,
                              extra_env={"HUTCH_INITIAL_ROUTE": "#/chat/main"})
        check(report.get("passed") is True, f"the wired brief selftest passed: {report}")
        details = report.get("details") or {}
        check(details.get("brief") == brief, "the rendered brief matches the GET /v1/brief response")
        store = verify_store(app_data, brief, details)
        return {"app_data": str(app_data), "brief": brief, "brief_response": live,
                "selftest": {"steps": report.get("steps"), "details": details}, "store": store}
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not cleanup(sorted(set(pids))), "no production harness process is left running")


def empty_case(source: Path) -> dict:
    app_data = fresh_dir("hutch-brief-empty")
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        status, body = service.request("GET", "/v1/brief")
        check(status == 404 and body.get("code") == "brief_not_ready",
              f"GET /v1/brief before production returned {status} {body}")
        report = run_selftest(service, app_data, "brief-not-ready", timeout=90,
                              extra_env={"HUTCH_INITIAL_ROUTE": "#/chat/main"})
        check(report.get("passed") is True, f"the no-brief-yet selftest passed: {report}")
        return {"brief_response": {"status": status, "body": body},
                "selftest": {"steps": report.get("steps"), "details": report.get("details")}}
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not cleanup(sorted(set(pids))), "no empty-state harness process is left running")


def down_cases() -> dict:
    output = {}
    stopped_dir = fresh_dir("hutch-brief-stopped")
    stopped = ui_selftest(stopped_dir, "brief-daemon-down", expect="stopped", timeout=90)
    check(stopped.get("passed") is True, f"the stopped-daemon selftest passed: {stopped}")
    output["stopped"] = {"steps": stopped.get("steps"), "details": stopped.get("details")}
    unreachable_dir = fresh_dir("hutch-brief-unreachable")
    write_state(unreachable_dir, {"intended": "running", "daemon": "ready", "pid": 999999, "failure": None})
    unreachable = ui_selftest(unreachable_dir, "brief-daemon-down", expect="unreachable", timeout=90)
    check(unreachable.get("passed") is True, f"the unreachable-daemon selftest passed: {unreachable}")
    output["unreachable"] = {"steps": unreachable.get("steps"), "details": unreachable.get("details")}
    return output


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    source_dir = fresh_dir("hutch-brief-source")
    source = write_source(source_dir)
    payload = base_evidence()
    payload["scope"] = {
        "source": str(source),
        "source_kind": "scripted ACP source, real supervisor, policy gate, watchers, scheduler, channel, transcript store and desktop shell",
    }
    try:
        payload["production"] = production_case(source)
        print("production: real brief rendered line for line; approval link opened and decided")
        payload["not_ready"] = empty_case(source)
        print("not-ready: 404 brief_not_ready showed the no-brief-yet state")
        payload["daemon_down"] = down_cases()
        print("daemon-down: stopped and unreachable show the engine state with no fixture content")
    finally:
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = []
        evidence("brief.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("BRIEF CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"BRIEF CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
