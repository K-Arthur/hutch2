#!/usr/bin/env python3
"""Static bot/provider/router fixtures for the T3 live proof."""
from __future__ import annotations

import json
from datetime import datetime, timezone
from pathlib import Path

BOTS = [
    ("default", "Hutch", "hutch", "Main assistant & routing"),
    ("idle-bot", "Idle", "ghost bell", "Idle helper"),
    ("working-bot", "Working", "gabble hutch", "Working helper"),
    ("waiting-bot", "Waiting", "hopper hare", "Waiting helper"),
    ("done-bot", "Done", "lantern dove", "Done helper"),
    ("failed-bot", "Failed", "beacon sprite", "Failed helper"),
    ("research", "Scout", "mocha chassis", "Receipts cleanup and triage"),
]

HANDOFF_ITEMS = [
    {
        "id": "item-1",
        "label": "the November receipts folder",
        "content": "~/notes/receipts",
    },
    {
        "id": "item-2",
        "label": "your rule: keep the newest of each vendor",
        "content": "rule body from main",
    },
    {
        "id": "item-3",
        "label": "the duplicate list from run 11",
        "content": "duplicate rows",
    },
]

PRIVATE_TITLE = "Salary negotiation notes for the private chat"
PRIVATE_REPLY = "private reply about salary"
PRIVATE_RUN_ID = "run-private"


def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def provider_record() -> dict:
    live = "2026-12-15T00:00:00.000Z"
    models = []
    for model_id, tier, prompt, completion in [
        ("deepseek-v4-flash", "cheap", 0.00000009, 0.00000036),
        ("claude-haiku-4.5", "balanced", 0.0000008, 0.000004),
    ]:
        models.append(
            {
                "id": model_id,
                "display_name": model_id,
                "metadata_source": "live",
                "fetched_at": live,
                "context_length": 1048576 if model_id == "deepseek-v4-flash" else 200000,
                "max_output_tokens": 16384,
                "tier": tier,
                "pricing": {
                    "currency": "USD",
                    "source": "provider_models_api",
                    "fetched_at": live,
                    "prompt_per_token": prompt,
                    "completion_per_token": completion,
                    "cache_read_per_token": None,
                    "endpoint": None,
                    "model_level": True,
                },
                "supported_parameters": [],
                "modalities": ["text"],
                "caching": {
                    "supported": False,
                    "modes": [],
                    "min_tokens": None,
                    "cache_read_priced": False,
                },
                "tool_formats": [],
            }
        )
    disabled = {
        "enabled": False,
        "use_for": "unused",
        "constraints": [],
    }
    return {
        "contract_version": "1.0.0",
        "provider": {
            "id": "openrouter",
            "kind": "openrouter",
            "display_name": "OpenRouter",
            "api_base": "https://openrouter.ai/api/v1",
            "auth": {"method": "api_key", "credential_ref": "env:OPENROUTER_API_KEY"},
        },
        "fetched_at": live,
        "models": models,
        "routing": {
            "order": [],
            "only": [],
            "ignore": [],
            "sort": "price",
            "max_price": {"prompt": None, "completion": None, "request": None},
            "data_collection": "deny",
            "require_parameters": True,
            "allow_fallbacks": False,
        },
        "fallbacks": [],
        "variants": {
            "floor": {**disabled, "shorthand": ":floor"},
            "nitro": {**disabled, "shorthand": ":nitro"},
            "exacto": {**disabled, "shorthand": ":exacto"},
            "free": {**disabled, "shorthand": ":free"},
        },
        "zdr": {
            "enabled": True,
            "scope": "inference_routing_only",
            "excludes": ["plugins", "web_search"],
            "enforcement": "per_request",
            "provider_flag": "zdr",
            "note": "inference routing only; never plugins or web search",
        },
        "bot_keys": [],
    }


def router_record(model: str) -> dict:
    return {
        "contract_version": "1.0.0",
        "provider_order": ["openrouter"],
        "difficulty_rules": [
            {
                "id": "routine",
                "difficulty": "trivial",
                "tier": "cheap",
                "provider": "openrouter",
                "model": "deepseek-v4-flash",
                "reason": "routine work",
            },
            {
                "id": "hard",
                "difficulty": "hard",
                "tier": "frontier",
                "provider": "openrouter",
                "model": "claude-haiku-4.5",
                "reason": "hard work",
            },
        ],
        "bots": {
            "default": {
                "sticky": True,
                "provider": "openrouter",
                "model": model,
                "variant": None,
                "zdr": None,
            }
        },
        "pinned_notes": {},
    }


def write_bots(app_data: Path) -> None:
    directory = app_data / "bots"
    directory.mkdir(parents=True, exist_ok=True)
    workspace = str(app_data / "workspace")
    for bot_id, name, face, job in BOTS:
        config = {
            "schema_version": "1.0.0",
            "id": bot_id,
            "name": name,
            "face": face,
            "job_description": job,
            "persona": f"persona for {name}",
            "tools": ["file.read", "file.write"],
            "workspace": workspace,
            "schedule": {"kind": "manual"},
            "triggers": [],
            "memory": {"shared_with": []},
        }
        (directory / f"{bot_id}.json").write_text(
            json.dumps(config, indent=2) + "\n", encoding="utf-8"
        )


def write_memory(app_data: Path) -> None:
    memory = app_data / "memory"
    (memory / "bots").mkdir(parents=True, exist_ok=True)
    (memory / "about-you.md").write_text(
        "Keeps receipts by vendor, newest of each.\n", encoding="utf-8"
    )
    (memory / "bots" / "default.md").write_text(
        "Hutch keeps receipts tidy.\n", encoding="utf-8"
    )
