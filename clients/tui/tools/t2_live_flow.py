#!/usr/bin/env python3
"""Live-proof helpers shared by the T2 proof."""
from __future__ import annotations

import time
from pathlib import Path

from pty_probe import Session
from t2_live_support import receipt_events, run_detail, runs


def pending_approval(service: Serve, run_id: str) -> dict | None:
    status, value = service.request("GET", f"/v1/approvals?run_id={run_id}")
    if status != 200:
        return None
    return next(
        (item for item in value if item.get("state") == "pending"),
        None,
    )


def wait_pending(service: Serve, run_id: str, timeout: float = 20) -> dict:
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        last = pending_approval(service, run_id)
        if last:
            return last
        time.sleep(0.1)
    raise RuntimeError(f"no approval parked for {run_id}: {last}")


def wait_run(app_data: Path, previous_count: int, timeout: float = 20) -> dict:
    deadline = time.time() + timeout
    while time.time() < deadline:
        current = runs(app_data)
        if len(current) > previous_count:
            return current[0]
        time.sleep(0.1)
    raise RuntimeError("no new run appeared in the store")


def wait_run_terminal(app_data: Path, run_id: str, timeout: float = 30) -> dict:
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        detail = run_detail(app_data, run_id)
        last = detail.get("run") or {}
        if last.get("terminal"):
            return detail
        time.sleep(0.1)
    raise RuntimeError(f"run {run_id} did not end: {last}")


def send_prompt(session: Session, app_data: Path, prompt: str) -> tuple[str, dict]:
    before = len(runs(app_data))
    session.send(prompt)
    session.send("\r")
    summary = wait_run(app_data, before)
    return summary["id"], summary


def approve(service: Serve, approval_id: str, decision: str) -> tuple[int, dict]:
    return service.request(
        "POST",
        f"/v1/approvals/{approval_id}/decision",
        {"decision": decision},
    )


def rule_by_id(service: Serve, rule_id: str) -> dict | None:
    status, value = service.request("GET", "/v1/standing-rules")
    if status != 200:
        return None
    return next((item for item in value if item.get("id") == rule_id), None)


def detail_receipts(detail: dict, approval_id: str) -> list[dict]:
    values = []
    for event, receipt in receipt_events(detail):
        if receipt.get("approval_id") == approval_id:
            values.append({"event_type": event.get("type"), "receipt": receipt})
    return values


