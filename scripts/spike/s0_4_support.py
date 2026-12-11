#!/usr/bin/env python3
"""S0.4 support: provider usage, live pricing, ledger and shared C3 pieces.

Python 3 standard library only. No key is written to any artifact; the
OpenRouter credential is read from the keychain by the entry point and held
in memory for the key-usage snapshots.
"""

from __future__ import annotations

import json
import sqlite3
import time
import tomllib
import urllib.error
import urllib.request
from datetime import datetime, timezone
from decimal import Decimal
from pathlib import Path

SCHEMA = "c3/0.1"
ROUNDING_USD = Decimal("0.00000001")
ZERO = Decimal("0")
KEY_URL = "https://openrouter.ai/api/v1/key"
MODELS_URL = "https://openrouter.ai/api/v1/models"

EVENT_FIELDS = {
    "run.started": ["run_id", "turn", "prompt", "request_id"],
    "tool.proposed": ["run_id", "tool_call_id", "tool", "args", "status"],
    "approval.requested": ["run_id", "approval_id", "tool", "options", "summary"],
    "approval.decided": ["run_id", "approval_id", "decision", "option_id"],
    "tool.executed": ["run_id", "tool_call_id", "tool", "status", "receipt"],
    "receipt.stored": ["run_id", "receipt_id", "kind", "tool_call_id", "output"],
    "budget.tick": ["run_id", "provider", "model", "tokens", "zeroclaw"],
    "run.ended": ["run_id", "turn", "stop_reason", "content", "request_id"],
}

DECISIONS = {
    "allow-once": "approve",
    "allow-always": "approve",
    "reject-once": "deny",
}


class OpenRouterError(RuntimeError):
    pass


def utc_stamp() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def parse_ts(value: object) -> datetime:
    if not isinstance(value, str) or not value.strip():
        return datetime.min.replace(tzinfo=timezone.utc)
    text = value.strip().replace("Z", "+00:00")
    head, dot, rest = text.partition(".")
    if dot:
        digits = ""
        while rest and rest[0].isdigit():
            digits, rest = digits + rest[0], rest[1:]
        text = f"{head}.{digits[:6]}{rest}"
    try:
        return datetime.fromisoformat(text)
    except ValueError:
        return datetime.min.replace(tzinfo=timezone.utc)


def load_jsonl(path: Path) -> list[dict]:
    if not path.exists():
        return []
    entries = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            entries.append(json.loads(line))
        except json.JSONDecodeError:
            entries.append({"message": None, "raw": line})
    return entries


def is_turn_cancelled(update: dict) -> bool:
    """Detect ZeroClaw's synthetic turn-cancelled entry structurally.

    The localized marker text is deliberately not used. The synthetic entry
    needs the ``turn-cancelled-`` toolCallId prefix, ``kind=think`` and a
    completed status; a real tool merely named the same does not match.
    """
    return (
        update.get("sessionUpdate") == "tool_call"
        and update.get("name") == "turn-cancelled"
        and update.get("kind") == "think"
        and update.get("status") == "completed"
        and str(update.get("toolCallId", "")).startswith("turn-cancelled-")
    )


def compute_cost(usage: dict, pricing: dict | None) -> Decimal | None:
    if not pricing:
        return None
    input_tokens = int(usage.get("input_tokens") or 0)
    cached = min(int(usage.get("cached_input_tokens") or 0), input_tokens)
    cache_write = min(
        int(usage.get("cache_creation_input_tokens") or 0), input_tokens - cached
    )
    output = int(usage.get("output_tokens") or 0)
    prompt = Decimal(str(pricing.get("prompt", "0")))
    completion = Decimal(str(pricing.get("completion", "0")))
    cache_read = Decimal(str(pricing.get("input_cache_read", "0")))
    ordinary = input_tokens - cached - cache_write
    return (
        ordinary * prompt
        + cached * cache_read
        + cache_write * prompt
        + output * completion
    )


def money(value: Decimal | None) -> str | None:
    if value is None:
        return None
    return format(value.quantize(ROUNDING_USD), "f")


