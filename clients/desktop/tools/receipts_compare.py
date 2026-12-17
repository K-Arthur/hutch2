"""Independent store-side reference for the S2.5 Receipts honesty check."""

from __future__ import annotations

import json


def mismatch(position: int, expected, actual, message: str) -> dict:
    return {
        "position": position,
        "expected": expected,
        "actual": actual,
        "message": f"sequence position {position}: {message}",
    }


def records(detail: dict) -> list[dict]:
    return sorted(
        [*detail.get("events", []), *detail.get("unmapped", [])],
        key=lambda record: int(record.get("run_seq", 0)),
    )


def reference_kind(record: dict) -> str:
    kind = record.get("type")
    if kind:
        return {
            "run.started": "start",
            "tool.proposed": "tool-proposed",
            "approval.requested": "approval-requested",
            "approval.decided": "approval-decided",
            "tool.executed": "tool-executed",
            "receipt.stored": "receipt",
            "budget.tick": "budget-tick",
            "run.ended": "run-ended",
            "policy.decision": "policy",
        }.get(kind, "record")
    if record.get("source") == "hutch:policy":
        return "policy"
    update = ((record.get("raw") or {}).get("params") or {}).get("update") or {}
    if update.get("sessionUpdate") == "agent_message_chunk":
        return "message"
    if update.get("sessionUpdate") == "agent_thought_chunk":
        return "thought"
    return "record"


def receipt_of(record: dict) -> dict | None:
    if record.get("type") not in {"tool.executed", "receipt.stored"}:
        return None
    receipt = (record.get("payload") or {}).get("receipt")
    if isinstance(receipt, dict) and receipt.get("tool_call_id"):
        return receipt
    return None


def policy_records(detail: dict) -> list[dict]:
    """Policy decisions are mapped events in current stores and legacy unmapped
    records in older ones; both are real policy records for receipts."""
    mapped = [
        row for row in detail.get("events", []) if row.get("type") == "policy.decision"
    ]
    legacy = [
        row
        for row in detail.get("unmapped", [])
        if row.get("source") == "hutch:policy"
    ]
    return mapped + legacy


def expected_counts(detail: dict) -> dict:
    rows = records(detail)
    receipts = [receipt_of(row) for row in rows if receipt_of(row)]
    receipt_tools = {receipt["tool_call_id"] for receipt in receipts}
    tools = [row for row in rows if row.get("type") == "tool.proposed"]
    ticks = [row for row in rows if row.get("type") == "budget.tick"]
    return {
        "records": len(rows),
        "actions": len(tools),
        "approvals": len([row for row in rows if row.get("type") == "approval.requested"]),
        "policyRecords": len(policy_records(detail)),
        "receipts": len({receipt["receipt_id"] for receipt in receipts}),
        "missingReceipts": len(
            [row for row in tools if row["payload"]["tool_call_id"] not in receipt_tools]
        ),
        "costRecords": len(ticks),
        "unknownCostRecords": len(
            [
                row
                for row in ticks
                if (row.get("payload") or {}).get("cost", {}).get("pricing_available") is not True
                or (row.get("payload") or {}).get("cost", {}).get("computed_usd") is None
            ]
        ),
    }


