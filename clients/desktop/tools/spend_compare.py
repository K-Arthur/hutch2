"""Independent store-side reference for the S2.6 spend dashboard."""

from __future__ import annotations

import json
from pathlib import Path

ACTION_CLASSES = [
    "read",
    "write",
    "send",
    "pay",
    "sign",
    "delete",
    "network",
    "execute",
    "install",
    "configure",
    "other",
]


def usd_text(value: float) -> str:
    return f"${value:.8f}"


def rollup_text(total: dict) -> str:
    if total["cost_records"] == 0:
        return "No cost records"
    if total["pricing_available"]:
        return usd_text(total["spent_usd"])
    count = total["unpriced_records"]
    tokens = total["unpriced_tokens"]
    parts = ["Unknown"]
    if total.get("known_subtotal_usd") is not None:
        parts.append(f"known subtotal {usd_text(float(total['known_subtotal_usd']))}")
    if count > 0:
        record_word = "record" if count == 1 else "records"
        token_word = "token" if tokens == 1 else "tokens"
        parts.append(f"{count} unpriced {record_word} ({tokens} unpriced {token_word})")
    return " \u00b7 ".join(parts)


class Total:
    def __init__(self) -> None:
        self.pico = 0
        self.priced_tokens = 0
        self.unpriced_tokens = 0
        self.ticks = 0
        self.all_priced = True
        self.unpriced_records = 0

    def add(self, cost: dict) -> None:
        computed = cost.get("computed_usd")
        self.pico += round(float(computed) * 1_000_000_000_000) if computed is not None else 0
        self.priced_tokens += int(cost.get("priced_tokens") or 0)
        unpriced = int(cost.get("unpriced_tokens") or 0)
        self.unpriced_tokens += unpriced
        available = cost.get("pricing_available") is True
        self.ticks += 1
        self.all_priced = self.all_priced and available and unpriced == 0
        if not available or unpriced > 0:
            self.unpriced_records += 1

    def to_json(self, scope: str, scope_id: str) -> dict:
        known = self.ticks > 0 and self.all_priced
        return {
            "scope": scope,
            "scope_id": scope_id,
            "limit_usd": None,
            "spent_usd": self.pico / 1_000_000_000_000 if known else None,
            "remaining_usd": None,
            "priced_tokens": self.priced_tokens,
            "unpriced_tokens": self.unpriced_tokens,
            "pricing_available": known,
            "cost_records": self.ticks,
            "unpriced_records": self.unpriced_records,
        }


def derive_provider(cost: dict) -> str:
    endpoint = (cost.get("serving_endpoint") or "").strip()
    if endpoint:
        if "://" in endpoint:
            rest = endpoint.split("://", 1)[1]
            host = rest.split("/", 1)[0].split("?", 1)[0].split("#", 1)[0].lower()
            if host:
                return host
        return endpoint
    provider = (cost.get("provider") or "").strip()
    return provider or "unknown"


