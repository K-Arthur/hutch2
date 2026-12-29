"""Shared read helpers for the scripted channel integration checks."""

from __future__ import annotations

import json
from pathlib import Path

from channel_fixtures import wait_until
from channel_harness import Serve

PAIRED_USER = 111111
PAIRED_CHAT = 5001
UNPAIRED_USER = 222222
UNPAIRED_CHAT = 6001


def store_records(app_data: Path) -> list[dict]:
    path = app_data / "transcript" / "events.jsonl"
    if not path.exists():
        return []
    records = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            records.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return records


def channel_records(records: list[dict], reason: str | None = None) -> list[dict]:
    found = [r for r in records if r.get("record_kind") == "unmapped" and r.get("source") == "hutch:channel"]
    return [r for r in found if reason is None or r.get("reason") == reason]


def run_records(records: list[dict], run_id: str) -> list[dict]:
    return [r for r in records if r.get("run_id") == run_id]


def run_event(records: list[dict], run_id: str, kind: str) -> dict | None:
    for record in run_records(records, run_id):
        if record.get("type") == kind:
            return record
    return None


def wait_message(app_data: Path, channel: str, needle: str, action: str | None = None):
    def check_message():
        current = store_records(app_data)
        for record in channel_records(current, "channel message"):
            raw = record.get("raw") or {}
            if raw.get("channel") != channel:
                continue
            if action and raw.get("action") != action:
                continue
            if needle not in str(raw.get("message", "")):
                continue
            return record, current
        return None

    return wait_until(check_message, timeout=25)


def wait_refusal(app_data: Path, reason: str, predicate):
    def check_refusal():
        current = store_records(app_data)
        for record in channel_records(current, reason):
            if predicate(record.get("raw") or {}):
                return record, current
        return None

    return wait_until(check_refusal, timeout=25)


def wait_run_state(service: Serve, run_id: str, states: set[str], timeout: float = 25):
    def check_state():
        detail = service.detail(run_id)
        return detail if detail["run"]["state"] in states else None

    return wait_until(check_state, timeout=timeout, interval=0.1)


def wait_store_run_done(app_data: Path, run_id: str):
    def check_done():
        current = store_records(app_data)
        return run_event(current, run_id, "run.ended")

    return wait_until(check_done, timeout=25), store_records(app_data)


def assert_prompt_context(records: list[dict], run_id: str, needle: str, check) -> None:
    started = run_event(records, run_id, "run.started")
    check(started is not None, f"run {run_id} has a run.started record")
    prompt = started["payload"]["prompt"]
    check(needle in prompt, f"run {run_id} prompt carries prior job context")
    check("[New channel message]" in prompt, f"run {run_id} prompt marks the new channel message")
