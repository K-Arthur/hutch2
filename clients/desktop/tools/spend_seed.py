#!/usr/bin/env python3
"""Seed a transcript store with priced, unpriced and private cost ticks.

Used by the desktop spend route check so the shell can be compared with
`GET /v1/spend` over real channel JSON. The records follow the C3 1.2.0
envelope and the daemon store validator. The private tick has no run.started
record and carries no content fields.
"""

from __future__ import annotations

import json
from pathlib import Path

ALPHA_RUN = "run-alpha"
BETA_RUN = "run-beta"
PRIVATE_RUN = "private-secret-run-1"
SEED_SOURCE = {"kind": "hutch", "ref": "spend-seed", "seq": None, "direction": None}


def _source(kind: str = "hutch", ref: str = "spend-seed", seq=None, direction=None) -> dict:
    return {"kind": kind, "ref": ref, "seq": seq, "direction": direction}


def _event(
    seq: int,
    event_id: str,
    record_type: str,
    run_id: str,
    run_seq: int,
    occurred_at: str,
    payload: dict,
    session_id: str | None = None,
    source: dict | None = None,
) -> dict:
    return {
        "event_id": event_id,
        "schema_version": "1.2.0",
        "store_seq": seq,
        "run_id": run_id,
        "run_seq": run_seq,
        "session_id": session_id,
        "type": record_type,
        "occurred_at": occurred_at,
        "recorded_at": occurred_at,
        "source": source or SEED_SOURCE,
        "payload": payload,
    }


def _started(run_id: str, session: str, bot: str, model: str, at: str) -> dict:
    return {
        "prompt": f"Seeded {bot} task",
        "bot_id": bot,
        "backend": "zeroclaw",
        "provider": "openrouter",
        "model": model,
        "routing": {"fallback_chain": [], "fallback_index": 0, "variant": None},
        "request_id": f"req-{run_id}",
        "turn": 1,
    }


def _ended(cost_summary: dict, at: str) -> dict:
    return {
        "stop_reason": "end_turn",
        "content": "done",
        "chunk_count": 1,
        "content_matches": True,
        "ended_at": at,
        "cost_summary": cost_summary,
        "terminal": True,
    }


def _approval(at: str) -> dict:
    return {
        "approval_id": "approval-seeded-1",
        "source_approval_id": "source-1",
        "correlated_tool_call_id": None,
        "action": {"class": "write", "tool": "write_file"},
        "target": {"kind": "path", "value": "notes.txt"},
        "command": None,
        "summary": "path: notes.txt",
        "summary_truncated": False,
        "cost_so_far": {"known": True, "amount_usd": 0.0, "basis": "hutch_computed"},
        "options": ["approve_once", "deny"],
        "expires_at": "2026-12-11T23:40:00Z",
        "policy_reason": "park_new_consequential_action",
        "decision_id": "decision-seeded-1",
        "requested_at": at,
    }


def _priced_cost(cost_id: str, model: str, tokens: int, price: float) -> dict:
    return {
        "cost_id": cost_id,
        "basis": "hutch_computed",
        "generation_id": None,
        "serving_endpoint": "Sail Research",
        "model": model,
        "provider": "openrouter",
        "input_tokens": tokens,
        "output_tokens": 0,
        "cached_input_tokens": 0,
        "total_tokens": tokens,
        "priced_tokens": tokens,
        "unpriced_tokens": 0,
        "pricing_available": True,
        "unit_prices": {"prompt": price, "completion": 0.0, "cache_read": 0.0},
        "computed_usd": round(price * tokens, 12),
        "provider_cost_usd": None,
        "reconciliation": "unavailable",
    }


def _unpriced_cost(cost_id: str, model: str, tokens: int) -> dict:
    return {
        "cost_id": cost_id,
        "basis": "hutch_computed",
        "generation_id": None,
        "serving_endpoint": "Sail Research",
        "model": model,
        "provider": "openrouter",
        "input_tokens": tokens,
        "output_tokens": 0,
        "cached_input_tokens": 0,
        "total_tokens": tokens,
        "priced_tokens": 0,
        "unpriced_tokens": tokens,
        "pricing_available": False,
        "unit_prices": None,
        "computed_usd": None,
        "provider_cost_usd": None,
        "reconciliation": "unavailable",
    }


def seeded_records() -> list[dict]:
    """Return the deterministic transcript record list for the spend seed."""
    return [
        _event(
            1,
            "evt-000001",
            "run.started",
            ALPHA_RUN,
            1,
            "2026-12-11T23:30:00Z",
            _started(ALPHA_RUN, "session-run-alpha", "alpha", "model-a", "2026-12-11T23:30:00Z"),
            session_id="session-run-alpha",
        ),
        _event(
            2,
            "evt-000002",
            "approval.requested",
            ALPHA_RUN,
            2,
            "2026-12-11T23:31:00Z",
            _approval("2026-12-11T23:31:00Z"),
            session_id="session-run-alpha",
        ),
        _event(
            3,
            "evt-000003",
            "budget.tick",
            ALPHA_RUN,
            3,
            "2026-12-11T23:32:00Z",
            {
                "cost": _priced_cost("cost-alpha-1", "model-a", 3, 0.00000001),
                "run_total_usd": 0.00000003,
                "session_total_usd": 0.00000003,
            },
            session_id="session-run-alpha",
        ),
        _event(
            4,
            "evt-000004",
            "run.ended",
            ALPHA_RUN,
            4,
            "2026-12-11T23:35:00Z",
            _ended(
                {
                    "run_total_usd": 0.00000003,
                    "priced_tokens": 3,
                    "unpriced_tokens": 0,
                    "pricing_available": True,
                },
                "2026-12-11T23:35:00Z",
            ),
            session_id="session-run-alpha",
        ),
        _event(
            5,
            "evt-000005",
            "budget.tick",
            PRIVATE_RUN,
            1,
            "2026-12-11T23:45:00Z",
            {
                "cost": _priced_cost("cost-private-1", "model-a", 2, 0.00000001),
                "run_total_usd": 0.00000002,
                "session_total_usd": 0.00000002,
                "bot_id": "alpha",
            },
            source=_source("provider", "openrouter", 1, "in"),
        ),
        _event(
            6,
            "evt-000006",
            "run.started",
            BETA_RUN,
            1,
            "2026-12-12T00:30:00Z",
            _started(BETA_RUN, "session-run-beta", "beta", "model-b", "2026-12-12T00:30:00Z"),
            session_id="session-run-beta",
        ),
        _event(
            7,
            "evt-000007",
            "budget.tick",
            BETA_RUN,
            2,
            "2026-12-12T00:32:00Z",
            {
                "cost": _unpriced_cost("cost-beta-1", "model-b", 10),
                "run_total_usd": None,
                "session_total_usd": None,
            },
            session_id="session-run-beta",
        ),
        _event(
            8,
            "evt-000008",
            "run.ended",
            BETA_RUN,
            3,
            "2026-12-12T00:35:00Z",
            _ended(
                {
                    "run_total_usd": None,
                    "priced_tokens": 0,
                    "unpriced_tokens": 10,
                    "pricing_available": False,
                },
                "2026-12-12T00:35:00Z",
            ),
            session_id="session-run-beta",
        ),
    ]


def write_seeded_store(app_data: Path) -> Path:
    """Write the seeded transcript store under `app_data/transcript/events.jsonl`."""
    transcript = Path(app_data) / "transcript"
    transcript.mkdir(parents=True, exist_ok=True)
    path = transcript / "events.jsonl"
    lines = [json.dumps(record, separators=(",", ":")) for record in seeded_records()]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path
