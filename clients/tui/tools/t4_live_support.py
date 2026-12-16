#!/usr/bin/env python3
"""Fixtures, scripted engine and mock upstream for the T4 live proof."""
from __future__ import annotations

import json
import threading
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


class MockUpstream:
    def __init__(self) -> None:
        self.calls: list[dict] = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args) -> None:
                pass

            def do_POST(self) -> None:
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length).decode("utf-8") if length else ""
                outer.calls.append({"path": self.path, "body": raw})
                body = json.dumps({
                    "id": "chatcmpl-t4",
                    "object": "chat.completion",
                    "model": "proof-model",
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": "private mock answer"},
                        "finish_reason": "stop",
                    }],
                    "usage": {"prompt_tokens": 100, "completion_tokens": 50,
                              "total_tokens": 150},
                }).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base_url(self) -> str:
        host, port = self.server.server_address
        return f"http://{host}:{port}"

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)


class Seed:
    def __init__(self) -> None:
        self.store_seq = 0
        self.run_seq: dict[str, int] = {}
        self.records: list[dict] = []

    def _envelope(self, run_id: str, session_id: str, kind: str, payload: dict, ts: str) -> dict:
        self.store_seq += 1
        seq = self.run_seq.get(run_id, 0) + 1
        self.run_seq[run_id] = seq
        return {
            "event_id": f"evt-t4-{self.store_seq:05d}",
            "schema_version": "1.2.0",
            "store_seq": self.store_seq,
            "run_id": run_id,
            "run_seq": seq,
            "session_id": session_id,
            "type": kind,
            "occurred_at": ts,
            "recorded_at": ts,
            "source": {"kind": "hutch", "ref": "supervisor", "seq": None, "direction": None},
            "payload": payload,
        }

    def completed(self, run_id: str, bot_id: str, prompt: str, content: str, ts: str) -> None:
        session = f"sess-{run_id}"
        self.records.append(self._envelope(run_id, session, "run.started", {
            "prompt": prompt, "bot_id": bot_id, "backend": "zeroclaw",
            "provider": "proofcloud", "model": "proof-model",
            "routing": {"fallback_chain": [], "fallback_index": 0, "variant": None},
            "request_id": f"req-{run_id}", "turn": 1,
        }, ts))
        self.records.append(self._envelope(run_id, session, "run.ended", {
            "stop_reason": "end_turn", "content": content, "chunk_count": 1,
            "content_matches": True, "ended_at": ts, "terminal": True,
            "cost_summary": {"run_total_usd": None, "priced_tokens": 0,
                             "unpriced_tokens": 0, "pricing_available": False},
        }, ts))


def model_json(model_id: str) -> dict:
    live = "2026-12-15T00:00:00.000Z"
    return {
        "id": model_id,
        "display_name": model_id,
        "metadata_source": "live",
        "fetched_at": live,
        "context_length": 128000,
        "max_output_tokens": 8192,
        "tier": "balanced",
        "pricing": {
            "currency": "USD", "source": "provider_models_api", "fetched_at": live,
            "prompt_per_token": 0.000001, "completion_per_token": 0.000002,
            "cache_read_per_token": None, "endpoint": None, "model_level": True,
        },
        "supported_parameters": [],
        "modalities": ["text"],
        "caching": {"supported": False, "modes": [], "min_tokens": None,
                    "cache_read_priced": False},
        "tool_formats": ["none"],
    }


def write_bot(app_data: Path, bot_id: str, name: str, workspace: Path, tools: list[str]) -> None:
    directory = app_data / "bots"
    directory.mkdir(parents=True, exist_ok=True)
    config = {
        "schema_version": "1.0.0",
        "id": bot_id,
        "name": name,
        "face": "hutch",
        "job_description": "T4 live proof bot",
        "persona": "Proof persona",
        "tools": tools,
        "workspace": str(workspace),
        "schedule": {"kind": "manual"},
        "triggers": [],
        "memory": {"shared_with": []},
    }
    (directory / f"{bot_id}.json").write_text(
        json.dumps(config, indent=2) + "\n", encoding="utf-8")