def load_records(app_data: Path) -> list[dict]:
    path = Path(app_data) / "transcript" / "events.jsonl"
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def reference_spend(records: list[dict]) -> dict:
    bot_by_run = {}
    for record in records:
        if record.get("type") == "run.started":
            bot = ((record.get("payload") or {}).get("bot_id") or "").strip()
            if record.get("run_id") and bot:
                bot_by_run[record["run_id"]] = bot
    totals = Total()
    runs: dict[str, Total] = {}
    days: dict[str, Total] = {}
    bots: dict[str, Total] = {}
    providers: dict[str, Total] = {}
    provider_fields: dict[str, set[str]] = {}
    classes = {name: Total() for name in ACTION_CLASSES}
    current_class: dict[str, str] = {}
    ordered = sorted(records, key=lambda record: int(record.get("store_seq") or 0))
    for record in ordered:
        run_id = record.get("run_id")
        kind = record.get("type")
        if kind == "approval.requested":
            action_class = (
                ((record.get("payload") or {}).get("action") or {}).get("class")
            )
            if run_id and action_class in ACTION_CLASSES:
                current_class[run_id] = action_class
            continue
        if kind != "budget.tick":
            continue
        cost = (record.get("payload") or {}).get("cost")
        if not isinstance(cost, dict):
            continue
        run_id = run_id or "unknown"
        totals.add(cost)
        runs.setdefault(run_id, Total()).add(cost)
        occurred = record.get("occurred_at") or ""
        day = occurred[:10] if len(occurred) >= 10 else (occurred or "unknown")
        days.setdefault(day, Total()).add(cost)
        bots.setdefault(bot_by_run.get(run_id, "unknown"), Total()).add(cost)
        provider = derive_provider(cost)
        providers.setdefault(provider, Total()).add(cost)
        raw_provider = (cost.get("provider") or "").strip()
        if raw_provider:
            provider_fields.setdefault(provider, set()).add(raw_provider)
        action_class = current_class.get(run_id, "other")
        classes.setdefault(action_class, Total()).add(cost)
    return {
        "totals": totals.to_json("total", "all"),
        "runs": [total.to_json("run", key) for key, total in sorted(runs.items())],
        "days": [total.to_json("day", key) for key, total in sorted(days.items())],
        "bots": [total.to_json("bot", key) for key, total in sorted(bots.items())],
        "providers": [
            {
                **total.to_json("provider", key),
                "provider_fields": sorted(provider_fields.get(key, set())),
            }
            for key, total in sorted(providers.items())
        ],
        "action_classes": {
            name: total.to_json("action_class", name) for name, total in classes.items()
        },
    }


def reference_governed(spend: dict) -> dict:
    runs = [group for group in spend["runs"] if group["cost_records"] > 0]
    if not runs:
        per_run = "No run spend recorded"
    else:
        priced = [group for group in runs if group["pricing_available"]]
        unknown = len(runs) - len(priced)
        if priced:
            highest = max(priced, key=lambda group: group["spent_usd"])
            per_run = f"Highest run: {usd_text(highest['spent_usd'])}"
            if unknown > 0:
                word = "run" if unknown == 1 else "runs"
                per_run += f" \u00b7 {unknown} {word} with unpriced records (unknown)"
        else:
            word = "run" if unknown == 1 else "runs"
            per_run = f"Unknown \u00b7 {unknown} {word} with unpriced records"
    days = [group for group in spend["days"] if group["cost_records"] > 0]
    latest = sorted(days, key=lambda group: group["scope_id"])[-1] if days else None
    per_day = (
        f"{latest['scope_id']}: {rollup_text(latest)}"
        if latest
        else "No day spend recorded"
    )
    classes = {}
    for action_class in ACTION_CLASSES:
        group = spend["action_classes"][action_class]
        classes[action_class] = (
            "No spend recorded" if group["cost_records"] == 0 else rollup_text(group)
        )
    return {"per_run_usd": per_run, "per_day_usd": per_day, **{f"class:{k}": v for k, v in classes.items()}}


def compare_total(actual: dict, expected: dict, label: str) -> None:
    for key in [
        "scope",
        "scope_id",
        "pricing_available",
        "priced_tokens",
        "unpriced_tokens",
        "cost_records",
        "unpriced_records",
    ]:
        if actual.get(key) != expected.get(key):
            raise AssertionError(f"{label}.{key}: view {actual.get(key)!r} != store {expected.get(key)!r}")
    left = actual.get("spent_usd")
    right = expected.get("spent_usd")
    if (left is None) != (right is None):
        raise AssertionError(f"{label}.spent_usd: view {left!r} != store {right!r}")
    if left is not None and abs(float(left) - float(right)) > 1e-12:
        raise AssertionError(f"{label}.spent_usd: view {left!r} != store {right!r}")


