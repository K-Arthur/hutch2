#!/usr/bin/env python3
"""Prove the S2.3 live run view against the real engine.

One real run is dropped mid-stream and caught up from the store; its applied
run sequence must equal the store's exactly. A second run proves a cancel
acknowledgement is not completion and turn-cancelled is a system event. The
replayed S0.4 run proves the merged tool-call cards render in store order.
"""

from __future__ import annotations

import argparse
import json
import sys
import time

from channel_fixtures import write_live_provider, write_policy
from channel_harness import (
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    replay,
    run_selftest,
    run_with_tools,
    survivors,
)


ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)



def sequence(detail: dict) -> list[int]:
    records = [*detail.get("events", []), *detail.get("unmapped", [])]
    records.sort(key=lambda record: int(record.get("run_seq", 0)))
    return [int(record.get("run_seq", 0)) for record in records]


def ended_payload(detail: dict) -> dict:
    for event in detail.get("events", []):
        if event.get("type") == "run.ended":
            return event.get("payload", {})
    return {}


def unmapped_names(detail: dict) -> list[str]:
    names = []
    for record in detail.get("unmapped", []):
        update = record.get("raw", {}).get("params", {}).get("update", {})
        if isinstance(update, dict) and update.get("name"):
            names.append(update["name"])
    return names


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s23-run")
    workspace = fresh_dir("hutch-s23-workspace")
    replay(app_data)
    write_policy(app_data, workspace)
    write_live_provider(app_data)
    replay_run = run_with_tools(app_data)
    service = Serve(app_data)
    pids = service.pids()
    payload = base_evidence()
    payload["replay_run"] = replay_run
    try:
        report = None
        details: dict = {}
        live: dict = {}
        for attempt in range(1, 4):
            report = run_selftest(service, app_data, "run-view", run_id=replay_run, timeout=300)
            details = report.get("details", {})
            live_id = details.get("run_id")
            if not report.get("passed") or not live_id:
                print(f"live attempt {attempt}: selftest did not pass: {report}; retrying")
                time.sleep(1)
                continue
            live = service.detail(live_id)
            ended = ended_payload(live)
            ready = (
                live["run"]["state"] == "completed"
                and ended.get("content_matches") is True
                and bool((details.get("text") or "").strip())
                and bool(details.get("saw_streaming"))
            )
            if ready:
                break
            print(
                f"live attempt {attempt}: state={live['run']['state']} "
                f"matches={ended.get('content_matches')} "
                f"text={len(details.get('text') or '')} "
                f"streaming={details.get('saw_streaming')}; retrying"
            )
            time.sleep(1)
        check(report is not None and report.get("passed") is True, "the live run view pass")
        applied = details.get("applied")
        store = details.get("store")
        check(applied == store, "the view sequence equals the store sequence")
        check(bool(details.get("saw_streaming")), "partial text was visible before the drop")
        check(bool((details.get("text") or "").strip()), "the streamed answer is visible")
        payload["live"] = {
            "run_id": details.get("run_id"),
            "applied": applied,
            "store": store,
            "text": details.get("text"),
            "tools": details.get("tools"),
            "saw_streaming": details.get("saw_streaming"),
            "steps": report.get("steps"),
        }
        print(f"live: view and store agree on {len(applied or [])} records")

        check(sequence(live) == store, "an independent store read matches the view sequence")
        check(live["run"]["terminal"] is True, "the live run is terminal")
        check(live["run"]["state"] == "completed", "the live run completed")
        ended = ended_payload(live)
        check(ended.get("content_matches") is True, "the streamed text matched the transcript")
        check(
            details.get("text") == ended.get("content"),
            "the streamed text equals the terminal transcript content",
        )
        live_calls = [call["tool_call_id"] for call in live.get("tool_calls", [])]
        view_calls = [tool["id"] for tool in details.get("tools", [])]
        check(live_calls == view_calls, "the live tool cards match the store join in order")
        payload["live"]["store_detail"] = {
            "state": live["run"]["state"],
            "sequence": sequence(live),
            "content_matches": ended.get("content_matches"),
            "tool_calls": live_calls,
        }

        cancel = details.get("cancel", {})
        cancelled = service.detail(cancel["run_id"])
        check(cancelled["run"]["state"] == "cancelled", "the cancelled run ends cancelled")
        check(cancelled["run"]["terminal"] is True, "the cancelled run is terminal")
        check(cancel.get("state") == "stopped", "the view shows stopped by you")
        check("turn-cancelled" in cancel.get("systems", []), "turn-cancelled is a system event")
        check(
            "turn-cancelled" in unmapped_names(cancelled),
            "the store preserves turn-cancelled as an unmapped system record",
        )
        check(
            not [call for call in cancelled.get("tool_calls", []) if call.get("tool_name") == "turn-cancelled"],
            "turn-cancelled is never a tool call in the store",
        )
        check("content-mismatch" in cancel.get("systems", []), "the cancel mismatch is visible")
        payload["cancel"] = {
            "run_id": cancel.get("run_id"),
            "state": cancel.get("state"),
            "store_state": cancelled["run"]["state"],
            "systems": cancel.get("systems"),
            "unmapped_names": unmapped_names(cancelled),
            "steps": report.get("steps"),
        }
        print("cancel: acknowledgement did not finish; turn-cancelled stayed a system event")

        replayed = service.detail(replay_run)
        replay_tools = details.get("replay", {}).get("tools", [])
        check(bool(replay_tools), "the replayed S0.4 run rendered tool cards")
        join_names = [call.get("tool_name") for call in replayed.get("tool_calls", [])]
        view_names = [tool.get("name") for tool in replay_tools]
        check(join_names == view_names, "the replay tool cards match the store join in order")
        payload["replay"] = {
            "run_id": replay_run,
            "store_tools": join_names,
            "view_tools": view_names,
        }
        print(f"replay: {len(view_names)} tool cards match the store join: {view_names}")
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(pids)
        check(not surviving, "no channel or engine process is left running")
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = surviving
        evidence("run-view.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("RUN VIEW CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"RUN VIEW CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