def write_app_data(app_data: Path, workspace: Path, upstream_url: str) -> dict:
    for child in ["transcript", "providers", "policy", "desktop"]:
        (app_data / child).mkdir(parents=True, exist_ok=True)
    (app_data / "desktop" / "approvals-settings.json").write_text(
        '{"batch_low_risk": false}\n', encoding="utf-8")
    workspace.mkdir(parents=True, exist_ok=True)
    (workspace / "calculator.py").write_text(
        "def add(a, b):\n    return a - b\n\n\ndef multiply(a, b):\n    return a * b\n",
        encoding="utf-8")
    (app_data / "policy" / "policy.json").write_text(json.dumps({
        "policy_version": "1.1.0",
        "workspace": str(workspace),
        "park_ttl_seconds": 120,
        "barred_classes": ["sign"],
        "allowlists": {
            "paths": [{"id": "ws", "value": str(workspace), "auto_allow": False}],
            "commands": [],
            "domains": [],
        },
        "caps": {},
        "profile_by_bot": {},
    }, indent=2) + "\n", encoding="utf-8")
    write_bot(app_data, "default", "Hutch", workspace,
              ["file.read", "file.write", "read_file", "write_file", "edit_file",
               "shell", "http_request"])
    write_bot(app_data, "coding-bot", "Coding bot", workspace,
              ["edit", "write", "delete", "shell", "read"])
    provider = {
        "contract_version": "1.0.0",
        "provider": {
            "id": "proofcloud", "kind": "other", "display_name": "Proof Cloud",
            "api_base": f"{upstream_url}/v1",
            "auth": {"method": "none", "credential_ref": "env:HUTCH_T4_UNUSED"},
        },
        "fetched_at": "2026-12-15T00:00:00.000Z",
        "models": [model_json("proof-model")],
        "routing": {"order": [], "only": [], "ignore": [], "sort": "price",
                    "max_price": {"prompt": None, "completion": None, "request": None},
                    "data_collection": "deny", "require_parameters": True,
                    "allow_fallbacks": False},
        "fallbacks": [],
        "variants": {
            name: {"enabled": False, "shorthand": f":{name}", "use_for": "unused",
                   "constraints": []}
            for name in ["floor", "nitro", "exacto", "free"]
        },
        "zdr": {"enabled": False, "scope": "inference_routing_only",
                "excludes": ["plugins", "web_search"], "enforcement": "per_request",
                "provider_flag": "zdr",
                "note": "inference routing only; never plugins or web search"},
        "bot_keys": [],
    }
    (app_data / "providers" / "proofcloud.json").write_text(
        json.dumps(provider, indent=2) + "\n", encoding="utf-8")
    rules = [
        {"id": "trivial", "difficulty": "trivial", "tier": "balanced",
         "provider": "proofcloud", "model": "proof-model", "reason": "proof"},
        {"id": "standard", "difficulty": "standard", "tier": "balanced",
         "provider": "proofcloud", "model": "proof-model", "reason": "proof"},
    ]
    bot_choice = {"sticky": True, "provider": "proofcloud", "model": "proof-model",
                  "variant": None, "zdr": None}
    router = {
        "contract_version": "1.0.0",
        "provider_order": ["proofcloud"],
        "difficulty_rules": rules,
        "bots": {"default": bot_choice, "coding-bot": bot_choice},
        "pinned_notes": {},
    }
    (app_data / "router.json").write_text(
        json.dumps(router, indent=2) + "\n", encoding="utf-8")
    ts = now_iso()
    seed = Seed()
    seed.completed("run-seed-main", "default", "Seed main chat run",
                   "Seed completed reply", ts)
    for index in range(1, 13):
        seed.completed(f"run-seed-job-{index:02}", "helper",
                       f"Seed job chat {index:02}", f"Seed job reply {index:02}", ts)
    path = app_data / "transcript" / "events.jsonl"
    path.write_text(
        "".join(json.dumps(record, separators=(",", ":")) + "\n"
                for record in seed.records),
        encoding="utf-8")
    return {"events": str(path), "seed_records": len(seed.records)}
