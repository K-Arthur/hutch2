#!/usr/bin/env python3
"""Seeded transcript store builder and independent readers for the T3 live proof."""
from __future__ import annotations

import json
import os
import time
from pathlib import Path

from t2_live_support import write_policy
from t3_live_fixtures import (
    BOTS,
    HANDOFF_ITEMS,
    PRIVATE_REPLY,
    PRIVATE_RUN_ID,
    PRIVATE_TITLE,
    now_iso,
    provider_record,
    router_record,
    write_bots,
    write_memory,
)


class Seed:
    def __init__(self) -> None:
        self.store_seq = 0
        self.run_seq: dict[str, int] = {}
        self.records: list[dict] = []

    def _envelope(self, run_id: str, session_id: str | None, kind: str,
                  source_kind: str, source_ref: str, payload: dict, ts: str) -> dict:
        self.store_seq += 1
        seq = self.run_seq.get(run_id, 0) + 1
        self.run_seq[run_id] = seq
        return {
            "event_id": f"evt-{self.store_seq:06d}",
            "schema_version": "1.2.0",
            "store_seq": self.store_seq,
            "run_id": run_id,
            "run_seq": seq,
            "session_id": session_id,
            "type": kind,
            "occurred_at": ts,
            "recorded_at": ts,
            "source": {
                "kind": source_kind,
                "ref": source_ref,
                "seq": None,
                "direction": None,
            },
            "payload": payload,
        }

    def start(self, run_id: str, bot_id: str, prompt: str, session_id: str,
              ts: str, private: bool = False) -> None:
        payload = {
            "prompt": prompt,
            "bot_id": bot_id,
            "backend": "zeroclaw",
            "provider": "openrouter",
            "model": "deepseek-v4-flash",
            "routing": {"fallback_chain": [], "fallback_index": 0, "variant": None},
            "request_id": f"req-{run_id}",
            "turn": 1,
        }
        if private:
            payload["private"] = True
        record = self._envelope(
            run_id, session_id, "run.started", "hutch", "supervisor", payload, ts
        )
        self.records.append(record)

    def end(self, run_id: str, session_id: str, ts: str,
            stop_reason: str = "end_turn", source_ref: str = "supervisor:completed",
            content: str = "done") -> None:
        payload = {
            "stop_reason": stop_reason,
            "content": content,
            "chunk_count": 1,
            "content_matches": True,
            "ended_at": ts,
            "cost_summary": {
                "run_total_usd": None,
                "priced_tokens": 0,
                "unpriced_tokens": 0,
                "pricing_available": False,
            },
            "terminal": True,
        }
        record = self._envelope(
            run_id, session_id, "run.ended", "hutch", source_ref, payload, ts
        )
        self.records.append(record)

    def approval(self, run_id: str, session_id: str, approval_id: str, ts: str) -> None:
        payload = {
            "approval_id": approval_id,
            "source_approval_id": f"src-{approval_id}",
            "correlated_tool_call_id": None,
            "action": {"class": "write", "tool": "write_file"},
            "target": {"kind": "path", "value": "notes.txt"},
            "command": None,
            "summary": "write notes.txt",
            "summary_truncated": False,
            "cost_so_far": {
                "known": True,
                "amount_usd": 0.001,
                "basis": "hutch_computed",
            },
            "options": ["approve_once", "deny"],
            "expires_at": "2099-12-31T00:00:00.000Z",
            "policy_reason": "park_new_consequential_action",
            "decision_id": f"pd-{approval_id}",
            "requested_at": ts,
        }
        record = self._envelope(
            run_id, session_id, "approval.requested", "hutch", "policy", payload, ts
        )
        self.records.append(record)

    def unmapped(self, run_id: str, source: str, reason: str, raw: dict, ts: str) -> None:
        self.store_seq += 1
        seq = self.run_seq.get(run_id, 0) + 1
        self.run_seq[run_id] = seq
        self.records.append(
            {
                "schema_version": "1.2.0",
                "store_seq": self.store_seq,
                "run_id": run_id,
                "run_seq": seq,
                "record_kind": "unmapped",
                "source": source,
                "reason": reason,
                "raw": raw,
                "mapped": False,
                "recorded_at": ts,
            }
        )


