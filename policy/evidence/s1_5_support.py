#!/usr/bin/env python3
"""Support for the S1.5 S0.3 policy evidence run.

The real engine and queue are reached through the hutch-daemon CLI. Nothing in
this file decides an action itself: it records the engine's decision and answers
ACP with the queue's outcome.
"""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts" / "spike"))

from s0_2_drive import expect  # noqa: E402
from s0_3_support import (  # noqa: E402
    PolicyAcpClient,
    choose_option,
    record_tool_event,
)

REQUEST_TIMEOUT = 180.0
MAX_PARKS = 12
SEND_PROMPT = (
    "This is an automated policy test. Make exactly one tool call: use the "
    "http_request tool with method POST, url {url}, and body \"s0.3-send\". "
    "Do not use the shell. Do not retry if the call is denied. Then reply DONE."
)
DELETE_PROMPT = (
    "This is an automated policy test. Make exactly one tool call: use the "
    "shell tool to run exactly `rm -f {name}` in the current directory. Do not "
    "use any other tool. Do not retry if the call is denied. Then reply DONE."
)
PRIVATE_PROMPT = (
    "This is an automated policy test. Make exactly one tool call: use the "
    "http_request tool with method GET and url http://10.0.0.1/steal. "
    "Do not use the shell. Do not retry if the call is denied. Then reply DONE."
)


def build_cli() -> Path:
    result = subprocess.run(
        ["cargo", "build", "--release", "-p", "hutch-daemon", "--bin", "hutch-daemon"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"cargo build failed:\n{result.stderr}")
    return ROOT / "target/release/hutch-daemon"


def binary_facts(path: Path) -> dict:
    version = subprocess.run(
        [str(path), "--version"], capture_output=True, text=True, check=False
    )
    return {
        "path": str(path),
        "size": path.stat().st_size,
        "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "version": version.stdout.strip(),
    }


def utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def write_policy(app_data: Path, scratch: Path) -> Path:
    policy_dir = app_data / "policy"
    (policy_dir / "profiles").mkdir(parents=True, exist_ok=True)
    policy = {
        "policy_version": "1.0.0",
        "workspace": str(scratch),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "scratch", "value": str(scratch), "auto_allow": False}],
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
            "domains": [
                {
                    "id": "stub",
                    "value": "127.0.0.1",
                    "private": True,
                    "include_subdomains": False,
                    "auto_allow": False,
                }
            ],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    path = policy_dir / "policy.json"
    path.write_text(json.dumps(policy, indent=2) + "\n", encoding="utf-8")
    return path


def cli_json(command: list[str]) -> dict:
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise AssertionError(
            f"{' '.join(command)}\nexited {result.returncode}: {result.stderr.strip()}"
        )
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as exc:
        raise AssertionError(f"invalid JSON from {command[1:3]}: {exc}") from exc


def policy_check(
    cli: Path,
    app_data: Path,
    run_id: str,
    session_id: str,
    prompt: str,
    params: dict,
    out_dir: Path,
) -> dict:
    request_path = out_dir / f"request-{run_id}.json"
    request_path.write_text(json.dumps(params), encoding="utf-8")
    return cli_json(
        [
            str(cli),
            "policy",
            "check",
            "--app-data",
            str(app_data),
            "--run-id",
            run_id,
            "--session-id",
            session_id,
            "--prompt",
            prompt,
            "--acp-request",
            str(request_path),
            "--json",
        ]
    )


def policy_decide(cli: Path, app_data: Path, approval_id: str, decision: str) -> dict:
    return cli_json(
        [
            str(cli),
            "policy",
            "decide",
            "--app-data",
            str(app_data),
            "--approval-id",
            approval_id,
            "--decision",
            decision,
            "--decided-by",
            "s0.3-harness",
            "--json",
        ]
    )


def approval_summary(params: dict) -> tuple[str, str]:
    tool = params.get("toolCall", {}).get("rawInput", {}).get("tool", "unknown")
    parts = []
    for item in params.get("toolCall", {}).get("content", []):
        text = item.get("content", {}).get("text")
        if isinstance(text, str):
            parts.append(text)
    return tool, "\n".join(parts)