def make_event(
    kind: str, ts: str, source: dict, data: dict, session_id: str, run: dict | None
) -> dict:
    event = {
        "schema": SCHEMA,
        "event_id": f"c3-{source['stream']}-{source.get('seq', source.get('line')):04d}",
        "type": kind,
        "ts": ts,
        "session_id": session_id,
        "run_id": run["run_id"] if run else None,
        "turn": run["turn"] if run else None,
        "source": source,
        "data": data,
        "gaps": [],
    }
    for field in EVENT_FIELDS[kind]:
        if event.get(field) is None and event["data"].get(field) is None:
            event["gaps"].append(field)
    return event


def http_json(url: str, key: str | None = None, timeout: float = 20.0) -> dict:
    headers = {"Accept": "application/json"}
    if key:
        headers["Authorization"] = f"Bearer {key}"
    request = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        body = exc.read().decode("utf-8", "replace")
        try:
            message = json.loads(body).get("error", {}).get("message", body[:200])
        except json.JSONDecodeError:
            message = body[:200]
        raise OpenRouterError(f"HTTP {exc.code}: {message}") from None
    except urllib.error.URLError as exc:
        raise OpenRouterError(f"network error: {exc.reason}") from None


def sanitize_usage(payload: dict) -> dict:
    data = payload.get("data", {}) or {}
    return {
        "fetched_at": utc_stamp(),
        "label": data.get("label"),
        "is_free_tier": data.get("is_free_tier"),
        "usage": data.get("usage"),
        "usage_daily": data.get("usage_daily"),
        "usage_weekly": data.get("usage_weekly"),
        "usage_monthly": data.get("usage_monthly"),
    }


class OpenRouterUsage:
    """Provider-side key usage snapshots."""

    def __init__(self, key: str, timeout: float = 20.0):
        self.key = key
        self.timeout = timeout

    def snapshot(self) -> dict:
        return sanitize_usage(http_json(KEY_URL, key=self.key, timeout=self.timeout))

    def wait_settled(
        self,
        before: dict,
        settle_seconds: float = 45.0,
        timeout: float = 150.0,
        interval: float = 5.0,
        min_wait: float = 15.0,
    ) -> tuple[list[dict], bool]:
        """Poll until usage stops changing.

        OpenRouter's /key usage is eventually consistent: a post-run read can
        show only part of the run's cost. The stable window must reset on
        every change, or a second settlement batch is missed.
        """
        start = time.monotonic()
        last_usage = None
        stable_since = start
        samples: list[dict] = []
        settled = False
        while True:
            now = time.monotonic()
            snap = self.snapshot()
            samples.append(snap)
            usage = snap.get("usage")
            if last_usage is None or Decimal(str(usage)) != Decimal(str(last_usage)):
                stable_since = now
            last_usage = usage
            if now - start >= min_wait and now - stable_since >= settle_seconds:
                settled = True
                break
            if now - start >= timeout:
                break
            time.sleep(interval)
        return samples, settled


def fetch_live_pricing(model: str, timeout: float = 20.0) -> dict:
    payload = http_json(MODELS_URL, timeout=timeout)
    entry = next((item for item in payload.get("data", []) if item.get("id") == model), None)
    if entry is None:
        raise OpenRouterError(f"model {model!r} is absent from /api/v1/models")
    result = {
        "model": model,
        "canonical_slug": entry.get("canonical_slug"),
        "pricing": entry.get("pricing"),
        "endpoints": [],
        "endpoints_error": None,
        "fetched_at": utc_stamp(),
    }
    try:
        endpoints = http_json(f"{MODELS_URL}/{model}/endpoints", timeout=timeout)
        result["endpoints"] = endpoints.get("data", {}).get("endpoints", [])
    except OpenRouterError as exc:
        result["endpoints_error"] = str(exc)
    return result


def live_model(config_path: Path) -> str:
    config = tomllib.loads(config_path.read_text(encoding="utf-8"))
    return config["providers"]["models"]["openrouter"]["default"]["model"]


def read_ledger(path: Path, session_id: str) -> tuple[list[dict], list[dict]]:
    included, excluded = [], []
    for line_no, record in enumerate(load_jsonl(path), start=1):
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
        included.append(record)
    return included, excluded


