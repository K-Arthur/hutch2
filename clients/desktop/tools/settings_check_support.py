"""Shared helpers for the S2.8 settings and data-control checks."""

from __future__ import annotations

import json
import os
import subprocess
import time
from pathlib import Path

from channel_harness import DAEMON, ROOT
from shell_harness import SHELL

MODEL = "deepseek/deepseek-v4.1-flash-1214"
ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def selftest(name: str, app_data: Path, extra_env: dict[str, str], timeout: int = 300) -> dict:
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    env["HUTCH_APP_DATA"] = str(app_data)
    env.setdefault("HUTCH_NO_DAEMON_SPAWN", "1")
    env.setdefault("HUTCH_DAEMON_BIN", str(DAEMON))
    env.update(extra_env)
    completed = subprocess.run(
        [str(SHELL), "--selftest", name, "--app-data", str(app_data)],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            value["exit_code"] = completed.returncode
            return value
    raise RuntimeError(
        f"selftest {name} produced no report; stdout tail: {completed.stdout[-1600:]} "
        f"stderr tail: {completed.stderr[-1600:]}"
    )


def keychain_args(service: str, provider: str, bot: str | None = None) -> list[str]:
    args = ["service", service, "provider", provider]
    if bot:
        args.extend(["bot", bot])
    return args


def keychain_store(service: str, provider: str, secret: str, bot: str | None = None) -> None:
    subprocess.run(
        ["secret-tool", "store", "--label", "Hutch S2.8 isolated test key", *keychain_args(service, provider, bot)],
        input=secret + "\n",
        text=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
    )


def keychain_lookup(service: str, provider: str, bot: str | None = None) -> str:
    completed = subprocess.run(
        ["secret-tool", "lookup", *keychain_args(service, provider, bot)],
        capture_output=True,
        text=True,
        check=False,
    )
    return completed.stdout.strip() if completed.returncode == 0 else ""


def keychain_clear(service: str, provider: str, bot: str | None = None) -> None:
    subprocess.run(
        ["secret-tool", "clear", *keychain_args(service, provider, bot)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )


def clear_service(service: str) -> None:
    subprocess.run(
        ["secret-tool", "clear", "service", service],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )


def write_json(path: Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def write_bot(app_data: Path, bot_id: str, name: str, shared_with: list[str], workspace: Path) -> None:
    write_json(
        app_data / "bots" / f"{bot_id}.json",
        {
            "schema_version": "1.0.0",
            "id": bot_id,
            "name": name,
            "face": "orb",
            "job_description": f"{name} test assistant",
            "persona": "Careful and local.",
            "tools": ["read_file"],
            "workspace": str(workspace),
            "schedule": {"kind": "manual"},
            "memory": {"shared_with": shared_with},
        },
    )


def seed_settings_store(app_data: Path, workspace: Path, service: str, sentinel: str) -> None:
    (app_data / "memory" / "bots").mkdir(parents=True, exist_ok=True)
    (app_data / "memory" / "about-you.md").write_text(
        "# About You\n\nI prefer short answers and local files.\n", encoding="utf-8"
    )
    (app_data / "memory" / "bots" / "research.md").write_text(
        "# Research memory\n\nChecked the lamp sources.\n", encoding="utf-8"
    )
    (app_data / "memory" / "bots" / "mail.md").write_text(
        "# Mail memory\n\nDrafts stay short.\n", encoding="utf-8"
    )
    write_bot(app_data, "research", "Research", ["mail"], workspace)
    write_bot(app_data, "mail", "Mail", [], workspace)
    write_json(
        app_data / "policy" / "policy.json",
        {
            "policy_version": "1.1.0",
            "workspace": str(workspace),
            "park_ttl_seconds": 300,
            "barred_classes": ["sign"],
            "allowlists": {
                "paths": [
                    {
                        "id": "workspace",
                        "value": str(workspace),
                        "classes": ["read", "write"],
                        "auto_allow": False,
                    }
                ]
            },
            "caps": {},
            "profile_by_bot": {},
        },
    )
    write_json(
        app_data / "router.json",
        {
            "contract_version": "1.0.0",
            "provider_order": ["openrouter"],
            "difficulty_rules": [],
            "bots": {"default": {"sticky": True, "provider": "openrouter", "model": MODEL}},
            "pinned_notes": {},
        },
    )
    write_json(
        app_data / "providers" / "openrouter.json",
        {
            "contract_version": "1.0.0",
            "provider": {
                "id": "openrouter",
                "kind": "openrouter",
                "display_name": "OpenRouter",
                "api_base": "https://openrouter.ai/api/v1",
                "auth": {"method": "api_key", "credential_ref": f"keychain:{service}/openrouter"},
            },
            "fetched_at": "2026-12-15T00:00:00Z",
            "models": [{"id": MODEL}],
            "routing": {},
            "fallbacks": [],
            "variants": {},
            "zdr": {},
            "bot_keys": [
                {
                    "bot_id": "default",
                    "key_ref": f"keychain:{service}/openrouter/default",
                    "provider_spend_limit_usd": 2.0,
                    "limit_enforced_by": "provider",
                    "hutch_cap_usd": 0.5,
                }
            ],
        },
    )
    write_json(
        app_data / "desktop" / "onboarding.json",
        {"completed_at": 1, "provider": "openrouter", "model": MODEL, "test_run_id": "run-test"},
    )
    write_json(app_data / "desktop" / "approvals-settings.json", {"batch_low_risk": True})
    keychain_store(service, "openrouter", sentinel)
    keychain_store(service, "openrouter", sentinel + "-bot", bot="default")


def scan_tree(root: Path, needle: str) -> list[str]:
    hits = []
    if not needle:
        return hits
    needle_bytes = needle.encode()
    for path in root.rglob("*"):
        if not path.is_file() or path.stat().st_size > 8_000_000:
            continue
        try:
            if needle_bytes in path.read_bytes():
                hits.append(str(path))
        except OSError:
            continue
    return hits


def fresh_service(prefix: str) -> str:
    return f"{prefix}-{os.getpid()}-{int(time.time() * 1000)}"


def leftover_processes(paths: list[Path]) -> list[int]:
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        if pid == os.getpid():
            continue
        try:
            cmdline = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
            environ = (entry / "environ").read_bytes().replace(b"\0", b"\n").decode(errors="replace")
        except OSError:
            continue
        if any(str(path) in cmdline for path in paths) or any(
            f"HUTCH_APP_DATA={path}" in environ for path in paths
        ):
            found.append(pid)
    return sorted(set(found))
