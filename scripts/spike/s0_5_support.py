#!/usr/bin/env python3
"""S0.5 support: OpenCode ACP launch, isolated config, lifecycle and cleanup."""

from __future__ import annotations

import hashlib
import json
import os
import signal
import subprocess
import time
from pathlib import Path

from s0_2_drive import expect, running

EXPECTED_VERSION = "opencode v2.4.1"
DEFAULT_BINARY = Path.home() / ".opencode" / "bin" / "opencode"
KEY_ENV = "HUTCH_S0_5_OPENROUTER_KEY"
KEYCHAIN_ARGS = (
    "secret-tool",
    "lookup",
    "service",
    "hutch-s0.1",
    "provider",
    "openrouter",
)
DEFAULT_MODEL = "openrouter/deepseek/deepseek-v4.1-flash"
PROCESS_PATTERN = r"opencode (acp|serve)"


def pids(lines: list[str]) -> set[int]:
    found = set()
    for line in lines:
        head = line.strip().split(maxsplit=1)[0] if line.strip() else ""
        if head.isdigit():
            found.add(int(head))
    return found


def process_lines() -> list[str]:
    return running(PROCESS_PATTERN)


def preflight(binary: Path) -> dict:
    version = subprocess.run(
        [str(binary), "--version"], capture_output=True, text=True, check=False
    )
    expect(version.returncode == 0, f"{binary} --version exited {version.returncode}")
    expect(
        version.stdout.strip() == EXPECTED_VERSION,
        f"OpenCode is {version.stdout.strip()!r}, expected {EXPECTED_VERSION!r}",
    )
    busy = running(r"opencode acp")
    expect(not busy, "an OpenCode ACP server is already running: " + "; ".join(busy))
    preexisting = process_lines()
    key = subprocess.run(
        list(KEYCHAIN_ARGS), capture_output=True, text=True, check=False
    )
    expect(
        key.returncode == 0 and bool(key.stdout.strip()),
        "keychain lookup failed",
    )
    return {
        "version": version.stdout.strip(),
        "preexisting_processes": preexisting,
        "key": key.stdout.strip(),
    }


def write_opencode_config(
    run_dir: Path, model: str = DEFAULT_MODEL, output_limit: int = 4096
) -> Path:
    provider, model_id = model.split("/", 1)
    config_dir = run_dir / "opencode-config" / "opencode"
    config_dir.mkdir(parents=True, exist_ok=True)
    config = {
        "$schema": "https://opencode.ai/config.json",
        "model": model,
        "provider": {
            provider: {
                "options": {"apiKey": "{env:" + KEY_ENV + "}"},
                "models": {
                    model_id: {
                        "name": f"{model_id} (S0.5)",
                        "limit": {"context": 1048576, "output": output_limit},
                    }
                },
            }
        },
    }
    path = config_dir / "opencode.json"
    path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
    json.loads(path.read_text(encoding="utf-8"))
    return path


def build_env(run_dir: Path, key: str) -> dict:
    env = os.environ.copy()
    env["XDG_CONFIG_HOME"] = str(run_dir / "opencode-config")
    env["XDG_DATA_HOME"] = str(run_dir / "opencode-data")
    env["XDG_CACHE_HOME"] = str(run_dir / "opencode-cache")
    env["XDG_STATE_HOME"] = str(run_dir / "opencode-state")
    env[KEY_ENV] = key
    env["OPENCODE_DISABLE_AUTOUPDATE"] = "1"
    env["OPENCODE_DISABLE_CLAUDE_CODE"] = "1"
    env["OPENCODE_CONFIG_PROJECT_DISABLE"] = "1"
    return env


def initialize(client) -> dict:
    request_id, _ = client.send(
        "initialize", {"protocolVersion": 1, "clientCapabilities": {}}
    )
    result = client.wait_response(request_id)["message"].get("result", {})
    expect(result.get("protocolVersion") == 1, f"unexpected initialize: {result}")
    expect(
        result.get("agentInfo", {}).get("name") == "OpenCode",
        f"unexpected agentInfo: {result.get('agentInfo')}",
    )
    return result