def verify_stdout_subset(stdout_path: Path, trace: list[dict]) -> bool:
    if not stdout_path.exists():
        return False
    raw = []
    for line in stdout_path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            raw.append(json.loads(line))
        except json.JSONDecodeError:
            raw.append(line)
    inbound = []
    for entry in trace:
        if entry.get("direction") != "in":
            continue
        message = entry.get("message")
        inbound.append(message if message is not None else entry.get("raw"))
    return len(raw) == len(inbound) and all(
        left == right for left, right in zip(raw, inbound)
    )


def read_acp_token_count(db_path: Path, session_id: str) -> int | None:
    if not db_path.exists():
        return None
    try:
        with sqlite3.connect(f"file:{db_path}?mode=ro", uri=True) as connection:
            row = connection.execute(
                "select token_count from acp_sessions where session_uuid = ?",
                (session_id,),
            ).fetchone()
    except sqlite3.Error:
        return None
    return int(row[0]) if row else None


def verdict_lines(summary: dict) -> tuple[str, str]:
    budget = summary.get("budget") or {}
    if budget.get("provider_cost_usd") is None:
        budget_line = (
            "BLOCKED: no provider figure. ZeroClaw cost="
            f"${budget.get('zeroclaw_cost_usd')} (pricing_available="
            f"{budget.get('zeroclaw_pricing_available')}); computed="
            f"${budget.get('computed_cost_usd')}; provider source unavailable."
        )
    else:
        budget_line = (
            f"ZeroClaw cost=${budget.get('zeroclaw_cost_usd')} "
            f"(pricing_available={budget.get('zeroclaw_pricing_available')}, "
            f"unpriced={budget.get('zeroclaw_unpriced_tokens')} tokens); "
            f"computed=${budget.get('computed_cost_usd')}; provider="
            f"${budget.get('provider_cost_usd')}; difference="
            f"${budget.get('difference_usd')}; match_within_rounding="
            f"{budget.get('matches_within_rounding')}."
        )
        matched = (budget.get("endpoint_cross_check") or {}).get("matched")
        if matched:
            budget_line += (
                f" endpoint_cross_check={matched.get('provider_name')} "
                f"computed=${matched.get('computed_cost_usd')} "
                f"match={matched.get('matches_within_rounding')}."
            )
    counts = (summary.get("transcript") or {}).get("counts") or {}
    checks = (summary.get("transcript") or {}).get("checks") or {}
    transcript_line = (
        f"{counts.get('raw_entries')} raw = {counts.get('parsed_events')} parsed "
        f"C3 events + {counts.get('unmapped_entries')} unmapped; equal="
        f"{counts.get('equal')}; content_reassembly="
        f"{checks.get('content_reassembly')}; approval_order="
        f"{checks.get('approval_order')}."
    )
    return budget_line, transcript_line


def selftest() -> None:
    cancelled = {
        "sessionUpdate": "tool_call",
        "name": "turn-cancelled",
        "kind": "think",
        "status": "completed",
        "toolCallId": "turn-cancelled-abc",
        "content": [{"content": {"text": "[tour annule par le client]"}}],
    }
    assert is_turn_cancelled(cancelled), "translated marker must still be detected"
    impostor = dict(cancelled)
    impostor["toolCallId"] = "call_resp_123"
    assert not is_turn_cancelled(impostor), "name alone must not match"
    assert parse_ts("2026-12-11T12:26:25.673819728Z").tzinfo is not None
    assert money(Decimal("0.000000014")) == "0.00000001"
    print("S0.4 transcript selftest OK")


def endpoint_totals(
    ledger: list[dict], endpoints: list[dict], provider_cost: Decimal | None
) -> list[dict]:
    results = []
    for endpoint in endpoints:
        pricing = endpoint.get("pricing")
        if not pricing:
            continue
        total = sum(
            (
                compute_cost(record.get("usage") or {}, pricing) or ZERO
                for record in ledger
            ),
            ZERO,
        )
        difference = total - provider_cost if provider_cost is not None else None
        results.append(
            {
                "provider_name": endpoint.get("provider_name"),
                "name": endpoint.get("name"),
                "pricing": pricing,
                "computed_cost_usd": money(total),
                "difference_usd": money(difference),
                "matches_within_rounding": (
                    abs(difference) <= ROUNDING_USD if difference is not None else None
                ),
            }
        )
    results.sort(
        key=lambda item: abs(
            Decimal(item["difference_usd"]) if item["difference_usd"] else Decimal("9")
        )
    )
    return results
