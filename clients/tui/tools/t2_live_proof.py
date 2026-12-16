#!/usr/bin/env python3
"""T2 live proof against the real daemon, scripted ACP and the real TUI."""
from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from pty_probe import Session
from t2_live_flow import (
    approve,
    detail_receipts,
    pending_approval,
    rule_by_id,
    send_prompt,
    wait_pending,
    wait_run,
    wait_run_terminal,
)
from t2_live_support import (
    ROOT,
    TUI,
    Serve,
    build,
    events,
    executables_alive,
    fresh_dir,
    receipt_events,
    rollups,
    run_detail,
    runs,
    stop_pids,
    write_policy,
    write_source,
)

ASSERTIONS: list[dict] = []
FRAMES: dict[str, str] = {}


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def wait_text(session: Session, needles: str | list[str], timeout: float = 30) -> str:
    if isinstance(needles, str):
        needles = [needles]
    deadline = time.time() + timeout
    while time.time() < deadline:
        session.pump(0.1)
        text = session.term.text()
        if any(needle in text for needle in needles):
            return text
        if session.exit_code is not None:
            break
    return session.term.text()


def frame(out: Path, name: str, session: Session, note: str) -> str:
    text = session.term.text()
    path = out / name
    path.write_text(text + ("" if text.endswith("\n") else "\n"), encoding="utf-8")
    (out / (name + ".json")).write_text(
        json.dumps({"file": name, "note": note}, indent=2) + "\n",
        encoding="utf-8",
    )
    FRAMES[name] = note
    return text


