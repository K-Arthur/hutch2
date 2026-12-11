#!/usr/bin/env python3
"""Map ZeroClaw cost-ledger rows to C3 budget.tick events and verify spend.

ZeroClaw writes one row per accepted LLM call to
``<data_dir>/state/costs.jsonl``. Each row becomes one budget.tick. The final
tick carries the session total plus the provider-side figure, if one was
reachable. A computed figure is never labelled as ZeroClaw's own accounting.
"""

from __future__ import annotations

from datetime import datetime, timezone
from decimal import Decimal

from s0_4_support import (
    EVENT_FIELDS,
    ROUNDING_USD,
    SCHEMA,
    ZERO,
    compute_cost,
    load_jsonl,
    make_event,
    money,
    parse_ts,
    utc_stamp,
)


def run_for_ts(runs: list[dict], ts: str) -> dict | None:
    moment = parse_ts(ts)
    for run in runs:
        start = parse_ts(run.get("started_ts"))
        end = parse_ts(run["ended_ts"]) if run.get("ended_ts") else None
        if end is None or start <= moment <= end:
            return run
    return None


def tick_data(record: dict, run: dict | None, pricing: dict | None, price_source: str):
    usage = record.get("usage") or {}
    cost = compute_cost(usage, pricing)
    return {
        "run_id": run["run_id"] if run else None,
        "provider": "openrouter.default",
        "model": usage.get("model"),
        "tokens": {
            "input": int(usage.get("input_tokens") or 0),
            "output": int(usage.get("output_tokens") or 0),
            "cached_input": int(usage.get("cached_input_tokens") or 0),
            "cache_creation_input": int(
                usage.get("cache_creation_input_tokens") or 0
            ),
            "total": int(usage.get("total_tokens") or 0),
        },
        "zeroclaw": {
            "cost_usd": usage.get("cost_usd"),
            "pricing_available": usage.get("pricing_available"),
            "unpriced_tokens": usage.get("unpriced_tokens"),
        },
        "computed_cost_usd": money(cost),
        "computed_cost_source": price_source if cost is not None else None,
        "attribution": "run-window" if run else "session-no-window",
        "ledger_conversation_id": record.get("conversation_id"),
    }


def summarize(
    ticks: list[dict],
    provider_cost: Decimal | None,
    provider_source: str | None,
    price_source: str | None,
) -> dict:
    if not ticks:
        return {
            "ticks": 0,
            "zeroclaw_cost_usd": None,
            "computed_cost_usd": None,
            "provider_cost_usd": money(provider_cost),
            "provider_source": provider_source,
            "verdict": "no ZeroClaw ledger entry exists for this run",
        }
    zeroclaw = sum(
        (Decimal(str(tick["data"]["zeroclaw"]["cost_usd"])) for tick in ticks),
        ZERO,
    )
    computed_values = [
        Decimal(tick["data"]["computed_cost_usd"])
        for tick in ticks
        if tick["data"]["computed_cost_usd"] is not None
    ]
    computed = sum(computed_values, ZERO) if computed_values else None
    difference = (
        computed - provider_cost
        if computed is not None and provider_cost is not None
        else None
    )
    tolerance = ROUNDING_USD * (len(ticks) + 1)
    matches = abs(difference) <= tolerance if difference is not None else None
    strict = abs(difference) <= ROUNDING_USD if difference is not None else None
    return {
        "ticks": len(ticks),
        "zeroclaw_cost_usd": money(zeroclaw),
        "zeroclaw_pricing_available": all(
            bool(tick["data"]["zeroclaw"]["pricing_available"]) for tick in ticks
        ),
        "zeroclaw_unpriced_tokens": sum(
            int(tick["data"]["zeroclaw"]["unpriced_tokens"] or 0) for tick in ticks
        ),
        "zeroclaw_total_tokens": sum(
            int(tick["data"]["tokens"]["total"] or 0) for tick in ticks
        ),
        "computed_cost_usd": money(computed),
        "computed_cost_source": price_source,
        "provider_cost_usd": money(provider_cost),
        "provider_source": provider_source,
        "difference_usd": money(difference),
        "matches_within_rounding": matches,
        "matches_strict_one_unit": strict,
        "rounding_unit_usd": format(ROUNDING_USD, "f"),
        "tolerance_usd": format(tolerance, "f"),
        "note": "computed is derived from ZeroClaw token rows and live pricing; "
        "it is not ZeroClaw's own cost accounting",
    }


