#!/usr/bin/env python3
"""Fixture seeding, policy setup, calls and load gate shared by the baseline."""

from __future__ import annotations

import hashlib
import json
import time
from pathlib import Path

import fixture_store
from perf_environment import load_state, request_json


def now_iso() -> str:
    """Return the current local ISO-like timestamp used in reports."""
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


def record_load(samples: list, phase: str, limit: float, busy_limit: float) -> dict:
    """Sample machine load, append it and abort when it exceeds the gate."""
    state = load_state()
    state["phase"] = phase
    samples.append(state)
    if state["load_per_cpu"] > limit or state["cpu_busy_fraction"] > busy_limit:
        raise RuntimeError(
            f"machine load {state['load1']} ({state['load_per_cpu']}/cpu, "
            f"busy {state['cpu_busy_fraction']}) exceeds limits at {phase}; "
            "rerun on a quieter machine"
        )
    return state


def policy_file(app_data: Path) -> None:
    """Write a minimal valid policy.json beside the fixture store."""
    workspace = app_data / "workspace"
    workspace.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 300,
        "barred_classes": ["sign"],
        "allowlists": {"paths": [], "commands": [], "domains": []},
        "caps": {},
        "profile_by_bot": {},
    }
    path = app_data / "policy" / "policy.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")


def seed_fixture(base: Path, records: int) -> dict:
    """Write a fixture store plus policy and return its manifest entry."""
    path = fixture_store.write_store(records, base)
    policy_file(base)
    data = path.read_bytes()
    return {
        "path": str(path),
        "records": records,
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "runs": records // fixture_store.RECORDS_PER_RUN,
    }


def parse_json(body: bytes):
    """Decode a response body as JSON, returning None when malformed."""
    try:
        return json.loads(body.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return None


def call(port: int, token: str, method: str, path: str, body=None, timeout: float = 180):
    """Make one measured request, raise on HTTP errors and return duration plus JSON."""
    status, elapsed, raw = request_json(port, token, method, path, timeout=timeout, body=body)
    if status >= 400:
        raise RuntimeError(f"{method} {path} -> {status}: {raw[:200]!r}")
    return elapsed, parse_json(raw)
