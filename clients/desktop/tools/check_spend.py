#!/usr/bin/env python3
"""Prove the S2.6 spend dashboard, cap loop and reconciliation surface.

Scenarios:
  * S0.4 replay store: the screen's spend views match the GET /v1/spend route
    JSON, CLI rollups, and the raw transcript records; unpriced and empty
    totals stay truthful.
  * Seeded route: priced, unpriced and private ticks across bots and days match
    the route JSON exactly, the private figure lands in totals/groupings and
    never in the run list, and unpriced buckets show their known subtotal with
    the unknown marker.
  * Unavailable surface: a stopped daemon shows the unavailable state with no
    fixture spend figures.
  * Cap loop: a cap is read and changed through the screen; the policy engine
    (S1.5 scenario shape, no daemon restart) allows under the old cap, denies
    under the new cap with the denial record in the store, and allows again
    after the cap is restored through the screen.
  * Reconciliation fixtures: matched, mismatch and pending read as specced;
    live provider reconciliation and key limits stay inactive/empty, and every
    fixture is labelled fixture data.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

from channel_harness import (
    DAEMON,
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    replay,
    survivors,
)
from spend_compare import (
    compare_cli_rollups,
    compare_route_view,
    reference_governed,
    rollup_text,
)
from spend_check_support import (
    cli_json,
    policy_check,
    shell_selftest,
    store_policy_decisions,
    write_permission,
    write_policy,
)
from spend_route_check import seeded_scenario, unavailable_scenario

ASSERTIONS: list[dict] = []
S0_4_RUN_USD = 0.00012408
S0_4_DAY_USD = 0.00015904


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def spend_checks(service: Serve, app_data: Path) -> tuple[dict, dict]:
    report = shell_selftest(service, app_data, "spend")
    check(report.get("passed") is True, "the spend dashboard selftest passed")
    details = report.get("details") or {}
    check(details.get("hash") == "#/spend", "the sidebar spend entry opened #/spend")
    check(details.get("source") == "transcript_store", "spend is sourced from the transcript store")
    status, route = service.request("GET", "/v1/spend")
    check(status == 200 and route.get("available") is True, "GET /v1/spend answered 200")
    raw = details.get("raw") or {}
    try:
        compare_route_view(raw, route)
    except AssertionError as error:
        check(False, f"desktop spend view matches GET /v1/spend: {error}")
    else:
        check(True, "desktop spend totals, days, bots, providers and classes match GET /v1/spend")
    counts = {key: len(route.get(key) or []) for key in ("runs", "days", "bots", "providers")}
    check(
        details.get("total", {}).get("text") == rollup_text(route["totals"]),
        "the rendered total text matches the route's computed total",
    )
    check(
        details.get("caps", {}).get("current") == reference_governed(route),
        "every cap's governed spend text matches the route",
    )
    rollups = cli_json([str(DAEMON), "rollups", "--app-data", str(app_data), "--json"])
    cli_checked = compare_cli_rollups(raw, rollups)
    check(cli_checked >= 4, "the CLI run, day and bot rollups match the screen")
    run_total = next((g for g in raw["runs"] if g["scope_id"].endswith("-t1")), None)
    day_total = next((g for g in raw["days"] if g["scope_id"] == "2026-12-11"), None)
    check(
        run_total is not None and round(run_total["spent_usd"], 8) == S0_4_RUN_USD,
        f"the S0.4 first run is {S0_4_RUN_USD:.8f}",
    )
    check(
        day_total is not None and round(day_total["spent_usd"], 8) == S0_4_DAY_USD,
        f"the S0.4 day rollup is {S0_4_DAY_USD:.8f}",
    )
    governed = details.get("caps", {}).get("current", {})
    check(governed.get("per_run_usd") == f"Highest run: ${S0_4_RUN_USD:.8f}", "per-run cap shows the highest run spend")
    check(
        governed.get("per_day_usd") == f"2026-12-11: ${S0_4_DAY_USD:.8f}",
        "per-day cap shows the latest day spend",
    )
    reconciliation = details.get("reconciliation") or {}
    logic = reconciliation.get("logic") or {}
    check(logic.get("matched", {}).get("status") == "matched", "settled matching fixture reads matched")
    check(logic.get("mismatch", {}).get("status") == "mismatch", "settled differing fixture reads mismatch")
    check(
        abs(float(logic.get("mismatch", {}).get("difference_usd") or 0) - 0.00007607) < 1e-12,
        "the mismatch fixture shows the exact difference",
    )
    pending = logic.get("pending") or {}
    check(pending.get("status") == "pending" and pending.get("difference_usd") is None, "unsettled fixture is pending")
    check(
        logic.get("exact-matched", {}).get("settled_by") == "exact_generations",
        "exact generation records settle without the stable window",
    )
    dom_rows = reconciliation.get("dom") or []
    for expected_status in ("matched", "mismatch", "pending"):
        check(
            any(row.get("status") == expected_status for row in dom_rows),
            f"the {expected_status} fixture rendered in the reconciliation surface",
        )
    mismatch_row = next((row for row in dom_rows if row.get("status") == "mismatch"), {})
    check(
        "$0.00015904" in mismatch_row.get("hutch", "")
        and "$0.00023511" in mismatch_row.get("provider", "")
        and "+$0.00007607" in mismatch_row.get("difference", ""),
        "the mismatch fixture shows both figures and the difference",
    )
    live_text = reconciliation.get("live_text") or ""
    check(reconciliation.get("live_badge") == "Not live — fixture-proven only", "live reconciliation is labelled fixture-proven only")
    check("Live comparison: not live" in live_text, "live reconciliation says it is not live")
    check("S1.7" not in live_text, "live reconciliation has no stale S1.7 label")
    check("$" not in live_text, "live reconciliation shows no simulated provider figure")
    key_limits = details.get("key_limits") or {}
    check("No per-bot provisioning keys are configured" in key_limits.get("live_text", ""), "key limits are plainly empty")
    check("S1.7" not in key_limits.get("live_text", ""), "key limits have no stale S1.7 label")
    check("$" not in key_limits.get("live_text", ""), "the live key-limit area invents no limit")
    check("Fixture data" in key_limits.get("fixture_text", ""), "the key-limit fixture is named fixture data")
    fixture_note = details.get("raw", {}).get("provider_reconciliation", {})
    check("S1.7" not in str(fixture_note), "reconciliation payload has no stale S1.7 reason")
    check("not wired" in str(fixture_note), "reconciliation states that live comparison is not wired")
    synthetic = details.get("synthetic") or {}
    check("Unknown" in synthetic.get("mixed", "") and "1 unpriced record" in synthetic.get("mixed", ""), "mixed unpriced total says unknown with count")
    check("$0.00" not in synthetic.get("mixed", ""), "mixed unpriced total is never zeroed")
    check("Unknown" in synthetic.get("unknown_day", ""), "an entirely unpriced day shows unknown")
    check(synthetic.get("empty") == "No cost records", "an empty grouping shows empty, not zero")
    check(
        "known subtotal $0.00000005" in synthetic.get("known_mixed", ""),
        "a mixed unpriced total shows its known subtotal",
    )
    print(
        f"spend: {counts['runs']} runs, {counts['days']} days, {counts['bots']} bots, "
        f"{counts['providers']} providers match GET /v1/spend; {cli_checked} CLI rollups agree"
    )
    summary = {
        "counts": counts,
        "cli_rollups_checked": cli_checked,
        "run_usd": run_total["spent_usd"],
        "day_usd": day_total["spent_usd"],
        "categories": route,
        "governed_texts": details.get("caps", {}).get("current"),
        "failed_edit": details.get("failed_edit"),
        "reconciliation": {
            "fixtures": {key: value["status"] for key, value in logic.items()},
            "live_text": live_text,
            "live_badge": reconciliation.get("live_badge"),
            "mismatch_row": mismatch_row,
            "dom": reconciliation.get("dom"),
        },
        "key_limits": key_limits,
        "synthetic": synthetic,
        "selftest_steps": report.get("steps"),
    }
    return summary, details


def cap_loop(service: Serve, app_data: Path, run: dict, request_path: Path, policy_path: Path, policy_doc: dict) -> dict:
    service_pid = service.process.pid
    baseline = policy_check(app_data, run, request_path)
    check(baseline.get("decision") == "allow", f"the old cap allows the action (got {baseline.get('decision')})")
    edit = shell_selftest(service, app_data, "spend-cap", {"HUTCH_SELFTEST_PER_RUN_CAP": "0.0001"})
    check(edit.get("passed") is True, "the cap edit selftest passed")
    edited = edit.get("details") or {}
    check(abs(float(edited.get("before") or -1) - 0.5) < 1e-12, "the screen read the old per-run cap 0.5")
    check(abs(float(edited.get("saved_cap") or -1) - 0.0001) < 1e-12, "the screen saved the new per-run cap 0.0001")
    on_disk = json.loads(policy_path.read_text(encoding="utf-8"))
    check(abs(float(on_disk["caps"]["per_run_usd"]) - 0.0001) < 1e-12, "policy.json holds the new cap")
    check(on_disk["workspace"] == policy_doc["workspace"] and on_disk["allowlists"] == policy_doc["allowlists"], "the cap write preserved the rest of policy.json")
    denied = policy_check(app_data, run, request_path)
    check(denied.get("decision") == "deny", f"the new cap denies the action (got {denied.get('decision')})")
    check(denied.get("reason_code") == "denied_cap_exceeded", "the denial reason is denied_cap_exceeded")
    check((denied.get("matched_rule") or {}).get("id") == "per_run_usd", "the denied rule is per_run_usd")
    decisions = store_policy_decisions(app_data, run["id"])
    denial_record = next(
        (
            item
            for item in decisions
            if item["decision"].get("decision_id") == denied.get("decision_id")
            and item["decision"].get("decision") == "deny"
            and item["decision"].get("reason_code") == "denied_cap_exceeded"
            and (item["decision"].get("receipt") or {}).get("recorded") is True
        ),
        None,
    )
    check(denial_record is not None, "the engine's denial record is in the store")
    restore = shell_selftest(service, app_data, "spend-cap", {"HUTCH_SELFTEST_PER_RUN_CAP": "0.5"})
    check(restore.get("passed") is True, "the cap restore selftest passed")
    restored_edit = restore.get("details") or {}
    check(abs(float(restored_edit.get("before") or -1) - 0.0001) < 1e-12, "the screen read the tightened cap 0.0001")
    check(abs(float(restored_edit.get("saved_cap") or -1) - 0.5) < 1e-12, "the screen restored the cap to 0.5")
    restored = policy_check(app_data, run, request_path)
    check(restored.get("decision") == "allow", f"the restored cap allows the action again (got {restored.get('decision')})")
    check(restored.get("reason_code") != "denied_cap_exceeded", "the restored action is not cap-denied")
    decisions_after = store_policy_decisions(app_data, run["id"])
    restored_record = next(
        (
            item
            for item in decisions_after
            if item["decision"].get("decision_id") == restored.get("decision_id")
            and item["decision"].get("decision") == "allow"
        ),
        None,
    )
    check(restored_record is not None, "the engine's restored allow record is in the store")
    check(service.process.poll() is None and service.process.pid == service_pid, "the daemon service was not restarted")
    status, _ = service.request("GET", "/v1/daemon/status")
    check(status == 200, "the same channel service is still answering")
    print("cap loop: allow (0.5) -> screen edit 0.0001 -> deny denied_cap_exceeded in store -> restore 0.5 -> allow")
    return {
        "baseline": baseline,
        "edit": edited,
        "denied": denied,
        "denial_record": denial_record,
        "restore": restored_edit,
        "restored": restored,
        "restored_record": restored_record,
        "no_restart": {"pid": service_pid, "alive": service.process.poll() is None},
        "policy_after": on_disk["caps"],
    }


def route_validation(service: Serve, policy_path: Path) -> dict:
    time.sleep(0.02)
    status, body = service.request(
        "PUT",
        "/v1/policy/caps",
        {"per_run_usd": 0.5, "per_day_usd": 0.25, "per_action_class_usd": {"write": 0.0002}},
    )
    check(status == 200 and body.get("available") is True, "the cap route accepts per-day and per-class caps")
    check(abs(float(body["caps"]["per_day_usd"]) - 0.25) < 1e-12, "the cap route returns the per-day cap")
    check(abs(float(body["caps"]["per_action_class_usd"]["write"]) - 0.0002) < 1e-12, "the cap route returns the per-class cap")
    on_disk = json.loads(policy_path.read_text(encoding="utf-8"))
    check(on_disk["caps"]["per_action_class_usd"].get("write") == 0.0002, "policy.json holds the per-class cap")
    time.sleep(0.02)
    bad_status, _ = service.request("PUT", "/v1/policy/caps", {"per_run_usd": -1})
    check(bad_status == 400, "the cap route rejects a negative cap")
    time.sleep(0.02)
    unknown_status, _ = service.request("PUT", "/v1/policy/caps", {"per_action_class_usd": {"bogus": 1}})
    check(unknown_status == 400, "the cap route rejects an unknown action class")
    after_bad = json.loads(policy_path.read_text(encoding="utf-8"))
    check(after_bad["caps"]["per_run_usd"] == 0.5, "a rejected cap write leaves the file unchanged")
    print("cap route: per-day and per-class writes persist; invalid writes are rejected")
    return {
        "accepted": body["caps"],
        "on_disk": after_bad["caps"],
        "negative_status": bad_status,
        "unknown_class_status": unknown_status,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s26-spend")
    scratch = fresh_dir("hutch-s26-scratch")
    replay(app_data)
    initial_caps = {"per_run_usd": 0.5, "per_day_usd": 0.5, "per_action_class_usd": {}}
    policy_path, policy_doc = write_policy(app_data, scratch, initial_caps)
    runs = cli_json([str(DAEMON), "runs", "--app-data", str(app_data), "--json"])
    run = next((item for item in runs if item["id"].endswith("-t1")), None)
    if run is None:
        raise SystemExit("the S0.4 replay store has no first run")
    request_path = write_permission(app_data / "permission.json", run)
    payload = base_evidence()
    payload["scenarios"] = {}
    service = Serve(app_data, require_key=False)
    pids = service.pids()
    try:
        summary, _details = spend_checks(service, app_data)
        payload["scenarios"]["spend"] = summary
        payload["scenarios"]["cap_loop"] = cap_loop(service, app_data, run, request_path, policy_path, policy_doc)
        payload["scenarios"]["cap_route"] = route_validation(service, policy_path)
        payload["scenarios"]["seeded"] = seeded_scenario(check, initial_caps)
        payload["scenarios"]["unavailable"] = unavailable_scenario(check)
    except Exception as error:
        ASSERTIONS.append({"passed": False, "message": str(error)})
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(pids)
        if surviving:
            ASSERTIONS.append({"passed": False, "message": f"processes left running: {surviving}"})
        payload["survivors"] = surviving
    payload["assertions"] = ASSERTIONS
    evidence("spend.json", payload)
    if any(not item["passed"] for item in ASSERTIONS) or payload.get("survivors"):
        print("SPEND CHECKS FAILED", file=sys.stderr)
        for item in ASSERTIONS:
            if not item["passed"]:
                print(f"  {item['message']}", file=sys.stderr)
        return 1
    print(f"{len(ASSERTIONS)} assertions passed")
    print("SPEND CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