def build_budget(
    ledger_path,
    session_id: str,
    runs: list[dict],
    pricing: dict | None,
    provider_cost: Decimal | None,
    provider_source: str | None,
    price_source: str | None,
    endpoint_comparison: list[dict] | None = None,
) -> tuple[list[dict], list[dict], dict]:
    outcomes, excluded, ticks = [], [], []
    for line_no, record in enumerate(load_jsonl(ledger_path), start=1):
        conversation = record.get("conversation_id")
        tracker = record.get("session_id")
        if session_id and session_id not in {conversation, tracker}:
            excluded.append(
                {
                    "line": line_no,
                    "reason": "ledger row belongs to a different conversation/session",
                    "record": record,
                }
            )
            continue
        usage = record.get("usage") or {}
        ts = usage.get("timestamp") or ""
        run = run_for_ts(runs, ts)
        event = make_event(
            "budget.tick",
            ts,
            {"stream": "zeroclaw.costs", "line": line_no, "id": record.get("id")},
            tick_data(record, run, pricing, price_source or "unavailable"),
            session_id,
            run,
        )
        outcomes.append({"record_kind": "event", "_ts": parse_ts(ts), "record": event})
        ticks.append(event)
    summary = summarize(ticks, provider_cost, provider_source, price_source)
    endpoints = endpoint_comparison or []
    matched = next(
        (item for item in endpoints if item.get("matches_within_rounding")), None
    )
    summary["endpoint_cross_check"] = {
        "matched": matched,
        "closest": endpoints[0] if endpoints else None,
        "note": "endpoint pricing is a cross-check against the provider delta; "
        "ZeroClaw does not expose which endpoint served the call",
    }
    summary["generated_at"] = utc_stamp()
    if ticks:
        ticks[-1]["data"]["session_total"] = summary
    return outcomes, excluded, summary


def approval_order_ok(events: list[dict]) -> bool:
    positions = {
        event["data"].get("approval_id"): event["order"]
        for event in events
        if event["type"] == "approval.requested"
    }
    for event in events:
        if event["type"] == "approval.decided":
            requested = positions.get(event["data"].get("approval_id"))
            if requested is None or requested > event["order"]:
                return False
    return True


def assemble_result(
    events: list[dict],
    unmapped: list[dict],
    trace_count: int,
    ledger_count: int,
    session_id: str,
    budget: dict,
    runs: list[dict],
    excluded_ledger: list[dict],
) -> dict:
    raw_total = trace_count + ledger_count
    checks = {
        "counts_reconcile": len(events) + len(unmapped) == raw_total,
        "content_reassembly": all(
            event["data"].get("content_matches", True)
            for event in events
            if event["type"] == "run.ended"
        ),
        "approval_order": approval_order_ok(events),
    }
    return {
        "schema": SCHEMA,
        "session_id": session_id,
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "event_fields": EVENT_FIELDS,
        "counts": {
            "raw_entries": raw_total,
            "trace_entries": trace_count,
            "ledger_entries": ledger_count,
            "parsed_events": len(events),
            "unmapped_entries": len(unmapped),
            "parsed_plus_unmapped": len(events) + len(unmapped),
            "equal": len(events) + len(unmapped) == raw_total,
        },
        "event_counts": {
            kind: sum(1 for event in events if event["type"] == kind)
            for kind in EVENT_FIELDS
        },
        "runs": runs,
        "events": events,
        "unmapped": unmapped,
        "excluded_ledger": excluded_ledger,
        "budget": budget,
        "checks": checks,
    }