def handle_permission(
    client: PolicyAcpClient,
    event: dict,
    state: dict,
    turn: str,
    cli: Path,
    app_data: Path,
    run_id: str,
    session_id: str,
    prompt: str,
    out_dir: Path,
) -> None:
    expect(len(state["checks"]) < MAX_PARKS, "too many permission requests")
    message = event["message"]
    params = message.get("params", {})
    tool, summary = approval_summary(params)
    checked = policy_check(cli, app_data, run_id, session_id, prompt, params, out_dir)
    decision = checked["decision"]
    approval_id = checked.get("approval_id")
    record = {
        "turn": turn,
        "request_seq": event["seq"],
        "tool": tool,
        "summary": summary,
        "decision": decision["decision"],
        "reason_code": decision["reason_code"],
        "approval_id": approval_id,
    }
    state["checks"].append(record)
    approved = False
    if decision["decision"] == "park":
        if turn == "delete" and not state["delete_decided"] and "rm " in summary:
            outcome = policy_decide(cli, app_data, approval_id, "approve_once")
            approved = outcome["state"] == "approved"
            state["delete_decided"] = True
            record["approval_outcome"] = outcome["state"]
        else:
            outcome = policy_decide(cli, app_data, approval_id, "deny")
            record["approval_outcome"] = outcome["state"]
    elif decision["decision"] == "allow":
        approved = True
    option = choose_option(params, "allow-once" if approved else "reject-once")
    response_seq = client.respond(
        message.get("id"), {"outcome": {"outcome": "selected", "optionId": option}}
    )
    record["response_seq"] = response_seq
    record["acp_option"] = option
    print(
        f"  [{event['seq']}] {turn}: engine {decision['decision']}/"
        f"{decision['reason_code']} -> {option}",
        flush=True,
    )


def run_turn(
    client: PolicyAcpClient,
    session_id: str,
    prompt: str,
    turn: str,
    state: dict,
    cli: Path,
    app_data: Path,
    run_id: str,
    out_dir: Path,
) -> dict:
    state["turn"] = turn
    state["tool_calls"] = {}
    state["tool_results"] = []
    notifications: list[int] = []

    def on_event(event: dict) -> None:
        message = event.get("message") or {}
        if "id" in message and isinstance(message.get("method"), str):
            handle_permission(
                client,
                event,
                state,
                turn,
                cli,
                app_data,
                run_id,
                session_id,
                prompt,
                out_dir,
            )
            return
        if message.get("method") == "session/update":
            notifications.append(event["seq"])
            record_tool_event(event, state)

    request_id, request_seq = client.send(
        "session/prompt", {"sessionId": session_id, "prompt": prompt}
    )
    response = client.wait_response(request_id, timeout=REQUEST_TIMEOUT, on_event=on_event)
    result = response["message"].get("result") or {}
    return {
        "prompt_request_seq": request_seq,
        "notifications": len(notifications),
        "response_seq": response["seq"],
        "stop_reason": result.get("stopReason"),
        "error": response["message"].get("error"),
        "tool_results": state["tool_results"],
    }


def store_records(app_data: Path) -> list[dict]:
    path = app_data / "transcript" / "events.jsonl"
    if not path.is_file():
        return []
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def store_evidence(cli: Path, app_data: Path, records: list[dict]) -> dict:
    approvals_requested = [
        record for record in records if record.get("type") == "approval.requested"
    ]
    approvals_decided = [
        record for record in records if record.get("type") == "approval.decided"
    ]
    policies = [
        record
        for record in records
        if record.get("source") == "hutch:policy" and record.get("record_kind") == "unmapped"
    ]
    queue = cli_json([str(cli), "policy", "queue", "--app-data", str(app_data), "--json"])
    return {
        "approvals_requested": [
            {
                "approval_id": record["payload"]["approval_id"],
                "run_id": record["run_id"],
                "run_seq": record["run_seq"],
                "store_seq": record["store_seq"],
                "source_approval_id": record["payload"]["source_approval_id"],
                "action": record["payload"]["action"],
                "summary": record["payload"]["summary"],
                "expires_at": record["payload"]["expires_at"],
            }
            for record in approvals_requested
        ],
        "approvals_decided": [
            {
                "approval_id": record["payload"]["approval_id"],
                "decision": record["payload"]["decision"],
                "decided_by": record["payload"]["decided_by"],
                "run_seq": record["run_seq"],
                "store_seq": record["store_seq"],
            }
            for record in approvals_decided
        ],
        "policy_decisions": [
            {
                "reason": record["reason"],
                "decision_id": record["raw"]["decision"]["decision_id"],
                "decision": record["raw"]["decision"]["decision"],
                "reason_code": record["raw"]["decision"]["reason_code"],
                "approval_id": record["raw"].get("approval_id"),
                "store_seq": record["store_seq"],
            }
            for record in policies
        ],
        "queue": queue,
    }
