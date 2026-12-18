#!/usr/bin/env python3
"""Record template builders for the deterministic performance fixture store."""

from __future__ import annotations

import datetime
import json

BASE = datetime.datetime(2026, 12, 1, tzinfo=datetime.timezone.utc)
BOTS = ("default", "alpha", "beta", "gamma")
MODELS = (
    ("openrouter", "deepseek/deepseek-v4.1-flash-1214"),
    ("anthropic", "claude-sonnet-4.5"),
    ("openai", "gpt-5"),
)
RECORDS_PER_RUN = 20
EXPIRES = "2030-01-01T00:00:00Z"


def _at(seq: int) -> str:
    return (BASE + datetime.timedelta(seconds=seq * 30)).strftime("%Y-%m-%dT%H:%M:%SZ")


def _source(kind: str = "hutch", ref: str = "perf-fixture") -> dict:
    return {"kind": kind, "ref": ref, "seq": None, "direction": None}


def _event(seq, kind, run_id, run_seq, ts, payload, session_id=None, source=None):
    return {
        "schema_version": "1.2.0",
        "store_seq": seq,
        "event_id": f"evt-{seq:06d}",
        "run_id": run_id,
        "run_seq": run_seq,
        "session_id": session_id,
        "type": kind,
        "occurred_at": ts,
        "recorded_at": ts,
        "source": source or _source(),
        "payload": payload,
    }


def _started(run_id, bot, provider, model):
    return {
        "prompt": f"Synthetic {bot} task {run_id}: summarise the overnight notes and check the queue",
        "bot_id": bot,
        "backend": "zeroclaw",
        "provider": provider,
        "model": model,
        "routing": {"fallback_chain": [model], "fallback_index": 0, "variant": None},
        "request_id": f"req-{run_id}",
        "turn": 1,
    }


def _policy(decision_id, kind, ts):
    return {
        "approval_id": decision_id if kind == "park" else None,
        "decision": {
            "decision_id": decision_id,
            "request_id": f"policy-request-{decision_id}",
            "decision": kind,
            "reason_code": "park_new_consequential_action" if kind == "park" else "allowed_read",
            "explanation": "synthetic policy record",
            "decided_at": ts,
            "policy_version": "1.1.0",
            "matched_rule": {"kind": "permission_profile", "id": "default", "scope": None},
        },
    }


def _proposed(call_id, ts, approval_id=None):
    return {
        "tool_call_id": call_id,
        "tool_name": "write_file" if approval_id else "read_file",
        "raw_input": {"path": "notes/todo.md"},
        "status": "pending",
        "approval_id": approval_id,
        "proposed_at": ts,
    }


def _receipt(receipt_id, call_id, ts, standalone=False, approval_id=None):
    return {
        "receipt_id": receipt_id,
        "kind": "execution",
        "tool_call_id": call_id,
        "approval_id": approval_id,
        "outcome": "executed",
        "command": None,
        "target": "notes/todo.md",
        "output": "synthetic tool output",
        "output_truncated": False,
        "recorded_at": ts,
        "source_form": "standalone" if standalone else "embedded",
    }


def _executed(call_id, ts):
    return {
        "tool_call_id": call_id,
        "tool_name": "read_file",
        "status": "completed",
        "started_at": ts,
        "ended_at": ts,
        "result": {"output": "synthetic tool output", "truncated": False},
        "receipt": _receipt(f"receipt-{call_id}", call_id, ts),
    }


def _cost(cost_id, model, provider, tokens):
    price = 0.0000002
    return {
        "cost_id": cost_id,
        "basis": "hutch_computed",
        "generation_id": None,
        "serving_endpoint": "perf-fixture",
        "model": model,
        "provider": provider,
        "input_tokens": tokens,
        "output_tokens": 16,
        "cached_input_tokens": 0,
        "total_tokens": tokens + 16,
        "priced_tokens": tokens + 16,
        "unpriced_tokens": 0,
        "pricing_available": True,
        "unit_prices": {"prompt": price, "completion": price * 5, "cache_read": 0.0},
        "computed_usd": round(price * tokens, 12),
        "provider_cost_usd": None,
        "reconciliation": "unavailable",
    }


def _tick(run_id, seq, model, provider, total):
    return {
        "cost": _cost(f"cost-{run_id}-{seq}", model, provider, 200 + seq * 11),
        "run_total_usd": total,
        "session_total_usd": total,
    }


def _approval_requested(approval_id, ts):
    return {
        "approval_id": approval_id,
        "source_approval_id": f"src-{approval_id}",
        "correlated_tool_call_id": f"call-{approval_id}-write",
        "action": {"class": "write", "tool": "write_file"},
        "target": {"kind": "path", "value": "notes/todo.md"},
        "command": None,
        "summary": "path: notes/todo.md",
        "summary_truncated": False,
        "cost_so_far": {"known": True, "amount_usd": 0.0001, "basis": "hutch_computed"},
        "options": ["approve_once", "approve_class", "deny"],
        "expires_at": EXPIRES,
        "policy_reason": "park_new_consequential_action",
        "decision_id": f"policy-decision-{approval_id}-park",
        "requested_at": ts,
    }


def _approval_decided(approval_id, ts):
    return {
        "approval_id": approval_id,
        "decision": "approve_once",
        "option_id": "approve_once",
        "decided_by": "user",
        "decided_at": ts,
        "standing_rule_id": None,
    }


def _ended(run_id, ts, total):
    return {
        "stop_reason": "end_turn",
        "content": f"Synthetic completion for {run_id}.",
        "chunk_count": 1,
        "content_matches": True,
        "ended_at": ts,
        "cost_summary": {
            "run_total_usd": total,
            "priced_tokens": 340,
            "unpriced_tokens": 0,
            "pricing_available": True,
        },
        "terminal": True,
    }


def _unmapped(run_id, run_seq, seq, ts):
    return {
        "schema_version": "1.2.0",
        "store_seq": seq,
        "run_id": run_id,
        "run_seq": run_seq,
        "record_kind": "unmapped",
        "source": "hutch:acp",
        "reason": "agent_message_chunk streaming delta: no standalone C3 event type",
        "raw": {"text": f"stream delta {seq} for {run_id}"},
        "mapped": False,
        "recorded_at": ts,
    }

