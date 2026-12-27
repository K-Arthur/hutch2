#!/usr/bin/env python3
"""Measure the conversations performance budget on a 20,000-record store.

The fixture is the baseline harness's deterministic run store plus
conversation records (C3 1.6): `--conversations` direct conversations of
`--messages` messages each. With the daemon's engine idle the script times
daemon startup to listening, `GET /v1/conversations?limit=50` and
`POST /v1/conversations/{id}/messages` to 202, each on fresh connections, and
compares the p95 of each against the budget in the agents, bots and
conversations blueprint (200 ms, 60 ms and 50 ms).
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from fixture_store import write_store  # noqa: E402
from perf_daemon import Daemon  # noqa: E402
from perf_environment import ROOT, load_state, median_p95, request_json  # noqa: E402

BUDGET_MS = {"startup": 200.0, "list": 60.0, "post": 50.0}
TOKEN = "perf-conversations-token-0123456789"


def conversation_records(start_seq: int, conversations: int, messages: int) -> list[dict]:
    """Deterministic conversation records continuing the store sequence."""
    records: list[dict] = []
    seq = start_seq
    for index in range(conversations):
        conversation = f"conv-0000000000000-{index:06d}"
        at = f"2026-12-20T{index // 60 % 24:02d}:{index % 60:02d}:00Z"
        bodies = [
            ("conversation.created", {"kind": "dm", "title": f"Chat {index}", "lead_agent_id": "default",
                                      "mention_rule": "lead", "parent_id": None, "origin": None}),
            ("participant.joined", {"participant": {"kind": "agent", "id": "default"}, "role": "lead"}),
        ]
        for number in range(messages):
            author = {"kind": "user", "id": None} if number % 2 == 0 else {"kind": "agent", "id": "default"}
            bodies.append(("message.posted", {
                "message_id": f"msg-{index:06d}-{number:04d}", "author": author,
                "content": [{"type": "text", "text": f"message {number} in chat {index}"}],
                "mentions": [], "in_reply_to": None, "run_id": None,
            }))
        for conv_seq, (kind, payload) in enumerate(bodies, start=1):
            seq += 1
            records.append({
                "event_id": f"evt-{seq:06d}", "schema_version": "1.6.0", "store_seq": seq, "type": kind,
                "occurred_at": at, "recorded_at": at,
                "source": {"kind": "hutch", "ref": "hutch:conversations", "seq": None, "direction": None},
                "payload": {"conversation_id": conversation, "conv_seq": conv_seq, **payload},
            })
    return records


def build(app_data: Path, records: int, conversations: int, messages: int) -> tuple[int, str]:
    """Write the fixture; returns the total record count and one conversation id."""
    path = write_store(records, app_data)
    lines = path.read_text(encoding="utf-8").splitlines()
    last = max(json.loads(line)["store_seq"] for line in lines)
    extra = conversation_records(last, conversations, messages)
    with path.open("a", encoding="utf-8") as handle:
        for record in extra:
            handle.write(json.dumps(record, separators=(",", ":")) + "\n")
    return len(lines) + len(extra), extra[0]["payload"]["conversation_id"]


def sample(port: int, method: str, path: str, body: dict | None, trials: int, want: int) -> dict:
    """Two warm-ups, then `trials` fresh-connection samples."""
    values = []
    for index in range(trials + 2):
        status, elapsed, raw = request_json(port, TOKEN, method, path, 30, body)
        if status != want:
            raise RuntimeError(f"{method} {path} answered {status}: {raw[:200]!r}")
        if index >= 2:
            values.append(elapsed)
    return median_p95(values)


def measure(binary: Path, app_data: Path, conversation: str, trials: int) -> dict:
    startups = []
    for _ in range(trials):
        daemon = Daemon(binary, app_data, TOKEN)
        startups.append(daemon.startup_ms)
        daemon.shutdown()
    daemon = Daemon(binary, app_data, TOKEN)
    try:
        listed = sample(daemon.port, "GET", "/v1/conversations?limit=50", None, trials, 200)
        posted = sample(daemon.port, "POST", f"/v1/conversations/{conversation}/messages",
                        {"text": "budget check"}, min(trials, 18), 202)
    finally:
        daemon.shutdown()
    return {"startup": median_p95(startups), "list": listed, "post": posted}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=ROOT / "target" / "release" / "hutch-daemon")
    parser.add_argument("--records", type=int, default=20_000)
    parser.add_argument("--conversations", type=int, default=100)
    parser.add_argument("--messages", type=int, default=20)
    parser.add_argument("--trials", type=int, default=9)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="hutch-perf-conv-") as scratch:
        app_data = Path(scratch) / "app-data"
        total, conversation = build(app_data, args.records, args.conversations, args.messages)
        results = measure(args.binary, app_data, conversation, args.trials)
    report = {
        "records": total,
        "conversations": args.conversations,
        "load": load_state(),
        "results": results,
        "budget_ms": BUDGET_MS,
        "within_budget": {key: results[key]["p95"] <= BUDGET_MS[key] for key in BUDGET_MS},
    }
    text = json.dumps(report, indent=2)
    if args.out:
        args.out.write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0 if all(report["within_budget"].values()) else 1


if __name__ == "__main__":
    sys.exit(main())