def seed_app_data(app_data: Path) -> dict:
    app_data = Path(app_data)
    for child in ["transcript", "providers", "workspace", "policy"]:
        (app_data / child).mkdir(parents=True, exist_ok=True)
    write_policy(app_data, app_data / "workspace")
    write_bots(app_data)
    write_memory(app_data)
    (app_data / "providers" / "openrouter.json").write_text(
        json.dumps(provider_record(), indent=2) + "\n", encoding="utf-8"
    )
    (app_data / "router.json").write_text(
        json.dumps(router_record("deepseek-v4-flash"), indent=2) + "\n",
        encoding="utf-8",
    )
    ts = now_iso()
    seed = Seed()
    seed.start("run-main", "default", "morning brief and receipts cleanup", "sess-main", ts)
    seed.end("run-main", "sess-main", ts,
             content="3 duplicates found in the receipts folder")
    seed.start(PRIVATE_RUN_ID, "default", PRIVATE_TITLE, "sess-private", ts, private=True)
    seed.end(PRIVATE_RUN_ID, "sess-private", ts, content=PRIVATE_REPLY)
    seed.start("run-handoff", "research", "receipts cleanup", "sess-handoff", ts)
    seed.unmapped("run-handoff", "hutch:handoff", "job-chat hand-off", {
        "from_chat": "main",
        "to_bot": "research",
        "task": "receipts cleanup",
        "items": HANDOFF_ITEMS,
    }, ts)
    seed.end("run-handoff", "sess-handoff", ts, content="all receipts kept")
    seed.start("run-working", "working-bot", "work in progress", "sess-working", ts)
    seed.start("run-done", "done-bot", "finished work", "sess-done", ts)
    seed.end("run-done", "sess-done", ts, content="finished cleanly")
    seed.start("run-failed", "failed-bot", "failed work", "sess-failed", ts)
    seed.end("run-failed", "sess-failed", ts, stop_reason="error",
             source_ref="supervisor:failed", content="failed")
    seed.start("run-waiting", "waiting-bot", "waiting work", "sess-waiting", ts)
    seed.approval("run-waiting", "sess-waiting", "approval-waiting", ts)
    path = app_data / "transcript" / "events.jsonl"
    path.write_text(
        "".join(json.dumps(record, separators=(",", ":")) + "\n" for record in seed.records),
        encoding="utf-8",
    )
    return {
        "events": str(path),
        "bots": {bot_id: {"name": name, "face": face, "job": job}
                 for bot_id, name, face, job in BOTS},
        "five_states": {
            "idle-bot": "idle",
            "working-bot": "working",
            "waiting-bot": "waiting on you",
            "done-bot": "done",
            "failed-bot": "failed",
        },
        "handoff": {
            "run_id": "run-handoff",
            "from_chat": "main",
            "to_bot": "research",
            "task": "receipts cleanup",
            "items": HANDOFF_ITEMS,
        },
        "private": {
            "run_id": PRIVATE_RUN_ID,
            "session_id": "sess-private",
            "title": PRIVATE_TITLE,
            "reply": PRIVATE_REPLY,
        },
        "public_chat_count": 6,
        "search_receipts": {"chats": 2, "bots": 1, "runs": 2, "memory": 2},
        "provider_models": ["claude-haiku-4.5", "deepseek-v4-flash"],
        "current_model_before": "deepseek-v4-flash",
        "target_model": "claude-haiku-4.5",
    }


def read_records(events_path: Path) -> list[dict]:
    return [
        json.loads(line)
        for line in Path(events_path).read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def independent_presence(events_path: Path) -> dict[str, str]:
    records = read_records(events_path)
    starts: dict[str, str] = {}
    order: list[str] = []
    ended: dict[str, tuple[str, str]] = {}
    requests: dict[str, str] = {}
    decided: set[str] = set()
    for record in records:
        kind = record.get("type")
        run_id = record.get("run_id")
        if kind == "run.started" and run_id:
            starts[run_id] = (record.get("payload") or {}).get("bot_id") or ""
            order.append(run_id)
        elif kind == "run.ended" and run_id:
            payload = record.get("payload") or {}
            source = (record.get("source") or {}).get("ref") or ""
            ended[run_id] = (payload.get("stop_reason") or "", source)
        elif kind == "approval.requested" and run_id:
            approval_id = (record.get("payload") or {}).get("approval_id")
            if approval_id:
                requests[approval_id] = run_id
        elif kind in {"approval.decided", "approval.expired", "approval.withdrawn"}:
            approval_id = (record.get("payload") or {}).get("approval_id")
            if approval_id:
                decided.add(approval_id)
    pending_runs = {run_id for approval_id, run_id in requests.items() if approval_id not in decided}
    result = {}
    for bot_id in [bot_id for bot_id, _, _, _ in BOTS]:
        bot_runs = [run_id for run_id in order if starts.get(run_id) == bot_id]
        if not bot_runs:
            result[bot_id] = "idle"
            continue
        if any(run_id in pending_runs for run_id in bot_runs):
            result[bot_id] = "waiting on you"
            continue
        if any(run_id not in ended for run_id in bot_runs):
            result[bot_id] = "working"
            continue
        stop_reason, source = ended[bot_runs[-1]]
        if stop_reason == "end_turn":
            result[bot_id] = "done"
        elif stop_reason == "cancelled":
            result[bot_id] = "idle"
        elif stop_reason:
            result[bot_id] = "failed"
        else:
            result[bot_id] = "idle"
    return result


def independent_handoff(events_path: Path, run_id: str) -> dict:
    for record in read_records(events_path):
        if (
            record.get("run_id") == run_id
            and record.get("source") == "hutch:handoff"
            and record.get("reason") == "job-chat hand-off"
        ):
            return record.get("raw") or {}
    raise RuntimeError(f"handoff record for {run_id} not found")


def env_for(port: int, token: str, app_data: Path) -> dict[str, str]:
    env = dict(os.environ)
    env.pop("HUTCH_DAEMON_BIN", None)
    env.update({
        "HUTCH_APP_DATA": str(app_data),
        "HUTCH_DAEMON_URL": f"http://127.0.0.1:{port}",
        "HUTCH_CHANNEL_TOKEN": token,
        "TERM": "xterm-256color",
        "COLORTERM": "truecolor",
    })
    return env


def wait_bot_model(service, model: str) -> dict:
    last = {}
    for _ in range(30):
        status, last = service.request("GET", "/v1/bots/default")
        if status == 200 and ((last.get("model") or {}).get("model") == model):
            return last
        time.sleep(0.1)
    return last


def handoff_bullets(text: str) -> list[str]:
    bullets = []
    for line in text.splitlines():
        for marker in ("│· ", "|· "):
            index = line.find(marker)
            if index < 0:
                continue
            body = line[index + len(marker):].rstrip()
            while body.endswith(("│", "|")):
                body = body[:-1].rstrip()
            bullets.append(body)
            break
    return bullets
