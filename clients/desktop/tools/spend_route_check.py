#!/usr/bin/env python3
"""Desktop spend surface checks against the seeded GET /v1/spend route."""

from __future__ import annotations

import json
from pathlib import Path

from channel_harness import ROOT, Serve, fresh_dir, survivors
from private_chat_support import selftest_with_shots
from shell_harness import ui_selftest
from spend_check_support import write_policy
from spend_compare import compare_route_view, reference_governed, rollup_text
from spend_seed import ALPHA_RUN, BETA_RUN, PRIVATE_RUN, write_seeded_store

SPEND_SHOTS = ROOT / "clients" / "desktop" / "design" / "evidence" / "spend"


def rollup_kind(group: dict) -> str:
    """Mirror the shell's bucket kind rule."""
    if int(group.get("cost_records") or 0) == 0:
        return "empty"
    if group.get("pricing_available") is True and group.get("spent_usd") is not None:
        return "known"
    return "unknown"


def clear_markers(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    for suffix in ("ready", "go"):
        for path in directory.glob(f"*.{suffix}"):
            path.unlink()


def verify_shot(name: str, shots: list[str], check) -> dict:
    path = SPEND_SHOTS / f"{name}.png"
    check(str(path) in shots, f"screenshot handshake ran for {name}")
    check(path.is_file(), f"screenshot {name}.png exists")
    data = path.read_bytes() if path.is_file() else b""
    check(data.startswith(b"\x89PNG\r\n\x1a\n"), f"{name}.png is a PNG")
    check(len(data) > 5000, f"{name}.png has visible content ({len(data)} bytes)")
    return {
        "name": name,
        "path": str(path.relative_to(ROOT)),
        "bytes": len(data),
    }


def check_rendered_groups(route: dict, details: dict, check) -> None:
    rendered = details.get("groups") or {}
    for key in ("bots", "providers", "days", "runs"):
        rows = {str(row.get("scope_id")): row for row in rendered.get(key) or []}
        for group in route.get(key) or []:
            scope_id = str(group.get("scope_id"))
            row = rows.get(scope_id)
            check(row is not None, f"{key} {scope_id} rendered in the spend surface")
            if row is None:
                continue
            check(
                row.get("text") == rollup_text(group),
                f"{key} {scope_id} text {row.get('text')!r} matches route {rollup_text(group)!r}",
            )
            check(
                row.get("kind") == rollup_kind(group),
                f"{key} {scope_id} kind {row.get('kind')!r} matches route {rollup_kind(group)!r}",
            )


def check_private_and_unknown(route: dict, details: dict, check) -> None:
    totals = route.get("totals") or {}
    check(int(totals.get("cost_records") or 0) == 3, "route totals count all three ticks")
    check(totals.get("pricing_available") is False and totals.get("spent_usd") is None, "route totals stay unknown")
    check(
        abs(float(totals.get("known_subtotal_usd") or 0) - 0.00000005) < 1e-12,
        "route totals include the private priced subtotal",
    )
    runs = route.get("runs") or []
    run_ids = {str(group.get("scope_id")) for group in runs}
    check(run_ids == {ALPHA_RUN, BETA_RUN}, f"route runs are the public runs only: {run_ids}")
    check(PRIVATE_RUN not in json.dumps(route), "route carries no private run id")
    raw_text = json.dumps(details.get("raw") or {})
    check(PRIVATE_RUN not in raw_text, "desktop spend view carries no private run id")
    check(
        [str(row.get("scope_id")) for row in details.get("groups", {}).get("runs", [])] == [ALPHA_RUN, BETA_RUN],
        "rendered run list is the public runs only",
    )
    total = details.get("total") or {}
    check(total.get("text") == rollup_text(totals), "rendered total text equals route totals text")
    check(total.get("kind") == "unknown", "rendered total is marked unknown")
    check(
        abs(float(total.get("known_subtotal") or 0) - 0.00000005) < 1e-12,
        "rendered total carries the route known subtotal",
    )
    days = {str(row.get("scope_id")): row for row in details.get("groups", {}).get("days", [])}
    beta_day = days.get("2026-12-12") or {}
    check(beta_day.get("kind") == "unknown", "unpriced day is rendered unknown")
    beta_text = str(beta_day.get("text") or "")
    check(beta_text.startswith("Unknown"), f"unpriced day leads with Unknown: {beta_text}")
    check("known subtotal" in beta_text, f"unpriced day shows its known subtotal: {beta_text}")
    check("1 unpriced record" in beta_text, f"unpriced day counts its unpriced record: {beta_text}")
    check(beta_text != "$0.00000000", "unpriced day is not rendered as zero")
    providers = {str(row.get("scope_id")): row for row in details.get("groups", {}).get("providers", [])}
    sail = providers.get("Sail Research") or {}
    check(
        sail.get("text") == rollup_text(route["providers"][0]),
        "mixed provider row matches the route unknown text",
    )
    check(
        "known subtotal $0.00000005" in str(sail.get("text") or ""),
        "mixed provider row shows its known subtotal",
    )
    bots = {str(row.get("scope_id")): row for row in details.get("groups", {}).get("bots", [])}
    alpha = bots.get("alpha") or {}
    check(alpha.get("text") == "$0.00000005", f"alpha bot includes private cost: {alpha.get('text')}")
    governed = details.get("caps", {}).get("current", {})
    classes = route.get("action_classes") or {}
    for action_class, group in classes.items():
        key = f"class:{action_class}"
        expected_text = (
            "No spend recorded"
            if int(group.get("cost_records") or 0) == 0
            else rollup_text(group)
        )
        check(
            governed.get(key) == expected_text,
            f"{key} rendered cap spend matches route {expected_text!r}",
        )
    other_text = governed.get("class:other", "")
    check(
        "Unknown" in other_text and "known subtotal $0.00000002" in other_text,
        f"other class keeps the private known subtotal and unknown: {other_text}",
    )


def check_seeded_route(service: Serve, app_data: Path, check) -> dict:
    status, route = service.request("GET", "/v1/spend")
    check(status == 200 and route.get("available") is True, f"GET /v1/spend answered 200: {status}")
    clear_markers(SPEND_SHOTS)
    report = selftest_with_shots(
        service, app_data, "spend", SPEND_SHOTS, "#/chat/main", timeout=220
    )
    check(
        report.get("exit_code") == 0 and report.get("passed") is True,
        f"seeded spend selftest passed: {report.get('details')} steps={report.get('steps')}",
    )
    details = report.get("details") or {}
    raw = details.get("raw") or {}
    try:
        compare_route_view(raw, route)
    except AssertionError as error:
        check(False, f"desktop spend view matches route JSON: {error}")
    else:
        check(True, "desktop spend totals, days, bots, providers and classes match route JSON")
    check(details.get("source") == route.get("source"), "desktop spend source matches route")
    check_rendered_groups(route, details, check)
    check_private_and_unknown(route, details, check)
    check(
        details.get("caps", {}).get("current") == reference_governed(route),
        "cap governed spend matches the route figures",
    )
    shots = report.get("screenshots") or []
    captured = [verify_shot("seeded", shots, check)]
    return {
        "route": route,
        "counts": {
            "runs": len(route.get("runs") or []),
            "days": len(route.get("days") or []),
            "bots": len(route.get("bots") or []),
            "providers": len(route.get("providers") or []),
        },
        "total_text": details.get("total", {}).get("text"),
        "groups": details.get("groups"),
        "governed_texts": details.get("caps", {}).get("current"),
        "screenshots": captured,
        "selftest_steps": report.get("steps"),
    }


def seeded_scenario(check, caps: dict) -> dict:
    app_data = fresh_dir("hutch-s26-seeded")
    scratch = fresh_dir("hutch-s26-seeded-scratch")
    write_seeded_store(app_data)
    write_policy(app_data, scratch, caps)
    service = Serve(app_data, require_key=False)
    pids = service.pids()
    try:
        summary = check_seeded_route(service, app_data, check)
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(pids)
        check(not surviving, f"seeded daemon left no process running: {surviving}")
    summary["app_data"] = str(app_data)
    summary["survivors"] = surviving
    return summary


def unavailable_scenario(check) -> dict:
    offline = fresh_dir("hutch-s26-offline")
    report = ui_selftest(offline, "spend-unavailable", timeout=90)
    check(
        report.get("exit_code") == 0 and report.get("passed") is True,
        f"spend unavailable selftest passed: {report.get('details')} steps={report.get('steps')}",
    )
    details = report.get("details") or {}
    text = details.get("unavailable_text") or ""
    check("Spend could not be read" in text, f"unavailable heading shown: {text}")
    check(
        details.get("daemon_state")
        in ("connecting", "disconnected", "error", "stopped", "crashed", "unreachable"),
        f"daemon state shown as down: {details.get('daemon_state')}",
    )
    return {"steps": report.get("steps"), "details": details}
