#!/usr/bin/env python3
"""Scripted ACP source and config writers for the S2.12 channel proof."""

from __future__ import annotations

import json
import time
from pathlib import Path

from channel_mail_fixture import MailFixture
from channel_telegram_fixture import TelegramFixture
from private_chat_fixtures import model_json, provider_record

__all__ = [
    "MailFixture",
    "TelegramFixture",
    "SCRIPTED_ACP",
    "write_channel_config",
    "write_live_provider",
    "write_policy",
    "write_scripted_acp",
    "wait_until",
]

SCRIPTED_ACP = r'''#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("s2.12-scripted-acp")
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
        if "APPROVAL_DELETE" in text:
            tool = "shell"
            raw = {"tool": "shell", "command": "rm -f disposable.txt"}
            summary = "command: rm -f disposable.txt"
            call_id = "call-%d" % count
            perm_id = "perm-%d" % count
            pending = {"sid": sid, "prompt_id": request_id, "perm_id": perm_id,
                       "call_id": call_id, "tool": tool}
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "tool_call",
                "toolCallId": call_id, "name": tool, "title": "Action",
                "rawInput": raw, "status": "pending", "kind": "execute",
                "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
            emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
                  "params": {"sessionId": sid,
                  "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                              {"optionId": "reject-once"}],
                  "toolCall": {"toolCallId": "approval-%d" % count, "name": tool,
                  "title": "Action", "kind": "execute", "status": "pending",
                  "rawInput": raw,
                  "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        else:
            emit({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "Finished the task."}}}})
            emit({"jsonrpc": "2.0", "id": request_id, "result": {
                "sessionId": sid, "stopReason": "end_turn", "content": "Finished the task."}})
    elif method is None and pending and request_id == pending["perm_id"]:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        allowed = outcome in ("allow-once", "allow-always")
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": pending["sid"], "update": {"sessionUpdate": "tool_call_update",
            "toolCallId": pending["call_id"], "status": "completed" if allowed else "failed",
            "name": pending["tool"], "rawOutput": "ok" if allowed else "Denied by user"}}})
        emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
            "sessionId": pending["sid"], "stopReason": "end_turn", "content": "done"}})
        pending = None
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
        if pending:
            emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
                "sessionId": pending["sid"], "stopReason": "cancelled", "content": "stopped"}})
            pending = None
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def write_channel_config(app_data: Path, telegram_port: int, mail: MailFixture,
                         token_env: str, password_env: str) -> None:
    directory = app_data / "channels"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "version": 2,
        "telegram": {
            "enabled": True,
            "api_base_url": f"http://127.0.0.1:{telegram_port}",
            "credential_ref": f"env:{token_env}",
            "paired_user_id": "111111",
            "chat_id": "5001",
            "approval_alerts": True,
            "poll_timeout_secs": 0,
        },
        "email": {
            "enabled": True,
            "imap_host": "127.0.0.1",
            "imap_port": mail.imap_port,
            "imap_tls": False,
            "folder": "INBOX",
            "username": "paired@example.com",
            "password_ref": f"env:{password_env}",
            "smtp_host": "127.0.0.1",
            "smtp_port": mail.smtp_port,
            "smtp_tls": False,
            "from_address": "paired@example.com",
            "paired_address": "paired@example.com",
            "poll_interval_ms": 150,
        },
    }
    (directory / "config.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")


LIVE_MODEL = "deepseek/deepseek-v4.1-flash-1214"
KEY_ENV = "ZEROCLAW_providers__models__openrouter__default__api_key"


def write_json(path: Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def write_live_provider(app_data: Path, model: str = LIVE_MODEL) -> None:
    """Seed the daemon's OpenRouter provider route so the live engine calls
    through the provider proxy. The key stays in the service environment."""
    cloud = provider_record(
        "openrouter",
        "OpenRouter",
        "openrouter",
        "https://openrouter.ai/api/v1",
        f"env:{KEY_ENV}",
        model_json(model, "balanced", False),
    )
    cloud["provider"]["auth"] = {"method": "api_key", "credential_ref": f"env:{KEY_ENV}"}
    write_json(app_data / "providers" / "openrouter.json", cloud)
    write_json(
        app_data / "router.json",
        {
            "contract_version": "1.0.0",
            "provider_order": ["openrouter"],
            "difficulty_rules": [
                {
                    "id": "standard-balanced",
                    "difficulty": "standard",
                    "tier": "balanced",
                    "provider": None,
                    "model": None,
                    "reason": "The live check pins one OpenRouter model.",
                }
            ],
            "bots": {"default": {"sticky": True, "provider": "openrouter", "model": model}},
            "pinned_notes": {},
        },
    )


def write_policy(app_data: Path, workspace: Path) -> Path:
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
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
            "domains": [],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    path = directory / "policy.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return path


def write_scripted_acp(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(SCRIPTED_ACP, encoding="utf-8")
    path.chmod(0o755)
    return path


def wait_until(check, timeout: float = 20.0, interval: float = 0.1):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        last = check()
        if last:
            return last
        time.sleep(interval)
    raise AssertionError(f"condition not reached; last={last!r}")
