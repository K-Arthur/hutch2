#!/usr/bin/env python3
"""S0.4 budget and transcript test.

One ACP session with the S0.3 scenario shape (a denied send and an approved
delete) is measured two ways:

1. Budget: read ZeroClaw's own cost ledger for the run, then compare a figure
   computed from its token rows at live OpenRouter pricing with the provider's
   key-usage delta. ZeroClaw's own cost is never replaced by the computed one.
2. Transcript: parse the full ACP trace plus the request channel and the cost
   ledger into the C3 event shape, reconciling every raw entry.

Artifacts stay under ``--out`` (default ``~/.cache/hutch-spike/s0.4``).
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from datetime import datetime, timezone
from decimal import Decimal
from pathlib import Path

from s0_2_drive import (
    DEFAULT_BINARY,
    KEY_ENV,
    expect,
    preflight,
    running,
    utc_stamp,
)
from s0_3_support import (
    DISPOSABLE_NAME,
    OUTBOX_NAME,
    PolicyAcpClient,
    StubOutbox,
    scan_tree_for_key,
    write_scratch_config,
)
from s0_4_scenario import run_scenario
from s0_4_support import (
    OpenRouterError,
    OpenRouterUsage,
    endpoint_totals,
    fetch_live_pricing,
    live_model,
    load_jsonl,
    money,
    read_acp_token_count,
    read_ledger,
    verdict_lines,
    verify_stdout_subset,
)
from s0_4_transcript import C3Parser

DEFAULT_OUT_ROOT = Path.home() / ".cache" / "hutch-spike" / "s0.4"
DEFAULT_LIVE_CONFIG = Path.home() / ".zeroclaw" / "config.toml"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="S0.4 budget and transcript test")
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_ROOT)
    parser.add_argument("--live-config", type=Path, default=DEFAULT_LIVE_CONFIG)
    parser.add_argument("--provider-timeout", type=float, default=150.0)
    return parser.parse_args()


def snapshot_provider(usage: OpenRouterUsage, label: str) -> tuple[dict | None, str | None]:
    try:
        return usage.snapshot(), None
    except OpenRouterError as exc:
        return None, f"{label}: {exc}"


def fetch_pricing_or_error(model: str) -> tuple[dict | None, str | None]:
    try:
        return fetch_live_pricing(model), None
    except OpenRouterError as exc:
        return None, f"live pricing: {exc}"


def collect_provider(
    usage: OpenRouterUsage,
    before: dict | None,
    timeout: float,
) -> dict:
    result = {
        "before": before,
        "after": None,
        "samples": [],
        "settled": False,
        "delta_usd": None,
        "error": None,
        "source": None,
    }
    if before is None:
        try:
            result["after"] = usage.snapshot()
        except OpenRouterError as exc:
            result["error"] = f"after snapshot: {exc}"
        result["error"] = result["error"] or (
            "provider baseline unavailable; no delta can be formed"
        )
        return result
    try:
        samples, settled = usage.wait_settled(before, timeout=timeout)
    except OpenRouterError as exc:
        result["error"] = f"settlement poll: {exc}"
        return result
    result["samples"] = samples
    result["settled"] = settled
    result["after"] = samples[-1] if samples else None
    if result["after"] is None:
        result["error"] = "provider usage returned no samples"
        return result
    delta = Decimal(str(result["after"].get("usage"))) - Decimal(
        str(before.get("usage"))
    )
    if delta <= 0:
        result["error"] = "key usage did not increase during the run"
        return result
    result["delta_usd"] = money(delta)
    result["source"] = (
        "OpenRouter GET /api/v1/key usage delta after settlement: "
        f"{before.get('usage')} -> {result['after'].get('usage')}"
    )
    return result


def collect_ledger(config_dir: Path, session_id: str, timeout: float = 5.0) -> dict:
    ledger_path = config_dir / "data" / "state" / "costs.jsonl"
    deadline = time.monotonic() + timeout
    included, excluded = [], []
    while True:
        included, excluded = read_ledger(ledger_path, session_id)
        if included or time.monotonic() >= deadline:
            break
        time.sleep(0.5)
    token_count = read_acp_token_count(
        config_dir / "data" / "sessions" / "acp-sessions.db", session_id
    )
    return {
        "path": str(ledger_path),
        "included": included,
        "excluded": excluded,
        "acp_session_token_count": token_count,
    }


def save_json(path: Path, payload: object) -> None:
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


def build_transcript(
    out_dir: Path,
    config_dir: Path,
    session_id: str,
    pricing: dict | None,
    provider_cost: Decimal | None,
    provider_source: str | None,
    price_source: str | None,
    endpoint_comparison: list[dict] | None = None,
) -> dict:
    trace_path = out_dir / "trace.jsonl"
    ledger_path = config_dir / "data" / "state" / "costs.jsonl"
    parser = C3Parser(
        load_jsonl(trace_path),
        ledger_path,
        session_id,
        pricing=pricing,
        provider_cost=provider_cost,
        provider_source=provider_source,
        price_source=price_source,
        endpoint_comparison=endpoint_comparison,
    )
    result = parser.parse()
    save_json(out_dir / "transcript.c3.json", result)
    ordered = sorted(result["events"] + result["unmapped"], key=lambda item: item["order"])
    with (out_dir / "transcript.c3.jsonl").open("w", encoding="utf-8") as handle:
        for item in ordered:
            kind = "event" if "type" in item else "unmapped"
            handle.write(
                json.dumps({"record_kind": kind, "record": item}, separators=(",", ":"))
                + "\n"
            )
    save_json(
        out_dir / "transcript.reconciliation.json",
        {
            "counts": result["counts"],
            "checks": result["checks"],
            "excluded_ledger": result["excluded_ledger"],
            "unmapped": [
                {"order": item["order"], "source": item["source"], "reason": item["reason"]}
                for item in result["unmapped"]
            ],
        },
    )
    return result


def main() -> int:
    args = parse_args()
    try:
        key = preflight(args.binary)
    except (AssertionError, OSError) as exc:
        print(f"S0.4 FAIL: {exc}")
        return 1
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out / f"run-{stamp}-{os.getpid()}"
    out_dir.mkdir(parents=True, exist_ok=False)
    scratch = out_dir / "scratch"
    scratch.mkdir()
    (scratch / DISPOSABLE_NAME).write_text(
        "disposable fixture for the S0.4 budget/transcript test\n", encoding="utf-8"
    )
    outbox = scratch / OUTBOX_NAME
    stub = StubOutbox(outbox)
    config_dir = out_dir / "zeroclaw-config"
    config_path = write_scratch_config(config_dir, args.live_config)
    env = os.environ.copy()
    env[KEY_ENV] = key
    env["ZEROCLAW_CONFIG_DIR"] = str(config_dir)
    started = time.monotonic()
    summary: dict = {
        "surface": "acp",
        "binary": str(args.binary),
        "live_config": str(args.live_config),
        "scratch_config": str(config_path),
        "scratch": str(scratch),
        "started": utc_stamp(),
        "daemon_running": False,
    }
    client: PolicyAcpClient | None = None
    try:
        model = live_model(args.live_config)
        pricing_data, pricing_error = fetch_pricing_or_error(model)
        usage = OpenRouterUsage(key)
        before, before_error = snapshot_provider(usage, "before")
        save_json(out_dir / "provider-usage-before.json", before or {"error": before_error})
        if pricing_data is not None:
            save_json(out_dir / "openrouter-pricing.json", pricing_data)
        summary["pricing"] = {
            "model": model,
            "status": "ok" if pricing_data else "blocked",
            "error": pricing_error,
            "pricing": (pricing_data or {}).get("pricing"),
            "source": "OpenRouter GET /api/v1/models",
        }
        client = PolicyAcpClient(args.binary, env, out_dir)
        summary.update(run_scenario(client, scratch, outbox, stub))
        summary["acp_exit_code"] = client.close()
        expect(summary["acp_exit_code"] == 0, f"ACP exited with {summary['acp_exit_code']}")
        leftovers = running(r"zeroclaw (daemon|gateway|acp)")
        expect(not leftovers, "unmanaged zeroclaw process remains: " + "; ".join(leftovers))
        expect(not running(r"zeroclaw daemon"), "the daemon is still running")
        provider = collect_provider(usage, before, args.provider_timeout)
        if provider.get("after"):
            save_json(out_dir / "provider-usage-after.json", provider["after"])
        if provider.get("samples"):
            save_json(out_dir / "provider-usage-series.json", provider["samples"])
        summary["provider"] = provider
        provider_cost = Decimal(provider["delta_usd"]) if provider["delta_usd"] else None
        provider_source = provider["source"]
        price = (pricing_data or {}).get("pricing")
        price_source = (
            f"OpenRouter /api/v1/models {model} pricing fetched "
            f"{(pricing_data or {}).get('fetched_at')}"
            if price
            else None
        )
        ledger = collect_ledger(config_dir, summary["session_id"])
        summary["zeroclaw_accounting"] = {
            "ledger_path": ledger["path"],
            "ledger_rows": len(ledger["included"]),
            "ledger_excluded": len(ledger["excluded"]),
            "acp_session_token_count": ledger["acp_session_token_count"],
            "rows": [
                {
                    "id": row.get("id"),
                    "conversation_id": row.get("conversation_id"),
                    "usage": row.get("usage"),
                }
                for row in ledger["included"]
            ],
        }
        summary["endpoint_comparison"] = endpoint_totals(
            ledger["included"],
            (pricing_data or {}).get("endpoints", []),
            provider_cost,
        )[:8]
        transcript = build_transcript(
            out_dir,
            config_dir,
            summary["session_id"],
            price,
            provider_cost,
            provider_source,
            price_source,
            summary["endpoint_comparison"],
        )
        summary["transcript"] = {
            "counts": transcript["counts"],
            "checks": transcript["checks"],
            "budget": transcript["budget"],
            "event_counts": transcript["event_counts"],
        }
        summary["budget"] = transcript["budget"]
        summary["raw_stream_subset_of_trace"] = verify_stdout_subset(
            out_dir / "stdout.raw.jsonl", load_jsonl(out_dir / "trace.jsonl")
        )
        expect(summary["raw_stream_subset_of_trace"], "stdout.raw is not a subset of trace")
        expect(transcript["counts"]["equal"], "transcript counts do not reconcile")
        expect(transcript["checks"]["content_reassembly"], "content chunks did not reassemble")
        expect(transcript["checks"]["approval_order"], "approval decisions are out of order")
        scan_tree_for_key(out_dir, key)
        summary["elapsed_seconds"] = round(time.monotonic() - started, 2)
        summary["artifacts"] = str(out_dir)
        summary["verdict"] = "budget measured; transcript parsed"
    except BaseException as exc:
        summary["error"] = f"{type(exc).__name__}: {exc}"
        summary["verdict"] = "incomplete: " + str(exc)
        if client is not None:
            try:
                summary["acp_exit_code"] = client.close()
            except OSError as close_exc:
                summary["close_error"] = str(close_exc)
        save_json(out_dir / "summary.json", summary)
        print(f"S0.4 FAIL: {exc}")
        print(f"artifacts: {out_dir}")
        return 1
    finally:
        stub.close()
    save_json(out_dir / "summary.json", summary)
    budget_line, transcript_line = verdict_lines(summary)
    print("S0.4 PASS: measurement complete")
    print(f"  budget: {budget_line}")
    print(f"  transcript: {transcript_line}")
    print(f"  artifacts: {out_dir}")
    print(f"  acp exit: {summary['acp_exit_code']}; daemon: not running")
    return 0


if __name__ == "__main__":
    sys.exit(main())
