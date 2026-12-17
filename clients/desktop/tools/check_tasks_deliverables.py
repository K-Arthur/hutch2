#!/usr/bin/env python3
"""Prove S2.10 Tasks and deliverables end to end.

A real scheduled run fires against the real daemon scheduler, supervisor,
policy gate, transcript store and desktop shell. The scripted ACP parks one
action, the user approves it inside the task chat, a standing rule allows the
second action, and the run completes. The proof checks: the scheduled task page
names its rule from the records in plain language, deciding in the chat moves
the task in Tasks with no second edit, the deliverable draft carries its prompt
and sources, the workspace and export folder stay untouched until an explicit
Export, and attaching an outside file asks first every time.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from channel_harness import (
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    run_selftest,
    survivors,
)
from tasks_check_support import (
    all_events,
    events_of_type,
    snapshot,
    wait_for_parked_run,
    write_bot,
    write_outside_file,
    write_policy,
    write_source,
)

ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def prepare() -> dict:
    root = fresh_dir("hutch-s210")
    app_data = root / "app-data"
    workspace = app_data / "workspace"
    workspace.mkdir(parents=True, exist_ok=True)
    (workspace / "keep.txt").write_text("a user's existing workspace file\n", encoding="utf-8")
    write_policy(app_data, workspace)
    write_bot(app_data)
    source = write_source(root / "source")
    outside = write_outside_file(root / "outside")
    return {
        "root": root,
        "app_data": app_data,
        "workspace": workspace,
        "source": source,
        "outside": outside,
        "export_root": root / "exports",
    }


def create_rule(service: Serve) -> dict:
    status, rule = service.request(
        "POST",
        "/v1/standing-rules",
        {
            "action_class": "execute",
            "scope_kind": "action_class",
            "scope_value": "execute",
            "expires_at": "2027-01-01T00:00:00Z",
            "max_uses": 100,
        },
    )
    check(status == 201 and rule.get("id"), f"standing rule created ({status})")
    return rule


def check_scheduled_records(detail: dict, rule_id: str) -> dict:
    check(detail["run"]["state"] == "completed", "scheduled run completed")
    check(detail["run"]["stop_reason"] == "end_turn", "scheduled run ended end_turn")
    started = events_of_type(detail, "run.started")[0]
    check(started["source"]["ref"] == "schedule:alpha", "run.started names schedule:alpha")
    schedule = [
        record
        for record in detail.get("unmapped", [])
        if record.get("source") == "hutch:scheduler" and record.get("reason") == "schedule run"
    ]
    check(len(schedule) == 1, "the run carries its schedule run record")
    raw = schedule[0]["raw"]
    check(raw.get("schedule", {}).get("expression") == "* * * * *", "schedule expression recorded")
    check(raw.get("schedule", {}).get("timezone") == "UTC", "schedule timezone recorded")
    decisions = [
        event["payload"]["decision"]
        for event in events_of_type(detail, "policy.decision")
        if event.get("payload", {}).get("decision")
    ]
    allowed = [
        decision
        for decision in decisions
        if decision.get("reason_code") == "allowed_by_standing_rule"
    ]
    check(len(allowed) == 1, "one action was allowed by a standing rule")
    check(allowed[0]["matched_rule"]["id"] == rule_id, "the policy record names the created rule")
    decision_id = allowed[0]["decision_id"]
    used = [
        event["payload"]
        for event in events_of_type(detail, "standing_rule")
        if event.get("payload", {}).get("event") == "used"
    ]
    check(len(used) == 1 and used[0]["rule_id"] == rule_id, "standing_rule used names the rule")
    check(used[0]["decision_id"] == decision_id, "used record and policy decision share decision_id")
    approved = events_of_type(detail, "approval.decided")
    check(
        any(event["payload"]["decision"] == "approve_once" for event in approved),
        "the first action was approved once in the chat",
    )
    tools = [event["payload"]["tool_name"] for event in events_of_type(detail, "tool.executed")]
    check(tools == ["write_file", "shell"], f"tool executions recorded in order: {tools}")
    return {"decision_id": decision_id, "tools": tools, "schedule": raw}


def check_permission(details: dict, records: dict, rule_id: str) -> None:
    permission = details["permission"]
    schedule = permission["schedule_sentence"]
    check("Scheduled to run every minute" in schedule and "UTC" in schedule, "schedule is plain language")
    bot_line = " ".join(permission["bot_lines"])
    check("Runs as Mail, with tools: write_file, shell, read_file." in bot_line, "bot tool set is named")
    posture = " ".join(permission["posture_lines"])
    check("Writes need your approval: writing files, running commands." in posture, "posture tier named")
    check("Always asks you first: sending messages, deleting files." in posture, "parked classes named")
    rule = permission["standing_rule"]
    sentence = rule["sentence"]
    check("standing rule" in sentence.lower(), "rule sentence uses plain words")
    check("run commands" in sentence and "100 uses" in sentence, "rule sentence names what it allowed")
    check("1 Jan 2027" in sentence, "rule sentence names its expiry")
    check(rule_id not in sentence, "rule sentence does not leak the rule id")
    check("allowed_by_standing_rule" not in sentence, "rule sentence does not leak a policy code")
    check(rule["rule_id"] == rule_id, "rendered rule traces to the created rule id")
    check(rule["decision_id"] == records["decision_id"], "rendered rule traces to the policy decision")


def check_deliverable(details: dict, detail: dict, paths: dict, draft_id: str) -> dict:
    draft_dir = paths["app_data"] / "drafts"
    markdown = draft_dir / f"{draft_id}.md"
    meta_path = draft_dir / f"{draft_id}.meta.json"
    check(markdown.is_file() and meta_path.is_file(), "the deliverable lives in the drafts folder")
    meta = json.loads(meta_path.read_text(encoding="utf-8"))
    check(meta["run_id"] == detail["run"]["id"], "draft metadata names the producing run")
    check(meta["chat_id"] == details["task_id"], "draft metadata names the task chat")
    prompt = detail["run"]["prompt"]
    check(meta["prompt"] == prompt, "draft metadata carries the prompt")
    check(prompt in markdown.read_text(encoding="utf-8") or "Scheduled report" in markdown.read_text(encoding="utf-8"), "draft has content")
    executed = events_of_type(detail, "tool.executed")
    labels = [item["label"] for item in meta["source_items"]]
    check(labels == [event["payload"]["tool_name"] for event in executed], "draft sources trace to tool records")
    check(all(item["seq"] is not None for item in meta["source_items"]), "each draft source keeps its record seq")
    proof = details["deliverable"]
    check(proof["prompt"] == prompt, "the deliverable page shows its prompt")
    check(len(proof["sources"]) == len(executed), "the deliverable page lists its sources")
    check(all("Open record" in source["text"] for source in proof["sources"]), "sources are openable")
    check(proof["run_href"] == f"#/runs/{detail['run']['id']}", "producing run link is present")
    check(proof["chat_href"] == f"#/chat/{details['task_id']}", "from-chat link is present")
    check(proof["versions"] >= 1, "versions panel is present")
    return meta


def check_attachment(details: dict, paths: dict) -> None:
    check(details["attachment"]["asked_twice"] is True, "outside file asked first every time")
    check("asked a second time" in " ".join(details.get("steps", [])), "second ask recorded in steps")
    index = paths["app_data"] / "attachments" / "attachments.json"
    check(index.is_file(), "attachments index exists after Allow")
    stored = json.loads(index.read_text(encoding="utf-8"))
    match = [item for item in stored if item["file"]["id"] == details["attachment"]["allowed_file_id"]]
    check(len(match) == 1, "the allowed attachment is recorded in Files from-you")
    check(match[0]["path"] == str(paths["outside"].resolve()), "attachment points to the outside file")
    check(match[0]["file"]["made_by"] == "you", "attachment is marked as yours")
    check(match[0]["file"]["chat_id"] == details["task_id"], "attachment records its chat")
    check(paths["outside"].read_bytes() == b"\x89PNG\r\n\x1a\nfixture floor plan bytes", "outside file unchanged")


def export_check(service: Serve, paths: dict, draft_id: str, details: dict) -> dict:
    markdown = paths["app_data"] / "drafts" / f"{draft_id}.md"
    draft_before = snapshot(paths["app_data"] / "drafts")
    workspace_before = snapshot(paths["workspace"])
    root_before = snapshot(paths["export_root"])
    check(root_before == {}, "the export folder is untouched before Export")
    report = run_selftest(
        service,
        paths["app_data"],
        "deliverable-export",
        timeout=120,
        extra_env={
            "HUTCH_SELFTEST_FILE_ID": draft_id,
            "HUTCH_EXPORT_ROOT": str(paths["export_root"]),
        },
    )
    check(report.get("passed") is True, f"deliverable-export selftest passed: {report.get('details')}")
    details["steps"] = (details.get("steps") or []) + (report.get("steps") or [])
    exported = Path(report["details"]["export_path"])
    check(exported.is_file(), "Export wrote the deliverable file")
    check(paths["export_root"].resolve() in exported.resolve().parents, "export landed in the export folder")
    check(exported.read_text(encoding="utf-8") == markdown.read_text(encoding="utf-8"), "export matches the draft")
    sidecar = exported.with_name(exported.name + ".hutch.json")
    check(sidecar.is_file(), "export carries its prompt and sources sidecar")
    meta = json.loads(sidecar.read_text(encoding="utf-8"))
    check(meta.get("prompt") and meta.get("sources"), "export sidecar carries prompt and sources")
    check(meta.get("producing_run") == details["run_id"], "export sidecar names the producing run")
    check(snapshot(paths["workspace"]) == workspace_before, "workspace stayed untouched through Export")
    check(snapshot(paths["app_data"] / "drafts") == draft_before, "draft stayed untouched through Export")
    check(snapshot(paths["export_root"]) != root_before, "export folder changed only on explicit Export")
    check("not live" in report["details"]["share_notice"], "share stayed local and honest")
    return {
        "export_path": str(exported),
        "sidecar_path": str(sidecar),
        "share_notice": report["details"]["share_notice"],
        "workspace_before": workspace_before,
        "workspace_after": snapshot(paths["workspace"]),
        "export_before": root_before,
        "export_after": snapshot(paths["export_root"]),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    paths = prepare()
    service = Serve(paths["app_data"], require_key=False, source=paths["source"])
    pids = service.pids()
    payload = None
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        rule = create_rule(service)
        rule_id = rule["id"]
        parked = wait_for_parked_run(service)
        check(parked["run"]["state"] == "waiting_approval", "the scheduled run parked for approval")
        # The every-minute schedule keeps firing; pause it so the Tasks state
        # after the chat decision is deterministic and no second run starts.
        status, _ = service.request("PATCH", "/v1/bots/alpha", {"schedule": {"kind": "manual"}})
        check(status == 200, f"the routine was paused after its first run ({status})")
        initial_workspace = snapshot(paths["workspace"])
        check(paths["export_root"].exists() is False, "export folder absent before any work")
        report = run_selftest(
            service,
            paths["app_data"],
            "tasks",
            timeout=180,
            extra_env={
                "HUTCH_SELFTEST_ATTACH_PATH": str(paths["outside"]),
                "HUTCH_EXPORT_ROOT": str(paths["export_root"]),
            },
        )
        check(report.get("passed") is True, f"tasks selftest passed: {report.get('details')} steps: {report.get('steps')}")
        details = report["details"]
        details["steps"] = report.get("steps") or []
        run_id = details["run_id"]
        check(details["before_state"] == "needs-you" and details["after_state"] == "finished", "chat decision moved the task from Needs you to Finished")
        check(snapshot(paths["workspace"]) == initial_workspace, "workspace untouched after the chat decision")
        check(snapshot(paths["export_root"]) == {}, "export folder untouched before Export")
        check(not (paths["app_data"] / "tasks").exists(), "no separate task record was written")
        check(not any(path.name.startswith("tasks") for path in paths["app_data"].rglob("*")), "no task store exists")
        detail = service.detail(run_id)
        records = check_scheduled_records(detail, rule_id)
        check_permission(details, records, rule_id)
        expected = sorted(int(record["run_seq"]) for record in all_events(detail))
        log = details["action_log"][0]
        check(log["rendered"] == expected and log["records"] == len(expected), "action log covers every record")
        check("standing rule used" in log["log_text"].lower(), "action log shows the standing-rule use")
        meta = check_deliverable(details, detail, paths, details["deliverable"]["file_id"])
        check_attachment(details, paths)
        exported = export_check(service, paths, details["deliverable"]["file_id"], details)
        payload = {
            **base_evidence(),
            "source_kind": "scheduled run through the real daemon scheduler, scripted ACP, policy gate and desktop shell",
            "selftest_steps": details["steps"],
            "task": {
                "task_id": details["task_id"],
                "before_state": details["before_state"],
                "after_state": details["after_state"],
                "run_id": run_id,
            },
            "standing_rule_id": rule_id,
            "permission": details["permission"],
            "action_log": details["action_log"],
            "deliverable": {
                **details["deliverable"],
                "metadata": meta,
                "export": exported,
            },
            "attachment": details["attachment"],
            "filesystem": {
                "workspace_before": initial_workspace,
                "workspace_after": snapshot(paths["workspace"]),
                "drafts_dir": str(paths["app_data"] / "drafts"),
                "export_before": {},
                "export_after": exported["export_after"],
            },
        }
        print(f"scheduled run: {run_id}; rule {rule_id}; {len(ASSERTIONS)} assertions")
    finally:
        pids.extend(service.pids())
        service.shutdown()
    check(not survivors(pids), "no daemon or helper process is left running")
    if payload is not None:
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = []
        evidence("tasks-deliverables.json", payload)
    print("TASKS DELIVERABLES CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
