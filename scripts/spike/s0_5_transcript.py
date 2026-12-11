#!/usr/bin/env python3
"""OpenCode extensions to the S0.4 C3 parser.

OpenCode follows ACP but differs in ways that matter to the transcript: the
prompt result has no terminal ``content`` field (the text is only in the
stream), token usage arrives as a context ``usage_update``, and a coding tool
proposal is split across a name-only ``tool_call`` and the first
``tool_call_update`` that carries the real arguments. This subclass adds those
without changing the S0.4 parser's ZeroClaw behaviour.
"""

from __future__ import annotations

import json

from s0_4_transcript import C3Parser


class OpenCodeC3Parser(C3Parser):
    def __init__(self, *args, model: str | None = None, **kwargs):
        super().__init__(*args, **kwargs)
        self.model = model
        self._tool_names: dict[object, str | None] = {}
        self._proposed: dict[object, dict] = {}

    def _update(self, entry: dict, message: dict, source: dict) -> None:
        update = message.get("params", {}).get("update", {}) or {}
        kind = update.get("sessionUpdate")
        if kind == "usage_update":
            self._usage_update(entry, update, source)
            return
        if kind == "available_commands_update":
            self._unmapped(
                "available_commands_update capability advertisement; "
                "no C3 event type",
                source,
                entry.get("ts") or "",
                message,
            )
            return
        if kind == "tool_call":
            call_id = update.get("toolCallId")
            name = update.get("name") or update.get("title")
            self._tool_names[call_id] = name
            event = self._emit(
                "tool.proposed",
                entry.get("ts") or "",
                source,
                {
                    "tool_call_id": call_id,
                    "tool": name,
                    "args": update.get("rawInput"),
                    "status": update.get("status"),
                    "title": update.get("title"),
                    "kind": update.get("kind"),
                    "locations": update.get("locations"),
                    "content": update.get("content"),
                },
                self.current_run,
            )
            self._proposed[call_id] = event
            return
        if kind == "tool_call_update":
            self._tool_update(entry, update, source)
            return
        super()._update(entry, message, source)

    def _tool_update(self, entry: dict, update: dict, source: dict) -> None:
        status = str(update.get("status") or "").lower()
        call_id = update.get("toolCallId")
        event = self._proposed.get(call_id)
        if event is not None and not event["data"].get("args_merged"):
            incoming = update.get("rawInput") or {}
            if incoming:
                current = event["data"].get("args")
                merged = dict(current) if isinstance(current, dict) else {}
                merged.update(incoming)
                event["data"]["args"] = merged
            if not event["data"].get("locations") and update.get("locations"):
                event["data"]["locations"] = update.get("locations")
            if not event["data"].get("content") and update.get("content"):
                event["data"]["content"] = update.get("content")
            event["data"]["args_source"] = "tool_call+tool_call_update"
            event["data"]["args_source_seq"] = entry.get("seq")
            event["data"]["args_merged"] = True
        if status in {"pending", "in_progress", "running"}:
            self._unmapped(
                f"tool_call_update status={status}: progress/args update; "
                "no C3 event type",
                source,
                entry.get("ts") or "",
                entry.get("message"),
            )
            return
        if not update.get("name"):
            update["name"] = self._tool_names.get(call_id)
        super()._tool_update(entry, update, source)

    def _usage_update(self, entry: dict, update: dict, source: dict) -> None:
        used = int(update.get("used") or 0)
        size = int(update.get("size") or 0)
        cost = update.get("cost") if isinstance(update.get("cost"), dict) else {}
        run = self.current_run
        self._emit(
            "budget.tick",
            entry.get("ts") or "",
            source,
            {
                "run_id": run["run_id"] if run else None,
                "provider": "openrouter",
                "model": self.model,
                "tokens": {
                    "input": 0,
                    "output": 0,
                    "cached_input": 0,
                    "cache_creation_input": 0,
                    "total": used,
                },
                "context": {"used": used, "size": size},
                "zeroclaw": {
                    "cost_usd": None,
                    "pricing_available": False,
                    "unpriced_tokens": None,
                },
                "opencode_reported_cost_usd": cost.get("amount"),
                "opencode_reported_cost_currency": cost.get("currency"),
                "cost_verified": False,
                "computed_cost_usd": None,
                "computed_cost_source": None,
                "attribution": "opencode.usage_update (context meter)",
            },
            run,
        )

    def _run_end(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        run = self.pending_prompts.pop(message.get("id"))
        result = message.get("result") or {}
        joined = "".join(run["chunks"])
        terminal = result.get("content")
        if terminal is None:
            content = joined
            matches = True
            content_source = "stream"
        else:
            content = terminal
            matches = joined == terminal
            content_source = "terminal"
        run["ended_ts"] = ts
        self._emit(
            "run.ended",
            ts,
            source,
            {
                "run_id": run["run_id"],
                "turn": run["turn"],
                "stop_reason": result.get("stopReason"),
                "content": content,
                "content_chunks": len(run["chunks"]),
                "content_reassembled": joined,
                "content_matches": matches,
                "content_source": content_source,
                "usage": result.get("usage"),
                "request_id": message.get("id"),
            },
            run,
        )
        if self.current_run is run:
            self.current_run = None

    @staticmethod
    def _content_text(update: dict) -> str:
        parts = []
        for item in update.get("content", []):
            if not isinstance(item, dict):
                continue
            text = item.get("text")
            if not isinstance(text, str):
                inner = item.get("content")
                text = inner.get("text") if isinstance(inner, dict) else None
            if isinstance(text, str):
                parts.append(text)
            elif item.get("type") == "diff":
                parts.append(json.dumps(item, sort_keys=True))
        return "\n".join(parts)
