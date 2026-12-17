#!/usr/bin/env python3
"""Prove S2.4's approvals inbox against the real daemon, channel and store.

A scripted ACP source (the same shape as S1.6's own full-loop harness) runs
through the real supervisor, policy gate, channel and transcript store. The
real desktop shell drives the inbox UI: approve once, deny, barred and
out-of-scope approve-class refusals, batched low-risk items in the morning
brief and Feed, the batching setting, expiry while batched, and the regret
rate before and after a standing-rule revocation read independently from the
store.
"""

from __future__ import annotations

import argparse
import json
import os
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
    run_selftest,
    survivors,
)

ASSERTIONS: list[dict] = []

SCRIPT = r'''#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("s2.4-scripted-acp")
    sys.exit(0)

def emit(value):
    print(json.dumps(value), flush=True)

session = None
count = 0
pending = None

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    method = message.get("method")
    request_id = message.get("id")
    if method == "initialize":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"agentCapabilities": {}}})
    elif method == "session/new":
        count += 1
        session = "sess-%d" % count
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": session}})
    elif method == "session/prompt":
        count += 1
        sid = message.get("params", {}).get("sessionId", session)
        text = message.get("params", {}).get("prompt", "")
        if "APPROVAL_WRITE" in text:
            tool = "write_file"
            raw = {"tool": "write_file", "path": "notes.txt"}
            summary = "path: notes.txt"
        elif "APPROVAL_NETWORK" in text:
            tool = "http_request"
            raw = {"tool": "http_request", "url": "http://127.0.0.1:8080/status", "method": "GET"}
            summary = "method: GET, url: http://127.0.0.1:8080/status"
        elif "APPROVAL_SEND" in text:
            tool = "http_request"
            raw = {"tool": "http_request", "url": "http://127.0.0.1:8080/send", "method": "POST"}
            summary = "method: POST, url: http://127.0.0.1:8080/send"
        else:
            tool = "shell"
            raw = {"tool": "shell", "command": "rm -f disposable.txt"}
            summary = "approved: false, command: rm -f disposable.txt"
        call_id = "call-%d" % count
        perm_id = "perm-%d" % count
        pending = {"sid": sid, "prompt_id": request_id, "perm_id": perm_id,
                   "call_id": call_id, "tool": tool}
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid, "update": {"sessionUpdate": "tool_call",
            "toolCallId": call_id, "name": tool, "title": "Action",
            "rawInput": raw, "status": "pending", "kind": "execute",
            "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
        emit({"jsonrpc": "2.0", "id": perm_id, "method": "session/request_permission",
              "params": {"sessionId": sid,
              "options": [{"optionId": "allow-once"}, {"optionId": "allow-always"},
                          {"optionId": "reject-once"}],
              "toolCall": {"toolCallId": "approval-%d" % count, "name": tool,
              "title": "Action", "kind": "execute", "status": "pending",
              "rawInput": raw,
              "content": [{"type": "content", "content": {"type": "text", "text": summary}}]}}})
    elif method is None and pending and request_id == pending["perm_id"]:
        outcome = (message.get("result") or {}).get("outcome", {}).get("optionId")
        allowed = outcome in ("allow-once", "allow-always")
        status = "completed" if allowed else "failed"
        output = "ok" if allowed else "Denied by user"
        emit({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": pending["sid"], "update": {"sessionUpdate": "tool_call_update",
            "toolCallId": pending["call_id"], "status": status,
            "name": pending["tool"], "rawOutput": output}}})
        emit({"jsonrpc": "2.0", "id": pending["prompt_id"], "result": {
            "sessionId": pending["sid"], "stopReason": "end_turn", "content": "done"}})
        pending = None
    elif method == "session/cancel":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {}})
    elif method == "session/stop":
        emit({"jsonrpc": "2.0", "id": request_id, "result": {"stopped": True}})
'''


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def write_policy(app_data: Path, workspace: Path, ttl: int = 30) -> Path:
    workspace.mkdir(parents=True, exist_ok=True)
    directory = app_data / "policy"
    directory.mkdir(parents=True, exist_ok=True)
    document = {
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": ttl,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [{"id": "rm", "value": "rm", "auto_allow": False}],
            "domains": [
                {
                    "id": "loopback",
                    "value": "127.0.0.1",
                    "private": True,
                    "include_subdomains": False,
                    "auto_allow": False,
                }
            ],
        },
        "caps": {},
        "profile_by_bot": {},
    }
    path = directory / "policy.json"
    path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    return path


def write_source(directory: Path) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / "scripted-acp"
    path.write_text(SCRIPT, encoding="utf-8")
    path.chmod(0o755)
    return path


