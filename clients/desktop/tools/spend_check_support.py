"""Harness helpers for the S2.6 spend dashboard check."""

from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

from channel_harness import DAEMON, Serve
from shell_harness import ROOT, SHELL


def cli_json(args: list[str]) -> dict:
    completed = subprocess.run(args, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} exited {completed.returncode}: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def shell_selftest(
    service: Serve,
    app_data: Path,
    name: str,
    extra_env: dict[str, str] | None = None,
    timeout: float = 180,
) -> dict:
    env = os.environ.copy()
    env["HUTCH_APP_DATA"] = str(app_data)
    env["HUTCH_DAEMON_URL"] = f"http://127.0.0.1:{service.port}"
    env["HUTCH_CHANNEL_TOKEN"] = service.token
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    if extra_env:
        env.update(extra_env)
    try:
        completed = subprocess.run(
            [str(SHELL), "--selftest", name, "--app-data", str(app_data)],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"selftest {name} timed out") from error
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            value["exit_code"] = completed.returncode
            return value
    raise RuntimeError(
        f"selftest {name} produced no report; stdout tail: {completed.stdout[-1200:]} "
        f"stderr tail: {completed.stderr[-1200:]}"
    )


def write_policy(app_data: Path, scratch: Path, caps: dict) -> tuple[Path, dict]:
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.0.0",
        "workspace": str(scratch),
        "park_ttl_seconds": 60,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(scratch), "auto_allow": True}],
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
        },
        "caps": caps,
    }
    path = directory / "policy.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return path, document


def write_permission(path: Path, run: dict) -> Path:
    params = {
        "sessionId": run["session_id"],
        "options": [
            {"kind": "allow_once", "optionId": "allow-once"},
            {"kind": "reject_once", "optionId": "reject-once"},
        ],
        "toolCall": {
            "toolCallId": "approval-cap",
            "rawInput": {"tool": "write_file"},
            "content": [{"content": {"text": "path: notes.txt"}}],
        },
    }
    path.write_text(json.dumps(params), encoding="utf-8")
    return path


def policy_check(app_data: Path, run: dict, request_path: Path) -> dict:
    output = cli_json(
        [
            str(DAEMON),
            "policy",
            "check",
            "--app-data",
            str(app_data),
            "--run-id",
            run["id"],
            "--session-id",
            run["session_id"],
            "--prompt",
            "spend dashboard cap loop",
            "--acp-request",
            str(request_path),
            "--json",
        ]
    )
    return output["decision"]


def store_policy_decisions(app_data: Path, run_id: str) -> list[dict]:
    detail = cli_json([str(DAEMON), "run", "--run-id", run_id, "--app-data", str(app_data), "--json"])
    decisions = []
    for event in detail.get("events", []):
        if event.get("type") != "policy.decision":
            continue
        decision = (event.get("payload") or {}).get("decision")
        if isinstance(decision, dict):
            decisions.append(
                {
                    "seq": event.get("store_seq"),
                    "run_seq": event.get("run_seq"),
                    "decision": decision,
                }
            )
    for record in detail.get("unmapped", []):
        if record.get("source") != "hutch:policy":
            continue
        decision = (record.get("raw") or {}).get("decision")
        if isinstance(decision, dict):
            decisions.append({"seq": record.get("seq"), "decision": decision})
    return decisions