def env_for(service: Serve, app_data: Path) -> dict[str, str]:
    env = dict(**__import__("os").environ)
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.update(
        {
            "HUTCH_APP_DATA": str(app_data),
            "HUTCH_DAEMON_URL": f"http://127.0.0.1:{service.port}",
            "HUTCH_CHANNEL_TOKEN": service.token,
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
        }
    )
    return env


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    app_data = fresh_dir("hutch-t2-live")
    workspace = fresh_dir("hutch-t2-workspace")
    source_dir = fresh_dir("hutch-t2-source")
    write_policy(app_data, workspace)
    source = write_source(source_dir)
    (workspace / "disposable.txt").write_text("disposable\n", encoding="utf-8")
    service = Serve(app_data, source)
    pids = service.pids()
    payload: dict[str, object] = {
        "app_data": str(app_data),
        "workspace": str(workspace),
        "source": str(source),
        "loop": [],
    }
    loop = payload["loop"]
    session: Session | None = None
    try:
        service.start_engine()
        session = Session(
            [str(TUI), "--app-data", str(app_data), "--screen", "chat"],
            env_for(service, app_data),
            rows=40,
            cols=120,
        )
        start = wait_text(session, "enter send", 25)
        time.sleep(0.3)
        session.pump(0.3)
        start = session.term.text()
        check("enter send" in start, "TUI attached to the real daemon")
        check(session.proc.poll() is None, "TUI is still running after first paint")
        frame(out, "t2-01-attached-120x40.txt", session, "TUI attached, main chat")

        run_one, _ = send_prompt(session, app_data, "T2_WRITE_ONE")
        parked = wait_pending(service, run_one)
        text = wait_text(session, ["BATCHED FOR YOUR BRIEF", "WAITING ON YOU"], 20)
        check(
            "BATCHED FOR YOUR BRIEF" in text or "WAITING ON YOU" in text,
            "approval surfaced as a decidable card in the stream",
        )
        frame(out, "t2-02-approval-pending-120x40.txt", session, "parked write approval")
        session.send("a")
        text = wait_text(session, "executed once", 30)
        check("executed once" in text, "TUI shows executed once after approve_once")
        frame(out, "t2-03-approval-executed-120x40.txt", session, "executed once with receipt")
        detail_one = wait_run_terminal(app_data, run_one)
        decisions = events(detail_one, "approval.decided")
        executions = [
            receipt
            for event, receipt in receipt_events(detail_one)
            if receipt.get("approval_id") == parked["id"]
            and receipt.get("kind") == "execution"
        ]
        check(len(decisions) == 1 and decisions[0]["payload"].get("decision") == "approve_once",
              "store has one approve_once decision")
        check(len(executions) == 1, "store has exactly one execution receipt for the approval")
        receipt_one = executions[0]["receipt_id"]
        check(receipt_one in text, "the TUI card names the store receipt id")
        loop.append({"run_id": run_one, "approval_id": parked["id"], "decision": "approve_once",
                     "state": detail_one["run"]["state"],
                     "approval_decided": len(decisions),
                     "execution_receipts": [item["receipt_id"] for item in executions],
                     "denial_receipts": []})

        session.send("r")
        text = wait_text(session, "Receipts · run", 20)
        check("Receipts · run" in text, "Screen 23 opened from the approval")
        check(receipt_one in text, "Screen 23 shows the run's real receipt id")
        check("store #" in text and "run seq" in text, "Screen 23 traces receipt lines to records")
        frame(out, "t2-04-run-detail-receipts-120x40.txt", session, "run detail and receipts")
        session.send("\x0b")
        wait_text(session, "Coding run with diff", 10)
        session.send("coding")
        wait_text(session, "Coding run with diff", 10)
        session.send("\r")
        text = wait_text(session, "Diff · record-derived", 20)
        check("Diff · record-derived (no S1.11 artifact)" in text,
              "Screen 06 names the missing S1.11 artifact")
        check("notes-one.txt" in text, "Screen 06 shows the record-derived change set")
        frame(out, "t2-05-coding-diff-120x40.txt", session, "coding run with record-derived diff")
        payload["screen06"] = {"diff_source": "record-derived from tool.proposed/tool.executed records",
                               "artifact_available": False,
                               "gap": "S1.11 diff artifact not on this daemon build"}
        session.send("\x1b")
        time.sleep(0.4)
        session.pump(0.4)
        wait_text(session, "Ask Hutch", 10)

        run_two, _ = send_prompt(session, app_data, "T2_SEND")
        denied = wait_pending(service, run_two)
        wait_text(session, ["WAITING ON YOU", "BATCHED FOR YOUR BRIEF"], 20)
        session.send("d")
        text = wait_text(session, "denied · nothing ran", 30)
        check("denied · nothing ran" in text, "TUI shows the denial outcome from the store")
        frame(out, "t2-06-denial-120x40.txt", session, "denied send")
        detail_two = wait_run_terminal(app_data, run_two)
        check(not detail_receipts(detail_two, denied["id"])
              or all(item["receipt"].get("kind") == "denial"
                     for item in detail_receipts(detail_two, denied["id"])),
              "denied approval never executes")
        check(not [event for event in events(detail_two, "tool.executed")],
              "store records no execution for the denial")
        check(any(
            receipt.get("kind") == "denial"
            for _, receipt in receipt_events(detail_two)
        ), "store records a standalone denial receipt")
        loop.append({"run_id": run_two, "approval_id": denied["id"], "decision": "deny",
                     "state": detail_two["run"]["state"],
                     "approval_decided": len(events(detail_two, "approval.decided")),
                     "execution_receipts": [],
                     "denial_receipts": [receipt.get("receipt_id") for _, receipt in receipt_events(detail_two)]})
        time.sleep(0.8)
        session.pump(0.5)
        session.send("\x1b")
        time.sleep(0.3)
        session.pump(0.3)

        run_three, _ = send_prompt(session, app_data, "T2_WRITE_CLASS")
        class_parked = wait_pending(service, run_three)
        wait_text(session, "BATCHED FOR YOUR BRIEF", 20)
        session.send("c")
        text = wait_text(session, "executed once", 30)
        check("executed once" in text, "approve_class executes the parked write once")
        detail_three = wait_run_terminal(app_data, run_three)
        class_decision = events(detail_three, "approval.decided")[0]["payload"]
        rule_id = class_decision.get("standing_rule_id")
        check(class_decision.get("decision") == "approve_class", "store records approve_class")
        check(rule_id is not None, "approve_class carries a standing rule id")
        rule = rule_by_id(service, rule_id)
        check(rule is not None and rule.get("state") == "active",
              "the standing rule is active in the store")
        payload["rule_active"] = rule
        loop.append({"run_id": run_three, "approval_id": class_parked["id"], "decision": "approve_class",
                     "state": detail_three["run"]["state"],
                     "approval_decided": len(events(detail_three, "approval.decided")),
                     "execution_receipts": [item.get("receipt_id") for _, item in receipt_events(detail_three)],
                     "denial_receipts": [], "standing_rule_id": rule_id})
        frame(out, "t2-07-approve-class-120x40.txt", session, "approve class and rule")
        time.sleep(0.8)
        session.pump(0.5)
        session.send("\x1b")
        time.sleep(0.3)
        session.pump(0.3)

        run_four, _ = send_prompt(session, app_data, "T2_WRITE_RULE")
        detail_four = wait_run_terminal(app_data, run_four)
        check(detail_four["run"]["state"] == "completed",
              "the next matching write ran without parking")
        check(not pending_approval(service, run_four),
              "no pending approval exists for the rule-covered run")
        rule = rule_by_id(service, rule_id)
        check(rule is not None and rule.get("uses_used") == 1,
              "the standing rule counted one use in the store")
        payload["rule_used"] = rule
        loop.append({"run_id": run_four, "approval_id": None, "decision": "standing rule allow",
                     "state": detail_four["run"]["state"], "standing_rule_id": rule_id,
                     "rule_uses_used": rule.get("uses_used") if rule else None})

        session.send("\x07")
        session.send("2")
        text = wait_text(session, "Activity · Approvals & Rules", 20)
        check("Activity · Approvals & Rules" in text, "Screen 03 opened by keyboard")
        text = wait_text(session, "99 uses left", 20)
        check("99 uses left" in text, "Activity shows the rule with its uses counting down")
        check("Regret (30d)" in text, "Activity renders the store-computed regret rate")
        check(rule_id[:8] in text or rule_id.split("-")[-1] in text,
              "Activity shows the rule id from the store")
        frame(out, "t2-08-activity-rules-120x40.txt", session, "activity and standing rules")
        session.send("\x07")
        session.send("2")
        wait_text(session, "99 uses left", 10)
        session.send("x")
        session.send("y")
        deadline = time.time() + 20
        revoked = None
        while time.time() < deadline:
            revoked = rule_by_id(service, rule_id)
            if revoked and revoked.get("state") == "revoked":
                break
            time.sleep(0.1)
        check(revoked is not None and revoked.get("state") == "revoked",
              "revoking the rule changed the store")
        payload["rule_revoked"] = revoked
        text = wait_text(session, "revoked", 20)
        check("revoked" in text, "Activity shows the revoked rule")
        frame(out, "t2-09-rule-revoked-120x40.txt", session, "revoked standing rule")

        session.send("\x1b")
        text = wait_text(session, "Ask Hutch", 10)
        check("Ask Hutch" in text, "Esc from Activity returns to the chat composer")
        run_five, _ = send_prompt(session, app_data, "T2_WRITE_AFTER_REVOKE")
        re_parked = wait_pending(service, run_five, timeout=20)
        check(re_parked is not None, "the next matching action parks again after revocation")
        text = wait_text(session, ["BATCHED FOR YOUR BRIEF", "WAITING ON YOU"], 20)
        check("BATCHED FOR YOUR BRIEF" in text or "WAITING ON YOU" in text,
              "the re-parked action is decidable in the TUI")
        session.send("d")
        wait_text(session, "denied · nothing ran", 30)
        detail_five = wait_run_terminal(app_data, run_five)
        loop.append({"run_id": run_five, "approval_id": re_parked["id"], "decision": "deny",
                     "state": detail_five["run"]["state"],
                     "approval_decided": len(events(detail_five, "approval.decided")),
                     "execution_receipts": []})
        session.send("\x1b")
        time.sleep(0.3)
        session.pump(0.3)

        run_six, _ = send_prompt(session, app_data, "T2_DELETE")
        barred = wait_pending(service, run_six)
        text = wait_text(session, ["APPROVE CLASS REFUSED", "denied_barred_class"], 20)
        check("APPROVE CLASS REFUSED" in text, "the barred form is shown for delete")
        check("denied_barred_class" in text, "the barred form names the refusal code")
        frame(out, "t2-10-barred-form-120x40.txt", session, "barred delete approval")
        status, refusal = service.request(
            "POST",
            f"/v1/approvals/{barred['id']}/decision",
            {"decision": "approve_class"},
        )
        check(status == 409 and refusal.get("code") == "denied_barred_class",
              "S1.6 refuses approve_class on a barred class")
        time.sleep(1.5)
        still = pending_approval(service, run_six)
        check(still is not None and still.get("state") == "pending",
              "the refused approval is still pending in the store")
        text = wait_text(session, "denied_barred_class", 10)
        check("denied_barred_class" in text, "the barred form remains while the approval is pending")
        session.send("a")
        text = wait_text(session, "executed once", 30)
        check("executed once" in text, "the barred approval can still be approved once")
        detail_six = wait_run_terminal(app_data, run_six)
        executions = [
            receipt
            for _, receipt in receipt_events(detail_six)
            if receipt.get("approval_id") == barred["id"] and receipt.get("kind") == "execution"
        ]
        check(len(executions) == 1, "barred approval approved once executed exactly once")
        payload["refusal"] = refusal
        loop.append({"run_id": run_six, "approval_id": barred["id"], "decision": "approve_once after barred refusal",
                     "refused_decision": "approve_class", "refusal": refusal,
                     "state": detail_six["run"]["state"],
                     "execution_receipts": [item["receipt_id"] for item in executions]})

        session.send("\x0b")
        wait_text(session, "Spend overlay", 10)
        session.send("spend")
        wait_text(session, "Spend overlay", 10)
        session.send("\r")
        text = wait_text(session, "Spend · today", 20)
        check("Spend · today" in text, "Screen 05 opens over the current screen")
        check("Today: $0.00" not in text, "spend never shows unknown as $0.00")
        check("Per-run cap" in text and "Per-day cap" in text, "spend shows the policy caps")
        frame(out, "t2-11-spend-overlay-120x40.txt", session, "spend overlay with caps")
        payload["rollups"] = rollups(app_data)
        payload["spend"] = {"frame": "t2-11-spend-overlay-120x40.txt",
                            "today_shows": "unknown or not recorded, never $0.00",
                            "caps_source": "/v1/policy/caps"}

        session.send("\x03")
        time.sleep(0.2)
        session.send("\x03")
        deadline = time.time() + 15
        while time.time() < deadline and session.proc.poll() is None:
            session.pump(0.1)
        payload["quit"] = {"exit_code": session.proc.poll()}
    finally:
        if session is not None:
            session.close()
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        time.sleep(0.4)
        survivors = executables_alive(sorted(set(pids)))
        if survivors:
            stop_pids(survivors)
            survivors = executables_alive(survivors)
        check(not survivors, "no channel or engine process is left running")
        payload["assertions"] = ASSERTIONS
        payload["frames"] = FRAMES
        payload["survivors"] = survivors
        (out / "t2-live-proof.json").write_text(
            json.dumps(payload, indent=2) + "\n",
            encoding="utf-8",
        )
    print(f"{len(ASSERTIONS)} assertions passed")
    print("T2 LIVE PROOF PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"T2 LIVE PROOF FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
