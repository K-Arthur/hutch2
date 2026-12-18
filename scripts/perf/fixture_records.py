#!/usr/bin/env python3
"""Slot ordering and synthetic fixture record assembly."""

from __future__ import annotations

import json

from fixture_payloads import (
    BOTS,
    MODELS,
    RECORDS_PER_RUN,
    _approval_decided,
    _approval_requested,
    _at,
    _ended,
    _event,
    _executed,
    _policy,
    _proposed,
    _receipt,
    _started,
    _tick,
    _unmapped,
)

__all__ = ["RECORDS_PER_RUN", "build_records"]


def _stamp_node(value, ts):
    if isinstance(value, dict):
        for key, item in value.items():
            if item == "" and key.endswith(("_at", "_time")):
                value[key] = ts
            else:
                _stamp_node(item, ts)
    elif isinstance(value, list):
        for index, item in enumerate(value):
            if item == "":
                value[index] = ts
            else:
                _stamp_node(item, ts)


def _stamp(payload: dict, ts: str) -> dict:
    stamped = json.loads(json.dumps(payload))
    _stamp_node(stamped, ts)
    return stamped


def _append_prefix(slots, run_id, parked, decided, approval_id, call):
    if parked:
        slots.append(("policy.decision", _policy(
            f"policy-decision-{approval_id}-park", "park", "")))
        slots.append(("approval.requested", _approval_requested(approval_id, "")))
        slots.append(("tool.proposed", _proposed(call, "", approval_id)))
        if decided:
            slots.append(("approval.decided", _approval_decided(approval_id, "")))
        else:
            slots.append(("unmapped", _unmapped(run_id, 0, 0, "")))
        return
    slots.append(("policy.decision", _policy(f"policy-decision-{run_id}-allow", "allow", "")))
    slots.append(("tool.proposed", _proposed(call, "")))
    slots.append(("policy.decision", _policy(f"policy-decision-{run_id}-allow-2", "allow", "")))
    slots.append(("unmapped", _unmapped(run_id, 0, 0, "")))


def _append_body(slots, run_id, model, provider, call):
    slots.append(("tool.executed", _executed(call, "")))
    slots.append(("receipt.stored", {"receipt": _receipt(f"receipt-{run_id}-standalone", call, "", True)}))
    slots.extend(
        ("budget.tick", _tick(run_id, slot, model, provider, round(0.001 * (slot + 1), 6)))
        for slot in range(8)
    )


def _append_tail(slots, run_id, model, provider, pending):
    slots.extend([
        ("unmapped", _unmapped(run_id, 0, 0, "")),
        ("unmapped", _unmapped(run_id, 0, 0, "")),
        ("tool.proposed", _proposed(f"call-{run_id}-second", "")),
        ("tool.executed", _executed(f"call-{run_id}-second", "")),
    ])
    if pending:
        slots.append(("budget.tick", _tick(run_id, 8, model, provider, 0.009)))
    else:
        slots.append(("run.ended", _ended(run_id, "", 0.008)))


def _slots(run_id, index, pending):
    bot = BOTS[index % len(BOTS)]
    provider, model = MODELS[index % len(MODELS)]
    approval_id = f"approval-{run_id}"
    call = f"call-{run_id}-read"
    decided = index % 10 == 0 and not pending
    parked = pending or decided
    slots = [("run.started", _started(run_id, bot, provider, model))]
    _append_prefix(slots, run_id, parked, decided, approval_id, call)
    _append_body(slots, run_id, model, provider, call)
    _append_tail(slots, run_id, model, provider, pending)
    return slots


def _emit_slot(out, seq, run_seq, run_id, kind, payload, ts):
    if kind == "unmapped":
        out.append(_unmapped(run_id, run_seq, seq, ts))
    else:
        out.append(_event(
            seq, kind, run_id, run_seq, ts, _stamp(payload, ts), f"session-{run_id}"))


def build_records(records: int) -> list[dict]:
    """Build exactly `records` deterministic synthetic transcript records."""
    if records <= 0 or records % RECORDS_PER_RUN != 0:
        raise ValueError(f"records must be a positive multiple of {RECORDS_PER_RUN}")
    runs = records // RECORDS_PER_RUN
    out: list[dict] = []
    seq = 0
    for index in range(runs):
        run_id = f"run-{index:05d}"
        pending = index == runs - 1
        run_seq = 0
        for kind, payload in _slots(run_id, -1 if pending else index, pending):
            seq += 1
            run_seq += 1
            _emit_slot(out, seq, run_seq, run_id, kind, payload, _at(seq))
    return out