def compare(view: dict, detail: dict) -> dict:
    rows = records(detail)
    store_sequence = [int(row.get("run_seq", 0)) for row in rows]
    view_sequence = [int(value) for value in view.get("view_sequence", [])]
    if store_sequence != view_sequence:
        index = next(
            (
                position
                for position in range(min(len(store_sequence), len(view_sequence)))
                if store_sequence[position] != view_sequence[position]
            ),
            min(len(store_sequence), len(view_sequence)),
        )
        raise AssertionError(
            json.dumps(
                mismatch(
                    index,
                    store_sequence[index] if index < len(store_sequence) else None,
                    view_sequence[index] if index < len(view_sequence) else None,
                    "the timeline sequence differs from the store",
                )
            )
        )
    by_seq: dict[int, dict] = {}
    for item in view.get("items", []):
        for seq in item.get("seqs", []):
            if seq in by_seq:
                raise AssertionError(json.dumps(mismatch(seq, None, seq, "duplicate sequence")))
            by_seq[seq] = item
    receipt_by_tool = {}
    receipt_seq_by_tool = {}
    policy_by_seq = {}
    for row in rows:
        seq = int(row.get("run_seq", 0))
        receipt = receipt_of(row)
        if receipt:
            receipt_by_tool[receipt["tool_call_id"]] = receipt
            receipt_seq_by_tool[receipt["tool_call_id"]] = seq
        if row.get("type") == "policy.decision":
            decision = (row.get("payload") or {}).get("decision")
            if decision:
                policy_by_seq[seq] = decision
        elif row.get("source") == "hutch:policy" and row.get("raw", {}).get("decision"):
            policy_by_seq[seq] = row["raw"]["decision"]
    for row in rows:
        seq = int(row.get("run_seq", 0))
        item = by_seq.get(seq)
        if item is None:
            raise AssertionError(json.dumps(mismatch(seq, reference_kind(row), None, "record missing")))
        expected = reference_kind(row)
        if item.get("kind") != expected:
            raise AssertionError(
                json.dumps(mismatch(seq, expected, item.get("kind"), "record kind differs"))
            )
        receipt = receipt_of(row)
        if receipt is not None and item.get("receipt") != receipt:
            raise AssertionError(
                json.dumps(mismatch(seq, receipt, item.get("receipt"), "receipt differs"))
            )
        if row.get("type") == "budget.tick":
            cost = (row.get("payload") or {}).get("cost")
            if item.get("cost") != cost:
                raise AssertionError(
                    json.dumps(mismatch(seq, cost, item.get("cost"), "cost record differs"))
                )
        if row.get("type") == "run.ended":
            terminal = (row.get("payload") or {}).get("cost_summary")
            if item.get("terminal_cost") != terminal:
                raise AssertionError(
                    json.dumps(mismatch(seq, terminal, item.get("terminal_cost"), "terminal cost differs"))
                )
        if row.get("type") == "tool.proposed":
            tool_id = (row.get("payload") or {}).get("tool_call_id")
            reference = receipt_by_tool.get(tool_id)
            actual = item.get("receipt_ref")
            expected_ref = (
                {"receipt_id": reference["receipt_id"], "run_seq": receipt_seq_by_tool[tool_id]}
                if reference is not None
                else None
            )
            if actual != expected_ref:
                raise AssertionError(
                    json.dumps(mismatch(seq, expected_ref, actual, "tool receipt association differs"))
                )
        if row.get("type") == "approval.requested":
            payload = row.get("payload") or {}
            decision = next(
                (
                    event.get("payload")
                    for event in detail.get("events", [])
                    if event.get("type") == "approval.decided"
                    and (event.get("payload") or {}).get("approval_id") == payload.get("approval_id")
                ),
                None,
            )
            actual = item.get("approval") or {}
            if actual.get("request") != payload or actual.get("decision") != decision:
                raise AssertionError(
                    json.dumps(
                        mismatch(
                            seq,
                            {"request": payload, "decision": decision},
                            actual,
                            "approval join differs",
                        )
                    )
                )
        if row.get("type") == "approval.decided":
            payload = row.get("payload") or {}
            request = next(
                (
                    event.get("payload")
                    for event in detail.get("events", [])
                    if event.get("type") == "approval.requested"
                    and (event.get("payload") or {}).get("approval_id") == payload.get("approval_id")
                ),
                None,
            )
            actual = item.get("approval") or {}
            if actual.get("decision") != payload or actual.get("request") != request:
                raise AssertionError(
                    json.dumps(
                        mismatch(
                            seq,
                            {"request": request, "decision": payload},
                            actual,
                            "approval decision differs",
                        )
                    )
                )
        if seq in policy_by_seq and item.get("policy") != policy_by_seq[seq]:
            raise AssertionError(
                json.dumps(mismatch(seq, policy_by_seq[seq], item.get("policy"), "policy record differs"))
            )
    run = detail["run"]
    for key, expected in [
        ("state", run.get("state")),
        ("terminal", run.get("terminal")),
        ("stop_reason", run.get("stop_reason")),
    ]:
        if view.get(key) != expected:
            raise AssertionError(
                json.dumps(mismatch(0, expected, view.get(key), f"terminal {key} differs"))
            )
    summary = view.get("summary") or {}
    if summary.get("total") != run.get("cost"):
        raise AssertionError(
            json.dumps(mismatch(0, run.get("cost"), summary.get("total"), "run total differs"))
        )
    counts = expected_counts(detail)
    for key, expected in counts.items():
        if summary.get(key) != expected:
            raise AssertionError(
                json.dumps(mismatch(0, expected, summary.get(key), f"summary {key} differs"))
            )
    return {
        "run_id": run["id"],
        "state": run["state"],
        "terminal": run.get("terminal"),
        "stop_reason": run.get("stop_reason"),
        "records": len(rows),
        "sequence": store_sequence,
        "view_sequence": view_sequence,
        "total": run.get("cost"),
        "receipts": counts["receipts"],
        "missing_receipts": counts["missingReceipts"],
        "cost_records": counts["costRecords"],
        "unknown_cost_records": counts["unknownCostRecords"],
        "view_summary": view.get("summary"),
        "replay": view.get("replay"),
        "selftest_steps": view.get("selftest_steps"),
        "synthetic": view.get("synthetic"),
        "receipt_kinds": sorted(
            {receipt["kind"] for receipt in (receipt_of(row) for row in rows) if receipt}
        ),
        "passes": True,
    }
