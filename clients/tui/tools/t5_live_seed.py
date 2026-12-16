#!/usr/bin/env python3
"""Seeded app-data builder for the T5 live proof."""
from __future__ import annotations

import json
from pathlib import Path

from t2_live_support import write_policy
from t3_live_fixtures import PRIVATE_REPLY, PRIVATE_RUN_ID, PRIVATE_TITLE, now_iso, provider_record, router_record
from t5_live_records import build_records

def write_bots(app_data: Path, workspace: Path) -> None:
    directory = app_data / "bots"
    directory.mkdir(parents=True, exist_ok=True)
    config = {
        "schema_version": "1.0.0",
        "id": "alpha",
        "name": "Mail",
        "face": "ghost bell",
        "job_description": "Morning brief",
        "persona": "Mail keeps the overnight inbox moving.",
        "tools": ["read_file", "write_file", "shell"],
        "workspace": str(workspace),
        "schedule": {
            "kind": "cron",
            "expression": "0 7 * * *",
            "timezone": "America/Vancouver",
        },
        "triggers": [{"kind": "webhook", "path": "/hooks/job"}],
        "memory": {"shared_with": []},
    }
    (directory / "alpha.json").write_text(
        json.dumps(config, indent=2) + "\n", encoding="utf-8"
    )


def write_providers(app_data: Path) -> None:
    directory = app_data / "providers"
    directory.mkdir(parents=True, exist_ok=True)
    record = provider_record()
    record["provider"]["auth"]["credential_ref"] = "keychain:hutch/openrouter/default"
    record["bot_keys"] = [
        {
            "bot_id": "default",
            "key_ref": "keychain:hutch/openrouter/default",
            "provider_spend_limit_usd": 2.0,
            "limit_enforced_by": "provider",
            "hutch_cap_usd": 0.5,
        }
    ]
    (directory / "openrouter.json").write_text(
        json.dumps(record, indent=2) + "\n", encoding="utf-8"
    )
    (app_data / "router.json").write_text(
        json.dumps(router_record("deepseek-v4-flash"), indent=2) + "\n",
        encoding="utf-8",
    )


def write_drafts(app_data: Path, seqs: dict[str, int]) -> None:
    directory = app_data / "drafts"
    directory.mkdir(parents=True, exist_ok=True)
    content = (
        "Scheduled report\n\n"
        "Checked the overnight inbox, wrote notes.txt and confirmed the command ran.\n"
    )
    sidecar = {
        "id": "draft-run-report",
        "name": "Overnight review.md",
        "kind": "Draft",
        "size": f"{len(content.encode('utf-8'))} B",
        "status": "needs-you",
        "made_by": "alpha",
        "made_by_name": "Mail",
        "from_chat_id": "task-schedule-alpha",
        "from_chat_title": "Overnight review",
        "when": "2026-12-16T14:00:05Z",
        "filter": "drafts",
        "summary": "Scheduled report",
        "body": [
            "Scheduled report",
            "Checked the overnight inbox, wrote notes.txt and confirmed the command ran.",
        ],
        "columns": [],
        "rows": [],
        "sources": "Sources: 2 records from this run.",
        "source_items": [
            {
                "kind": "tool",
                "label": "write_file",
                "detail": "notes.txt",
                "seq": seqs["report_start"],
                "href": "#/runs/run-report",
            },
            {
                "kind": "tool",
                "label": "shell",
                "detail": "echo hello",
                "seq": seqs["report_end"],
                "href": "#/runs/run-report",
            },
        ],
        "versions": [
            {
                "label": "Version 1 - 2026-12-16T14:00:05Z",
                "note": "Produced by this run",
                "current": True,
            }
        ],
        "exports": [
            {"label": "Markdown", "note": "The same file, as it is"},
            {"label": "Prompt and sources", "note": "Attached as a sidecar"},
        ],
        "prompt": "Review the overnight inbox",
        "run_id": "run-report",
        "chat_id": "task-schedule-alpha",
    }
    (directory / "draft-run-report.meta.json").write_text(
        json.dumps(sidecar, indent=2) + "\n", encoding="utf-8"
    )
    (directory / "draft-run-report.md").write_text(content, encoding="utf-8")

def seed_app_data(app_data: Path) -> dict:
    app_data = Path(app_data)
    workspace = app_data / "workspace"
    watched = app_data / "watched"
    for child in ["transcript", "providers", "desktop", "watchers", "drafts", "watched"]:
        (app_data / child).mkdir(parents=True, exist_ok=True)
    workspace.mkdir(parents=True, exist_ok=True)
    watched.mkdir(parents=True, exist_ok=True)
    write_policy(app_data, workspace)
    policy_path = app_data / "policy" / "policy.json"
    policy = json.loads(policy_path.read_text(encoding="utf-8"))
    policy["caps"] = {
        "per_run_usd": 0.5,
        "per_day_usd": 2.0,
        "per_action_class_usd": {"read": 0.2},
    }
    policy_path.write_text(json.dumps(policy, indent=2) + "\n", encoding="utf-8")
    (app_data / "desktop" / "approvals-settings.json").write_text(
        '{\n  "batch_low_risk": true\n}\n', encoding="utf-8"
    )
    write_bots(app_data, workspace)
    write_providers(app_data)
    watchers = {
        "schema_version": "1.0.0",
        "poll_seconds": 60,
        "wake_bar": {"min_changed_items": 2},
        "sources": [
            {
                "id": "docs",
                "kind": "folder",
                "path": "watched",
                "bot_id": "alpha",
            }
        ],
    }
    (app_data / "watchers" / "config.json").write_text(
        json.dumps(watchers, indent=2) + "\n", encoding="utf-8"
    )
    data = build_records(app_data, now_iso())
    records = data["seed"].records
    events = app_data / "transcript" / "events.jsonl"
    events.write_text(
        "".join(json.dumps(record, separators=(",", ":")) + "\n" for record in records),
        encoding="utf-8",
    )
    seqs = data["seqs"]
    brief = data["brief"]
    digest = data["digest"]
    watch_diff = data["watcher"]
    write_drafts(app_data, seqs)
    return {
        "events": str(events),
        "seqs": seqs,
        "brief": brief,
        "digest": digest,
        "watcher": watch_diff,
        "deliverable": {
            "id": "draft-run-report",
            "prompt": "Review the overnight inbox",
            "name": "Overnight review.md",
            "state": "needs-you",
            "sources": ["write_file notes.txt", "shell echo hello"],
            "content": "Checked the overnight inbox, wrote notes.txt and confirmed the command ran.",
        },
        "private": {
            "run_id": PRIVATE_RUN_ID,
            "title": PRIVATE_TITLE,
            "reply": PRIVATE_REPLY,
        },
        "provider": {
            "id": "openrouter",
            "name": "OpenRouter",
            "key_ref": "keychain:hutch/openrouter/default",
            "models": ["deepseek-v4-flash", "claude-haiku-4.5"],
            "rule": "rule trivial · cheap → openrouter/deepseek-v4-flash",
        },
        "routine": {
            "cadence": "cron 0 7 * * * · America/Vancouver",
            "trigger": "event trigger · webhook /hooks/job",
            "watch": "watcher · folder watched",
            "last": "last: skipped · skipped (bot_busy)",
            "existing_run": "existing run run-sched",
            "digest": "digest:2026-12-16T14:00:00Z",
        },
        "caps": policy["caps"],
        "source": None,
    }