def cli_json(args: list[str]) -> dict:
    completed = subprocess.run(args, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(
            f"{' '.join(args)} exited {completed.returncode}: {completed.stderr.strip()}"
        )
    return json.loads(completed.stdout)


def cli_run(app_data: Path, run_id: str) -> dict:
    return cli_json(
        [str(DAEMON), "run", "--run-id", run_id, "--app-data", str(app_data), "--json"]
    )


def of_type(events: list[dict], kind: str) -> list[dict]:
    return [event for event in events if event.get("type") == kind]


def payload(event: dict) -> dict:
    return event.get("payload") or {}


def assert_cards(details: dict) -> None:
    cards = [
        ("delete", details["delete_run"]["card"]),
        ("send", details["send_run"]["card"]),
        ("write", details["write_run"]["card"]),
        ("batching_off", details["batching_off"]["card"]),
        ("expiry", details["expiry"]["card"]),
    ]
    for label, card in cards:
        for field in ("what", "why", "cost", "consequence", "recommendation"):
            check(bool(card.get(field)), f"{label}: card field {field} is present")
        check(card["what"]["text"], f"{label}: what is rendered in plain language")
        check(card["why"]["reason_code"] == "park_new_consequential_action",
              f"{label}: why comes from the policy record reason code")
        check(card["why"]["source_record"]["type"] == "policy.decision",
              f"{label}: why traces to the policy.decision record")
        check(card["consequence"]["text"], f"{label}: consequence is rendered")
        check(card["recommendation"]["supported"] is True, f"{label}: recommendation is supported")
        check(card["recommendation"]["reason"], f"{label}: recommendation has its reason")
        check(card["cost"]["status"] == "missing" and card["cost"]["missing"] is True,
              f"{label}: absent S1.7 cost records show missing")
        check("$0.00" not in card["cost"]["text"], f"{label}: missing cost is never zero")
        check(card["trace"]["approval_request"]["type"] == "approval.requested",
              f"{label}: card traces to approval.requested")
    check(details["delete_run"]["card"]["consequence"]["refusal_code"] == "denied_barred_class",
          "delete consequence names denied_barred_class")
    check(details["send_run"]["card"]["consequence"]["refusal_code"] == "denied_send_not_reply",
          "send consequence names denied_send_not_reply")
    check(details["write_run"]["card"]["batching"]["low_risk"] is True,
          "write action is classified low-risk")
    check(details["write_run"]["card"]["batching"]["batched"] is True,
          "write action batches with the setting on")
    check(details["batching_off"]["card"]["batching"]["batched"] is False,
          "write action interrupts with the setting off")
    check(details["write_run"]["card"]["recommendation"]["decision"] == "approve_once",
          "missing-cost write recommends approve once")


def assert_store(app_data: Path, details: dict) -> None:
    delete_id = details["delete_run"]["run_id"]
    delete_events = cli_run(app_data, delete_id)["events"]
    executed = of_type(delete_events, "tool.executed")
    check(len(executed) == 1, "delete run executes exactly once in the store")
    receipt = payload(executed[0]).get("receipt") or {}
    check(receipt.get("approval_id") == details["delete_run"]["approval_id"],
          "delete execution receipt carries the approval id")
    decided = of_type(delete_events, "approval.decided")
    check(len(decided) == 1 and payload(decided[0]).get("decision") == "approve_once",
          "delete approval records one approve_once decision")
    requests = of_type(delete_events, "approval.requested")
    check(len(requests) == 1 and requests[0].get("schema_version") == "1.2.0",
          "delete approval.requested is schema 1.2.0")
    check(payload(requests[0]).get("policy_reason") == "park_new_consequential_action",
          "delete approval carries policy_reason in the store")
    check(of_type(delete_events, "policy.decision"), "delete run carries its policy.decision record")

    send_events = cli_run(app_data, details["send_run"]["run_id"])["events"]
    send_decided = of_type(send_events, "approval.decided")
    check(len(send_decided) == 1 and payload(send_decided[0]).get("decision") == "deny",
          "send approval records one deny decision")
    denied_receipts = of_type(send_events, "receipt.stored")
    check(len(denied_receipts) == 1
          and (payload(denied_receipts[0]).get("receipt") or {}).get("kind") == "denial",
          "send denial writes one standalone denial receipt")
    check(not of_type(send_events, "tool.executed"), "denied send never executes")

    write_events = cli_run(app_data, details["write_run"]["run_id"])["events"]
    write_decided = of_type(write_events, "approval.decided")
    check(len(write_decided) == 1 and payload(write_decided[0]).get("decision") == "approve_class",
          "write approval records approve_class")
    check(payload(write_decided[0]).get("standing_rule_id") == details["write_run"]["rule_id"],
          "approve_class decision carries the standing rule id")
    check(len(of_type(write_events, "tool.executed")) == 1,
          "approved class write executes exactly once")

    off_events = cli_run(app_data, details["batching_off"]["run_id"])["events"]
    check(not of_type(off_events, "tool.executed"), "denied batching-off run never executes")

    expiry_events = cli_run(app_data, details["expiry"]["run_id"])["events"]
    check(len(of_type(expiry_events, "approval.expired")) == 1,
          "batched expiry writes approval.expired in the store")
    check(not of_type(expiry_events, "approval.decided"), "expired approval has no decision")
    check(not of_type(expiry_events, "tool.executed"), "expired approval never executes")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s24-approvals")
    workspace = fresh_dir("hutch-s24-workspace")
    source_dir = fresh_dir("hutch-s24-source")
    policy_path = write_policy(app_data, workspace)
    (workspace / "disposable.txt").write_text("disposable fixture\n", encoding="utf-8")
    source = write_source(source_dir)
    service = Serve(app_data, require_key=False, source=source)
    pids = service.pids()
    payload_ev = base_evidence()
    payload_ev["scope"] = {
        "source": str(source),
        "source_kind": "scripted ACP source (same shape as S1.6 full-loop harness), real supervisor, policy gate, channel, transcript store and desktop shell",
        "policy": str(policy_path),
        "workspace": str(workspace),
    }
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        report = run_selftest(
            service,
            app_data,
            "approvals",
            timeout=360,
            extra_env={"HUTCH_INITIAL_ROUTE": "#/approvals"},
        )
        check(report.get("passed") is True, f"the approvals inbox selftest passed: {report.get('details')} steps: {report.get('steps')}")
        details = report.get("details") or {}
        check(details.get("delete_run", {}).get("refusal", "").find("denied_barred_class") >= 0,
              "barred approve-class refusal surfaced in the UI")
        check("denied_send_not_reply" in details.get("send_run", {}).get("refusal", ""),
              "out-of-scope send approve-class refusal surfaced in the UI")
        assert_cards(details)
        assert_store(app_data, details)
        approvals = service.request("GET", "/v1/approvals")[1]
        approval_id = details["delete_run"]["approval_id"]
        channel_shape = next((item for item in approvals if item.get("id") == approval_id), None)
        card = details["delete_run"]["card"]
        check(channel_shape is not None and channel_shape.get("policy_reason") == card.get("policy_reason"),
              "the Approval channel shape carries the card's policy_reason")
        check(channel_shape.get("decision_id") == card.get("decision_id"),
              "the Approval channel shape carries the card's decision_id")
        check(card.get("why", {}).get("reason_code") == channel_shape.get("policy_reason"),
              "the card why reason reads the Approval channel shape's policy_reason")
        check(details["write_run"]["brief"]["brief_state"] == "not_ready",
              "main chat shows the no-brief-yet state when no brief has been produced")
        write_id = details["write_run"]["approval_id"]
        check(details["write_run"]["brief"]["feed_link"] == f"#/approvals?approval={write_id}",
              "batched Feed card links one tap to the approval card")
        check("Expired" in details["expiry"]["feed_text"]
              and "cannot be decided" in details["expiry"]["feed_text"],
              "expired batched item is shown as expired in the Feed brief card")
        check("cannot be decided" in details["expiry"]["settled_text"],
              "expired card is settled and not decidable")
        rules = service.request("GET", "/v1/standing-rules")[1]
        rule_id = details["write_run"]["rule_id"]
        active = next((rule for rule in rules if rule.get("id") == rule_id), None)
        check(active is not None and active.get("state") == "active",
              "approve class created an active standing rule through S1.6")
        status, revoked = service.request("POST", f"/v1/standing-rules/{rule_id}/revoke", {})
        check(status == 200 and revoked.get("state") == "revoked",
              "the standing rule was revoked for the regret check")
        regret_report = run_selftest(
            service,
            app_data,
            "approvals-regret",
            timeout=90,
            extra_env={"HUTCH_INITIAL_ROUTE": "#/approvals"},
        )
        check(regret_report.get("passed") is True, "the regret-rate selftest passed")
        regret_details = regret_report.get("details") or {}
        check("1 of 2 approved decisions later undone (50%)" in regret_details.get("label", ""),
              "regret rate renders 1 of 2 after revocation")
        check("prompt count" in regret_details.get("definition", ""),
              "regret definition is stated on the surface")
        settings_file = app_data / "desktop" / "approvals-settings.json"
        settings = json.loads(settings_file.read_text(encoding="utf-8"))
        check(settings.get("batch_low_risk") is True, "the batching setting persisted and was restored")
        print(
            f"loop: delete approve_once executed once; send denied; write batched/approved class; "
            f"off interrupted; expiry settled; regret {regret_details.get('label')}"
        )
        payload_ev["selftest"] = {
            "steps": report.get("steps"),
            "details": details,
        }
        payload_ev["regret"] = {
            "steps": regret_report.get("steps"),
            "details": regret_details,
            "rule_revoked": revoked,
        }
        payload_ev["settings"] = settings
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        surviving = survivors(sorted(set(pids)))
        check(not surviving, "no channel, engine or shell process is left running")
        payload_ev["assertions"] = ASSERTIONS
        payload_ev["survivors"] = surviving
        evidence("approvals.json", payload_ev)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("APPROVALS CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"APPROVALS CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
