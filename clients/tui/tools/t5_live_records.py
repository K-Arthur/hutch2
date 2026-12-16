#!/usr/bin/env python3
"""Seeded transcript records for the T5 live proof."""
from __future__ import annotations

from pathlib import Path

from t3_live_fixtures import PRIVATE_REPLY, PRIVATE_RUN_ID, PRIVATE_TITLE
from t3_live_support import Seed


def session_unmapped(
    seed: Seed,
    session: str,
    source: str,
    reason: str,
    raw: dict,
    ts: str,
) -> int:
    seed.store_seq += 1
    seq = seed.store_seq
    seed.records.append(
        {
            "schema_version": "1.2.0",
            "store_seq": seq,
            "session_id": session,
            "record_kind": "unmapped",
            "source": source,
            "reason": reason,
            "raw": raw,
            "mapped": False,
            "recorded_at": ts,
        }
    )
    return seq

def build_records(app_data: Path, ts: str) -> dict:
    app_data = Path(app_data)
    watched = app_data / "watched"
    seed = Seed()
    seqs: dict[str, int] = {}

    seed.start("run-wait", "alpha", "waiting work", "sess-wait", ts)
    seqs["wait_start"] = seed.records[-1]["store_seq"]
    seed.approval("run-wait", "sess-wait", "approval-live", ts)
    seqs["approval"] = seed.records[-1]["store_seq"]

    seed.start("run-report", "alpha", "Review the overnight inbox", "sess-report", ts)
    seqs["report_start"] = seed.records[-1]["store_seq"]
    seed.end(
        "run-report",
        "sess-report",
        ts,
        content=(
            "Scheduled report\n\n"
            "Checked the overnight inbox, wrote notes.txt and confirmed the command ran."
        ),
    )
    seqs["report_end"] = seed.records[-1]["store_seq"]

    seed.start("run-sched", "alpha", "Scheduled task", "sess-sched", ts)
    seqs["sched_start"] = seed.records[-1]["store_seq"]
    seed.end(
        "run-sched",
        "sess-sched",
        ts,
        stop_reason="error",
        source_ref="supervisor:failed",
        content="failed",
    )
    seqs["sched_end"] = seed.records[-1]["store_seq"]

    seed.start("run-trig", "alpha", "Webhook job", "sess-trig", ts)
    seqs["trig_start"] = seed.records[-1]["store_seq"]
    seed.end("run-trig", "sess-trig", ts, content="webhook handled")
    seqs["trig_end"] = seed.records[-1]["store_seq"]

    seed.start(
        PRIVATE_RUN_ID,
        "default",
        PRIVATE_TITLE,
        "sess-private",
        ts,
        private=True,
    )
    seqs["private_start"] = seed.records[-1]["store_seq"]
    seed.end(PRIVATE_RUN_ID, "sess-private", ts, content=PRIVATE_REPLY)
    seqs["private_end"] = seed.records[-1]["store_seq"]

    fingerprint = "0 7 * * *|America/Vancouver"
    base = {
        "bot_id": "alpha",
        "schedule_key": "schedule:alpha",
        "fingerprint": fingerprint,
        "expression": "0 7 * * *",
        "timezone": "America/Vancouver",
    }
    armed = {**base, "armed_at": ts, "armed_at_local": "2026-12-15T22:00:00", "status": "armed"}
    seqs["sched_armed"] = session_unmapped(
        seed, "scheduler", "hutch:scheduler", "schedule armed", armed, ts
    )
    fired = {
        **base,
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "status": "fired",
        "run_id": "run-report",
        "skipped_occurrences": 1,
        "firing_id": "schedule:alpha:2026-12-16T14:00:00Z:1",
    }
    seqs["sched_fired"] = session_unmapped(
        seed, "scheduler", "hutch:scheduler", "schedule fired", fired, ts
    )
    skipped = {
        **base,
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "status": "skipped",
        "reason": "bot_busy",
        "existing_run_id": "run-sched",
        "existing_run_state": "failed",
        "skipped_occurrences": 1,
        "firing_id": "schedule:alpha:2026-12-16T14:00:00Z:2",
    }
    seqs["sched_skipped"] = session_unmapped(
        seed, "scheduler", "hutch:scheduler", "schedule skipped", skipped, ts
    )
    trigger = {
        "bot_id": "alpha",
        "trigger_key": "alpha:0",
        "trigger_fingerprint": '{"kind":"webhook","path":"/hooks/job"}',
        "trigger_kind": "webhook",
        "trigger": {"kind": "webhook", "path": "/hooks/job"},
        "fired_at": ts,
        "status": "fired",
        "run_id": "run-trig",
        "firing_id": "trigger:alpha-0:1",
    }
    seqs["trigger_fired"] = session_unmapped(
        seed, "scheduler", "hutch:scheduler", "trigger fired", trigger, ts
    )
    watch_diff = {
        "source_id": "watched-docs",
        "watcher_kind": "folder",
        "source_fingerprint": f"folder|{watched}",
        "observed_at": ts,
        "diff_id": "watch-diff:watched-docs:live-1",
        "wake_required": False,
        "changes": [
            {
                "change": "added",
                "item_id": "fresh.txt",
                "path": str(watched / "fresh.txt"),
                "fingerprint_before": None,
                "fingerprint_after": "abc123",
            }
        ],
        "snapshot": {},
    }
    seqs["watch_diff"] = session_unmapped(
        seed, "watcher", "hutch:watcher", "watch diff", watch_diff, ts
    )
    digest = {
        "digest_id": "digest:2026-12-16T14:00:00Z",
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "timezone": "America/Vancouver",
        "generated_at": ts,
        "window_start": "2026-12-15T14:00:00Z",
        "window_end": "2026-12-16T14:00:00Z",
        "skipped_occurrences": 1,
        "runs": [
            {"run_id": "run-report", "bot_id": "alpha", "state": "completed"},
            {"run_id": "run-sched", "bot_id": "alpha", "state": "failed"},
        ],
        "spend": {
            "known": False,
            "amount_usd": None,
            "basis": "unknown",
            "unknown_runs": ["run-sched"],
        },
        "parked": [{"approval_id": "approval-live", "run_id": "run-wait"}],
        "failed_or_interrupted": [{"run_id": "run-sched", "state": "failed"}],
        "records": [
            seqs["report_start"],
            seqs["report_end"],
            seqs["sched_start"],
            seqs["sched_end"],
            seqs["approval"],
        ],
    }
    seqs["digest"] = session_unmapped(
        seed, "digest", "hutch:digest", "morning digest", digest, ts
    )
    approval_line = {
        "line_id": "approval:approval-live",
        "kind": "approval",
        "text": "Waiting approval approval-live: write notes.txt (write on notes.txt).",
        "source": {
            "kind": "approval",
            "id": "approval-live",
            "run_id": "run-wait",
            "store_seq": seqs["approval"],
            "action_class": "write",
            "action_tool": "write_file",
            "target_kind": "path",
            "target_value": "notes.txt",
            "summary": "write notes.txt",
            "requested_at": ts,
            "expires_at": "2099-12-31T00:00:00.000Z",
            "policy_reason": "park_new_consequential_action",
            "href": "#/approvals?approval=approval-live",
        },
    }
    watcher_line = {
        "line_id": "change:watch-diff:watched-docs:live-1:added:fresh.txt",
        "kind": "watcher_change",
        "text": "folder watched-docs: added fresh.txt",
        "source": {
            "kind": "folder",
            "id": "fresh.txt",
            "watcher_id": "watched-docs",
            "path": str(watched / "fresh.txt"),
            "change": "added",
            "fingerprint_before": None,
            "fingerprint_after": "abc123",
            "diff_id": "watch-diff:watched-docs:live-1",
            "store_seq": seqs["watch_diff"],
            "observed_at": ts,
        },
    }
    run_line = {
        "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-sched",
        "kind": "overnight_run",
        "text": "Overnight run run-sched (alpha) ended failed.",
        "source": {
            "kind": "run",
            "id": "run-sched",
            "digest_id": "digest:2026-12-16T14:00:00Z",
            "store_seq": seqs["digest"],
            "run_records": [seqs["sched_start"], seqs["sched_end"]],
            "href": "#/runs/run-sched",
        },
    }
    report_line = {
        "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-report",
        "kind": "overnight_run",
        "text": "Overnight run run-report (alpha) ended completed.",
        "source": {
            "kind": "run",
            "id": "run-report",
            "digest_id": "digest:2026-12-16T14:00:00Z",
            "store_seq": seqs["digest"],
            "run_records": [seqs["report_start"], seqs["report_end"]],
            "href": "#/runs/run-report",
        },
    }
    private_line = {
        "line_id": "digest:digest:2026-12-16T14:00:00Z:run:run-private",
        "kind": "overnight_run",
        "text": f"Overnight run {PRIVATE_RUN_ID} ended completed: {PRIVATE_TITLE}",
        "source": {
            "kind": "run",
            "id": PRIVATE_RUN_ID,
            "digest_id": "digest:2026-12-16T14:00:00Z",
            "store_seq": seqs["digest"],
            "run_records": [seqs["private_start"], seqs["private_end"]],
        },
    }
    brief = {
        "brief_id": "brief:2026-12-16T14:00:00Z",
        "kind": "morning_brief",
        "scheduled_for": "2026-12-16T14:00:00Z",
        "scheduled_for_local": "2026-12-16T07:00:00",
        "timezone": "America/Vancouver",
        "prepared_at": ts,
        "window_start": "2026-12-15T14:00:00Z",
        "window_end": "2026-12-16T14:00:00Z",
        "skipped_occurrences": 0,
        "no_changes": False,
        "summary": "Morning brief: 1 priorities, 4 overnight changes, 1 waiting approvals.",
        "priorities": [
            {
                "line_id": "priority:approval:approval-live",
                "kind": "priority",
                "subject_kind": "approval",
                "ref": "approval:approval-live",
                "text": "Priority: Waiting approval approval-live: write notes.txt.",
                "source": approval_line["source"],
            }
        ],
        "waiting_approvals": [approval_line],
        "overnight_changes": [watcher_line, run_line, report_line, private_line],
        "standing_rules": {
            "line_id": "standing-rule-audit:2026-12-16T14:00:00Z",
            "kind": "standing_rule_audit",
            "text": "Standing rules in the last 24 hours: 1 created, 0 used, 0 expired, 1 revoked.",
            "source": {
                "kind": "standing_rule",
                "id": "standing-rules:window",
                "rule_ids": ["rule-live-1"],
                "records": [seqs["approval"], seqs["watch_diff"]],
                "window_start": "2026-12-15T14:00:00Z",
                "window_end": "2026-12-16T14:00:00Z",
            },
        },
        "approval_ids": ["approval-live"],
        "records": [
            seqs["approval"],
            seqs["watch_diff"],
            seqs["digest"],
            seqs["report_start"],
            seqs["report_end"],
            seqs["sched_start"],
            seqs["sched_end"],
        ],
    }
    seqs["brief"] = session_unmapped(
        seed, "brief", "hutch:brief", "morning brief", brief, ts
    )
    return {"seed": seed, "seqs": seqs, "brief": brief, "digest": digest, "watcher": watch_diff}