def compare_groups(actual: list[dict], expected: list[dict], scope: str) -> int:
    if len(actual) != len(expected):
        raise AssertionError(f"{scope} groups: view {len(actual)} != store {len(expected)}")
    by_id = {str(group["scope_id"]): group for group in actual}
    for reference in expected:
        group = by_id.get(str(reference["scope_id"]))
        if group is None:
            raise AssertionError(f"{scope} group {reference['scope_id']} missing from the view")
        compare_total(group, reference, f"{scope}[{reference['scope_id']}]")
        if scope == "provider" and sorted(group.get("provider_fields") or []) != sorted(
            reference.get("provider_fields") or []
        ):
            raise AssertionError(f"provider {reference['scope_id']} raw provider fields differ")
    return len(expected)


def compare_route_value(actual, expected, label: str) -> None:
    if isinstance(expected, dict):
        if not isinstance(actual, dict):
            raise AssertionError(f"{label}: view {actual!r} is not an object")
        for key, value in expected.items():
            if key not in actual:
                raise AssertionError(f"{label}.{key}: missing from desktop view")
            compare_route_value(actual[key], value, f"{label}.{key}")
        return
    if isinstance(expected, list):
        if not isinstance(actual, list) or len(actual) != len(expected):
            raise AssertionError(
                f"{label}: view has {len(actual) if isinstance(actual, list) else 'non-list'} "
                f"items, route has {len(expected)}"
            )
        for index, (left, right) in enumerate(zip(actual, expected)):
            compare_route_value(left, right, f"{label}[{index}]")
        return
    if isinstance(expected, bool) or expected is None or isinstance(expected, str):
        if actual != expected:
            raise AssertionError(f"{label}: view {actual!r} != route {expected!r}")
        return
    if isinstance(expected, (int, float)):
        if isinstance(actual, bool) or not isinstance(actual, (int, float)):
            raise AssertionError(f"{label}: view {actual!r} != route {expected!r}")
        if abs(float(actual) - float(expected)) > 1e-12:
            raise AssertionError(f"{label}: view {actual!r} != route {expected!r}")
        return
    if actual != expected:
        raise AssertionError(f"{label}: view {actual!r} != route {expected!r}")


def compare_route_view(view: dict, route: dict) -> None:
    compare_route_value(view.get("totals"), route.get("totals"), "totals")
    for scope, key in [
        ("run", "runs"),
        ("day", "days"),
        ("bot", "bots"),
        ("provider", "providers"),
    ]:
        actual = view.get(key)
        expected = route.get(key)
        if not isinstance(actual, list):
            raise AssertionError(f"{key}: view is not a list")
        if not isinstance(expected, list):
            raise AssertionError(f"{key}: route is not a list")
        if len(actual) != len(expected):
            raise AssertionError(f"{key}: view has {len(actual)} groups, route has {len(expected)}")
        actual_by_id = {str(group.get("scope_id")): group for group in actual}
        for reference in expected:
            key_id = str(reference.get("scope_id"))
            group = actual_by_id.get(key_id)
            if group is None:
                raise AssertionError(f"{scope} group {key_id} missing from desktop view")
            compare_route_value(group, reference, f"{scope}[{key_id}]")
    compare_route_value(view.get("action_classes"), route.get("action_classes"), "action_classes")


def compare_cli_rollups(view: dict, rollups: dict) -> int:
    checked = 0
    for scope, key in [("run", "runs"), ("day", "days"), ("bot", "bots")]:
        cli_groups = rollups.get(key, [])
        by_id = {str(group["scope_id"]): group for group in view[key]}
        for cli in cli_groups:
            group = by_id.get(str(cli["scope_id"]))
            if group is None:
                raise AssertionError(f"CLI {scope} rollup {cli['scope_id']} missing from the view")
            compare_total(group, {**cli, "cost_records": group["cost_records"], "unpriced_records": group["unpriced_records"]}, f"cli-{scope}[{cli['scope_id']}]")
            checked += 1
    return checked
