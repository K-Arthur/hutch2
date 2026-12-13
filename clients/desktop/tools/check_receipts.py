#!/usr/bin/env python3
"""Prove the S2.5 Receipts timeline against independent store reads.

Runs covered:
  * the S0.4 replay fixture (both runs, aggregate rollup $0.00015904);
  * the S1.5 S0.3 scenario (a parked send denied, a delete approved and executed);
  * an interrupted run (the store's terminal state after a kill).

For each run the shell's receipts selftest reports its rendered sequence and
items. This script reads the same run over the daemon HTTP channel and compares
every position, kind, receipt, cost record and terminal state. A mismatch names
the differing sequence position.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

from channel_harness import (
    DAEMON,
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    kill_pid,
    replay,
    run_selftest,
    survivors,
)
from receipts_compare import compare

ASSERTIONS: list[dict] = []
AGGREGATE_USD = 0.00015904


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def receipts_for(service: Serve, app_data: Path, run_id: str) -> dict:
    report = run_selftest(service, app_data, "receipts", run_id=run_id, timeout=120)
    check(report.get("passed") is True, f"the receipts selftest passed for {run_id}")
    details = report.get("details") or {}
    details["selftest_steps"] = report.get("steps") or []
    check(details.get("run_id") == run_id, f"the selftest reported {run_id}")
    return details


def run_detail(service: Serve, run_id: str) -> dict:
    detail = service.detail(run_id)
    check(detail.get("run", {}).get("id") == run_id, f"the store has {run_id}")
    return detail


def cli_json(args: list[str]) -> dict:
    completed = subprocess.run(args, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} exited {completed.returncode}: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def scenario_s0_4() -> dict:
    app_data = fresh_dir("hutch-s25-s04")
    replay(app_data)
    service = Serve(app_data, require_key=False)
    pids = service.pids()
    try:
        runs = service.request("GET", "/v1/runs?limit=200")[1]
        results = []
        details = []
        for run in runs:
            detail = run_detail(service, run["id"])
            details.append(detail)
            view = receipts_for(service, app_data, run["id"])
            results.append(compare(view, detail))
        rollups = cli_json([str(DAEMON), "rollups", "--app-data", str(app_data), "--json"])
        aggregate = round(
            sum((detail["run"].get("cost") or {}).get("amount_usd") or 0 for detail in details), 8
        )
        day_values = [
            round(value, 8)
            for value in [rollup.get("spent_usd") for rollup in rollups.get("days", [])]
            if value is not None
        ]
        check(aggregate == AGGREGATE_USD, f"the S0.4 run total is {aggregate}")
        check(AGGREGATE_USD in day_values, f"the S0.4 day rollup is {AGGREGATE_USD}")
        check(
            all(result["records"] > 0 for result in results),
            "every S0.4 run has a timeline",
        )
        print(f"s0.4: {len(results)} runs, aggregate ${aggregate:.8f}")
        return {"runs": results, "aggregate_usd": aggregate, "day_rollups": day_values}
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not survivors(pids), "no S0.4 process is left running")


def scenario_s1_5(out: Path) -> dict:
    script = Path(__file__).resolve().parents[3] / "policy/evidence/s0_3_policy.py"
    completed = subprocess.run(
        [sys.executable, str(script), "--out", str(out)],
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"the S1.5 scenario failed ({completed.returncode}):\n"
            f"{completed.stdout[-1500:]}\n{completed.stderr[-1500:]}"
        )
    summaries = sorted(out.glob("run-*/summary.json"))
    if not summaries:
        raise RuntimeError(f"the S1.5 scenario wrote no summary under {out}")
    summary = json.loads(summaries[-1].read_text(encoding="utf-8"))
    check(summary.get("assertions", {}).get("passed") is True, "the S1.5 scenario passed")
    app_data = Path(summary["app_data"])
    service = Serve(app_data, require_key=False)
    pids = service.pids()
    try:
        send = run_detail(service, "run-s0.3-send")
        delete = run_detail(service, "run-s0.3-delete")
        send_decisions = [
            event["payload"]
            for event in send.get("events", [])
            if event.get("type") == "approval.decided"
        ]
        delete_decisions = [
            event["payload"]
            for event in delete.get("events", [])
            if event.get("type") == "approval.decided"
        ]
        send_policy = [record for record in send.get("unmapped", []) if record.get("source") == "hutch:policy"]
        delete_policy = [
            record for record in delete.get("unmapped", []) if record.get("source") == "hutch:policy"
        ]
        check(any(item.get("decision") == "deny" for item in send_decisions), "the send was denied")
        check(
            any(item.get("decision") == "approve_once" for item in delete_decisions),
            "the delete was approved once",
        )
        check(summary.get("delete", {}).get("disposable_exists_after") is False, "the delete removed the file")
        check(
            len(summary.get("delete", {}).get("executions") or []) == 1,
            "the engine executed the delete once",
        )
        check(bool(send_policy), "the send has a policy record")
        check(bool(delete_policy), "the delete has a policy record")
        check(
            any(
                (record.get("raw", {}).get("decision", {}).get("receipt") or {}).get("recorded")
                is True
                for record in send_policy
            ),
            "the send policy decision carries its receipt marker",
        )
        check(
            any(
                (record.get("raw", {}).get("decision", {}).get("receipt") or {}).get("recorded")
                is True
                for record in delete_policy
            ),
            "the delete policy decision carries its receipt marker",
        )
        for name, detail in (("send", send), ("delete", delete)):
            check(
                not [
                    event
                    for event in detail.get("events", [])
                    if event.get("type") in {"tool.proposed", "tool.executed", "receipt.stored"}
                ],
                f"the {name} store carries no unified action receipt (the ACP session is outside ingest)",
            )
        results = []
        for run_id in ("run-s0.3-send", "run-s0.3-delete"):
            detail = run_detail(service, run_id)
            view = receipts_for(service, app_data, run_id)
            results.append(compare(view, detail))
        print("s1.5: send denied, delete approved and executed; decisions and policy receipts present")
        return {
            "runs": results,
            "app_data": str(app_data),
            "executions": summary.get("delete", {}).get("executions"),
            "store_note": (
                "The S1.5 scenario store holds the policy decision (with its C2 decision-receipt "
                "marker) and the approval decision. It has no tool.proposed, tool.executed or "
                "receipt.stored records because this scenario drives ACP outside the daemon's "
                "ingest, so the timeline shows the decisions and no unified action receipt. The "
                "S0.4 replay run is the unified-receipt-shape evidence."
            ),
        }
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not survivors(pids), "no S1.5 process is left running")


def scenario_interrupted() -> dict:
    app_data = fresh_dir("hutch-s25-interrupted")
    service = Serve(app_data)
    pids = service.pids()
    try:
        service.start_engine()
        service.wait_engine("running", timeout=30)
        run = service.create_run(
            "Write a one-thousand-word essay about the history of lighthouse lamps, slowly."
        )
        run_id = run["id"]
        service.wait_state(run_id, {"running", "starting"}, timeout=20)
        pid = service.pid()
        check(bool(pid), "the engine pid is recorded before the kill")
        kill_pid(pid)
        detail = service.wait_state(run_id, {"interrupted"}, timeout=30)
        check(detail["run"]["state"] == "interrupted", "the store marks the run interrupted")
        check(detail["run"]["terminal"] is True, "the interrupted run is terminal")
        ended = next(
            (event for event in detail.get("events", []) if event.get("type") == "run.ended"),
            None,
        )
        check(ended is not None, "the interrupted run has a terminal event")
        check(ended["payload"]["stop_reason"] == "error", "the interrupt stop reason is error")
        check(
            (ended.get("source") or {}).get("ref") == "supervisor:interrupted",
            "the interrupt came from the supervisor",
        )
        view = receipts_for(service, app_data, run_id)
        result = compare(view, detail)
        print(f"interrupted: {run_id} -> {detail['run']['state']}")
        return {"runs": [result], "killed_pid": pid}
    finally:
        pids.extend(service.pids())
        service.shutdown()
        check(not survivors(pids), "no interrupted-run process is left running")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--out", type=Path, default=fresh_dir("hutch-s25-policy"))
    args = parser.parse_args()
    if not args.skip_build:
        build()
    payload = base_evidence()
    payload["scenarios"] = {}
    try:
        payload["scenarios"]["s0_4"] = scenario_s0_4()
        payload["scenarios"]["s1_5"] = scenario_s1_5(args.out)
        payload["scenarios"]["interrupted"] = scenario_interrupted()
    except Exception as error:
        ASSERTIONS.append({"passed": False, "message": str(error)})
        payload["assertions"] = ASSERTIONS
        payload["error"] = str(error)
        evidence("receipts.json", payload)
        print(f"RECEIPTS CHECKS FAILED: {error}", file=sys.stderr)
        return 1
    payload["assertions"] = ASSERTIONS
    payload["survivors"] = []
    evidence("receipts.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("RECEIPTS CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
