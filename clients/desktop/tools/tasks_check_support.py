#!/usr/bin/env python3
"""Shared scripts and snapshots for the S2.10 Tasks and deliverables proof."""

from __future__ import annotations

import hashlib
import json
import time
from pathlib import Path

SCRIPTED_ACP = r'''#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("s2.4-scripted-acp")
    sys.exit(0)

def emit(value):
    print(json.dumps(value), flush=True)

session = None
count = 0
pending = None

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        count += 1
        session = "sess-%d" % count
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        count += 1
        params = message.get("params", {})
        sid = params.get("sessionId", session)
        text = params.get("prompt", "")
        if "SCHEDULED_TASK" not in text:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "Finished."}}}})
            emit({"jsonrpc": "2.0", "id": request_id, "result": {
                "sessionId": sid, "stopReason": "end_turn", "content": "Finished."}})
            continue
        call_id = "call-%d" % count
        perm_id = "perm-%d" % count
        raw = {"tool": "write_file", "path": "notes.txt"}
        summary = "path: notes.txt"
        pending = {"sid": sid, "prompt_id": request_id, "perm_id": perm_id,
                   "call_id": call_id, "stage": 1, "count": count}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid, "update": {"sessionUpdate": "tool_call",
            "toolCallId": call_id, "name": "write_file", "title": "Action",
            "rawInput": raw, "status": "pending", "kind": "execute",
            "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
              "params": {"sessionId": sid,
              "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                          {"optionId": "reject-once"}],
              "toolCall": {"toolCallId": "approval-%d" % count, "name": "write_file",
              "title": "Action", "kind": "execute", "status": "pending",
              "rawInput": raw,
              "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
    elif method is None and pending and request_id == pending["perm_id"]:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        allowed = outcome in ("allow-once", "allow-always")
        sid = pending["sid"]
        if pending["stage"] == 1 and allowed:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "tool_call_update",
                "toolCallId": pending["call_id"], "status": "completed",
                "name": "write_file", "rawOutput": "wrote notes.txt"}}})
            number = pending["count"]
            call_id = "call-2-%d" % number
            perm_id = "perm-2-%d" % number
            raw = {"tool": "shell", "command": "echo hello"}
            summary = "command: echo hello"
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "tool_call",
                "toolCallId": call_id, "name": "shell", "title": "Action",
                "rawInput": raw, "status": "pending", "kind": "execute",
                "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
            emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
                  "params": {"sessionId": sid,
                  "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                              {"optionId": "reject-once"}],
                  "toolCall": {"toolCallId": "approval-2-%d" % number, "name": "shell",
                  "title": "Action", "kind": "execute", "status": "pending",
                  "rawInput": raw,
                  "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
            pending = {"sid": sid, "prompt_id": pending["prompt_id"], "perm_id": perm_id,
                       "call_id": call_id, "stage": 2, "count": number}
        elif pending["stage"] == 1:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "tool_call_update",
                "toolCallId": pending["call_id"], "status": "failed",
                "name": "write_file", "rawOutput": "Denied by user"}}})
            emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
                "sessionId": sid, "stopReason": "end_turn",
                "content": "The scheduled action was denied."}})
            pending = None
        else:
            status = "completed" if allowed else "failed"
            output = "hello" if allowed else "Denied by user"
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "tool_call_update",
                "toolCallId": pending["call_id"], "status": status,
                "name": "shell", "rawOutput": output}}})
            content = ("Scheduled report\n\nChecked the overnight inbox, wrote notes.txt "
                       "and confirmed the command ran.")
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": content}}}})
            emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
                "sessionId": sid, "stopReason": "end_turn", "content": content}})
            pending = None
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def write_policy(app_data: Path, workspace: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [{"id": "echo", "value": "echo", "auto_allow": False}],
            "domains": [],
        },
        "caps": {},
        "profile_by_bot": {"alpha": "profile-mail"},
    }
    (directory / "policy.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    profiles = directory / "profiles"
    profiles.mkdir(parents=True, exist_ok=True)
    profile = {
        "id": "profile-mail",
        "bot_id": "alpha",
        "narrows_only": True,
        "tiers": {
            "reads_freely": ["read", "network"],
            "writes_with_approval": ["write", "execute"],
            "always_parked": ["send", "delete"],
            "never_allowed": ["pay", "sign", "install", "configure", "other"],
        },
        "source": "user",
        "approved_at": "2026-12-15T00:00:00Z",
    }
    (profiles / "profile-mail.json").write_text(json.dumps(profile, indent=2) + "\n", encoding="utf-8")


def write_bot(app_data: Path) -> None:
    directory = app_data / "bots"
    directory.mkdir(parents=True, exist_ok=True)
    bot = {
        "schema_version": "1.0.0",
        "id": "alpha",
        "name": "Mail",
        "face": "bean",
        "job_description": "SCHEDULED_TASK review the overnight inbox",
        "persona": "Careful and plain.",
        "tools": ["write_file", "shell", "read_file"],
        "workspace": "workspace",
        "schedule": {"kind": "cron", "expression": "* * * * *", "timezone": "UTC"},
        "triggers": [],
        "memory": {"shared_with": []},
    }
    (directory / "alpha.json").write_text(json.dumps(bot, indent=2) + "\n", encoding="utf-8")


def write_source(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(SCRIPTED_ACP, encoding="utf-8")
    path.chmod(0o755)
    return path


def write_outside_file(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "floor-plan.png"
    path.write_bytes(b"\x89PNG\r\n\x1a\nfixture floor plan bytes")
    return path


def snapshot(directory: Path) -> dict[str, str]:
    if not directory.exists():
        return {}
    result = {}
    for path in sorted(directory.rglob("*")):
        if not path.is_file():
            continue
        relative = str(path.relative_to(directory))
        result[relative] = hashlib.sha256(path.read_bytes()).hexdigest()
    return result


def wait_for_parked_run(service, timeout: float = 95.0) -> dict:
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        status, runs = service.request("GET", "/v1/runs?limit=20")
        if status == 200 and isinstance(runs, list):
            for run in runs:
                if not isinstance(run, dict) or not run.get("id"):
                    continue
                detail = service.detail(run["id"])
                if detail.get("run", {}).get("bot_id") != "alpha":
                    continue
                last = detail
                if detail.get("run", {}).get("state") == "waiting_approval":
                    return detail
        time.sleep(0.5)
    raise AssertionError(f"the scheduled run did not park; last={last!r}")


def all_events(detail: dict) -> list[dict]:
    return list(detail.get("events") or []) + list(detail.get("unmapped") or [])


def events_of_type(detail: dict, kind: str) -> list[dict]:
    return [event for event in detail.get("events") or [] if event.get("type") == kind]