def session_new(client, scratch: Path) -> dict:
    request_id, _ = client.send(
        "session/new", {"cwd": str(scratch), "mcpServers": []}
    )
    message = client.wait_response(request_id)["message"]
    expect("error" not in message, f"session/new error: {message.get('error')}")
    result = message.get("result", {})
    session_id = result.get("sessionId")
    expect(isinstance(session_id, str) and bool(session_id), f"session/new: {result}")
    options = {
        item.get("id"): item.get("currentValue")
        for item in result.get("configOptions", [])
    }
    return {
        "session_id": session_id,
        "model": options.get("model"),
        "mode": options.get("mode"),
        "effort": options.get("effort"),
        "config_option_ids": sorted(options),
    }


def close_session(client, session_id: str) -> dict:
    request_id, request_seq = client.send(
        "session/close", {"sessionId": session_id}
    )
    response = client.wait_response(request_id)
    message = response["message"]
    return {
        "request_seq": request_seq,
        "response_seq": response["seq"],
        "ok": "error" not in message,
        "error": message.get("error"),
        "result": message.get("result"),
    }


def run_prompt(
    client, session_id: str, prompt_text: str, state: dict, repo: Path, handler,
    timeout: float = 300.0,
) -> dict:
    notifications: list[int] = []

    def on_event(event: dict) -> None:
        message = event.get("message") or {}
        if "id" in message and isinstance(message.get("method"), str):
            handler(client, event, state, repo)
            return
        if message.get("method") == "session/update":
            notifications.append(event["seq"])

    request_id, request_seq = client.send(
        "session/prompt",
        {
            "sessionId": session_id,
            "prompt": [{"type": "text", "text": prompt_text}],
        },
    )
    response = client.wait_response(request_id, timeout=timeout, on_event=on_event)
    message = response["message"]
    result = message.get("result") or {}
    return {
        "prompt_request_seq": request_seq,
        "response_seq": response["seq"],
        "notifications": len(notifications),
        "stop_reason": result.get("stopReason"),
        "usage": result.get("usage"),
        "error": message.get("error"),
        "response_message": message,
    }


def cleanup_new_processes(pre_lines: list[str]) -> dict:
    before = pids(pre_lines)
    post = process_lines()
    new = [line for line in post if pids([line]) - before]
    killed = []
    for line in new:
        pid = next(iter(pids([line])))
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            continue
        killed.append({"pid": pid, "line": line, "signal": "SIGTERM"})
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                break
            time.sleep(0.2)
        else:
            try:
                os.kill(pid, signal.SIGKILL)
                killed[-1]["signal"] = "SIGKILL"
            except ProcessLookupError:
                pass
    return {"before": pre_lines, "after": process_lines(), "new": new, "killed": killed}


def scan_for_key(paths: list[Path], key: str) -> list[str]:
    needle = key.encode()
    hits = []
    for root in paths:
        if not root.exists():
            continue
        for path in sorted(root.rglob("*")):
            if path.is_file() and needle in path.read_bytes():
                hits.append(str(path))
    return hits


def git_output(repo: Path, *args: str) -> str:
    result = subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, text=True, check=False
    )
    return result.stdout.strip() if result.returncode == 0 else ""


def freshness(repo: Path) -> dict:
    head = git_output(repo, "rev-parse", "HEAD")
    origin_main = git_output(repo, "rev-parse", "origin/main")
    card = subprocess.run(
        ["git", "-C", str(repo), "show", "origin/main:BUILD-PLAN.md"],
        capture_output=True,
        text=True,
        check=False,
    )
    card_line = ""
    if card.returncode == 0:
        card_line = next(
            (
                line
                for line in card.stdout.splitlines()
                if line.startswith("- **S0.5 ")
            ),
            "",
        )
    return {
        "local_head": head,
        "origin_main": origin_main,
        "s0_5_card_sha256": hashlib.sha256(card_line.encode()).hexdigest(),
        "s0_5_card": card_line,
    }
