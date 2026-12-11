#!/usr/bin/env python3
"""Parse the S0.4 combined ACP record into the C3 transcript event shape.

The raw record is the S0.2/S0.3 ACP trace (every client and server line, in
arrival order) plus the ZeroClaw cost-ledger rows attributed to the same ACP
conversation. The parser is total by construction: every raw entry produces
exactly one parsed C3 event or one explicit unmapped entry, so
``raw_entries == parsed_events + unmapped_entries``.

C3 event types and required fields are the eight named in BUILD-PLAN section
2. A field the source cannot supply is ``null`` and is listed in ``gaps``.
"""

from __future__ import annotations

from decimal import Decimal

from s0_4_budget import assemble_result, build_budget
from s0_4_support import DECISIONS, is_turn_cancelled, make_event, parse_ts


class C3Parser:
    def __init__(
        self,
        trace: list[dict],
        ledger_path,
        session_id: str,
        pricing: dict | None = None,
        provider_cost: Decimal | None = None,
        provider_source: str | None = None,
        price_source: str | None = None,
        endpoint_comparison: list[dict] | None = None,
    ):
        self.trace = trace
        self.ledger_path = ledger_path
        self.session_id = session_id
        self.pricing = pricing
        self.provider_cost = provider_cost
        self.provider_source = provider_source
        self.price_source = price_source
        self.endpoint_comparison = endpoint_comparison or []
        self.outcomes: list[dict] = []
        self.runs: list[dict] = []
        self.current_run: dict | None = None
        self.pending_requests: dict[object, str] = {}
        self.pending_prompts: dict[object, dict] = {}
        self.pending_approvals: dict[object, dict] = {}
        self.pending_decisions: dict[str, list[str]] = {}
        self.excluded_ledger: list[dict] = []
        self.excluded_budget: list[dict] = []

    def parse(self) -> dict:
        for entry in sorted(self.trace, key=lambda item: int(item.get("seq", 0))):
            self._trace_entry(entry)
        budget_outcomes, self.excluded_budget, self.budget = build_budget(
            self.ledger_path,
            self.session_id,
            self.runs,
            self.pricing,
            self.provider_cost,
            self.provider_source,
            self.price_source,
            self.endpoint_comparison,
        )
        self.outcomes.extend(budget_outcomes)
        self._sort_outcomes()
        events = [o["record"] for o in self.outcomes if o["record_kind"] == "event"]
        unmapped = [o["record"] for o in self.outcomes if o["record_kind"] == "unmapped"]
        ledger_count = sum(
            1
            for o in self.outcomes
            if o["record"].get("source", {}).get("stream") == "zeroclaw.costs"
        )
        return assemble_result(
            events,
            unmapped,
            len(self.trace),
            ledger_count,
            self.session_id,
            self.budget,
            self.runs,
            self.excluded_budget,
        )

    def _emit(self, kind: str, ts: str, source: dict, data: dict, run: dict | None):
        event = make_event(kind, ts, source, data, self.session_id, run)
        self.outcomes.append(
            {"record_kind": "event", "_ts": parse_ts(ts), "record": event}
        )
        return event

    def _unmapped(self, reason: str, source: dict, ts: str, raw: object) -> None:
        self.outcomes.append(
            {
                "record_kind": "unmapped",
                "_ts": parse_ts(ts),
                "record": {"source": source, "ts": ts, "reason": reason, "raw": raw},
            }
        )

    def _trace_entry(self, entry: dict) -> None:
        seq = int(entry.get("seq", 0))
        message = entry.get("message")
        source = {
            "stream": "acp.trace",
            "seq": seq,
            "direction": entry.get("direction"),
        }
        ts = entry.get("ts") or ""
        if not isinstance(message, dict):
            self._unmapped(
                "non-JSON server line; no ACP message to map", source, ts, entry.get("raw")
            )
            return
        method = message.get("method")
        direction = entry.get("direction")
        if method == "session/update":
            self._update(entry, message, source)
        elif method == "session/request_permission":
            self._approval_request(entry, message, source)
        elif method == "session/prompt" and direction == "out":
            self._run_start(entry, message, source)
        elif method in {
            "initialize", "session/new", "session/stop", "session/close"
        } and direction == "out":
            self.pending_requests[message.get("id")] = method
            self._handshake(method, "request", source, ts, message)
        elif direction == "out" and message.get("id") in self.pending_approvals:
            self._approval_decision(entry, message, source)
        elif direction == "in" and message.get("id") in self.pending_prompts:
            self._run_end(entry, message, source)
        elif direction == "in" and message.get("id") in self.pending_requests:
            self._handshake(
                self.pending_requests.pop(message["id"]),
                "response",
                source,
                ts,
                message,
            )
        else:
            self._unmapped(
                f"unrecognized {direction} message (method={method!r}, "
                f"id={message.get('id')!r}); no C3 event type",
                source,
                ts,
                message,
            )

    def _handshake(
        self, method: str, direction: str, source: dict, ts: str, raw: dict
    ) -> None:
        phase = (
            "teardown"
            if method in {"session/stop", "session/close"}
            else "handshake"
        )
        self._unmapped(
            f"{method} {direction}: protocol {phase}; no C3 event type",
            source,
            ts,
            raw,
        )

    def _update(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        update = message.get("params", {}).get("update", {}) or {}
        kind = update.get("sessionUpdate")
        if kind == "agent_message_chunk":
            text = (update.get("content") or {}).get("text", "")
            if self.current_run is not None:
                self.current_run["chunks"].append(text)
            self._unmapped(
                "agent_message_chunk streaming delta: reassembled into "
                "run.ended.content; no standalone C3 event type",
                source,
                ts,
                message,
            )
            return
        if kind == "agent_thought_chunk":
            self._unmapped(
                "agent_thought_chunk reasoning delta: no C3 thought event type",
                source,
                ts,
                message,
            )
            return
        if kind == "tool_call":
            if is_turn_cancelled(update):
                self._unmapped(
                    "synthetic turn-cancelled system event (toolCallId prefix + "
                    "kind=think, not localized marker text): not a tool call and "
                    "no C3 system-event type",
                    source,
                    ts,
                    message,
                )
                return
            self._emit(
                "tool.proposed",
                ts,
                source,
                {
                    "tool_call_id": update.get("toolCallId"),
                    "tool": update.get("name"),
                    "args": update.get("rawInput"),
                    "status": update.get("status"),
                    "title": update.get("title"),
                    "kind": update.get("kind"),
                },
                self.current_run,
            )
            return
        if kind == "tool_call_update":
            self._tool_update(entry, update, source)
            return
        self._unmapped(
            f"session/update {kind!r} has no C3 event type", source, ts, message
        )

    def _tool_update(self, entry: dict, update: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        tool = update.get("name")
        call_id = update.get("toolCallId")
        status = update.get("status")
        output = update.get("rawOutput") or update.get("body") or ""
        decision = self._take_decision(tool)
        denied = "Denied by user" in str(output) or decision == "deny"
        if denied:
            self._emit(
                "receipt.stored",
                ts,
                source,
                {
                    "receipt_id": f"receipt-{call_id}",
                    "kind": "denial",
                    "tool_call_id": call_id,
                    "tool": tool,
                    "status": status,
                    "output": output,
                    "locations": update.get("locations"),
                    "content": update.get("content"),
                    "title": update.get("title"),
                    "kind": update.get("kind"),
                },
                self.current_run,
            )
            return
        self._emit(
            "tool.executed",
            ts,
            source,
            {
                "tool_call_id": call_id,
                "tool": tool,
                "status": status,
                "output": output,
                "receipt": {
                    "kind": "execution",
                    "output": output,
                    "status": status,
                    "embedded": True,
                },
                "locations": update.get("locations"),
                "content": update.get("content"),
                "title": update.get("title"),
                "kind": update.get("kind"),
            },
            self.current_run,
        )

    def _take_decision(self, tool: object) -> str | None:
        queue = self.pending_decisions.get(str(tool), [])
        return queue.pop(0) if queue else None

    def _approval_request(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        params = message.get("params", {}) or {}
        tool_call = params.get("toolCall", {}) or {}
        raw_input = tool_call.get("rawInput") or {}
        tool = raw_input.get("tool") or tool_call.get("name") or "unknown"
        summary = "\n".join(
            item.get("content", {}).get("text", "")
            for item in tool_call.get("content", [])
            if isinstance(item.get("content"), dict)
        )
        self._emit(
            "approval.requested",
            ts,
            source,
            {
                "approval_id": message.get("id"),
                "approval_tool_call_id": tool_call.get("toolCallId"),
                "tool": tool,
                "summary": summary,
                "options": params.get("options", []),
                "status": tool_call.get("status"),
                "kind": tool_call.get("kind"),
                "title": tool_call.get("title"),
            },
            self.current_run,
        )
        self.pending_approvals[message.get("id")] = {"tool": str(tool)}

    def _approval_decision(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        pending = self.pending_approvals.pop(message.get("id"))
        outcome = (message.get("result") or {}).get("outcome") or {}
        option = outcome.get("optionId")
        decision = DECISIONS.get(option, "unknown")
        self._emit(
            "approval.decided",
            ts,
            source,
            {
                "approval_id": message.get("id"),
                "tool": pending["tool"],
                "decision": decision,
                "option_id": option,
                "outcome": outcome,
            },
            self.current_run,
        )
        self.pending_decisions.setdefault(pending["tool"], []).append(decision)

    def _run_start(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        params = message.get("params", {}) or {}
        turn = len(self.runs) + 1
        run = {
            "run_id": f"run-{self.session_id}-t{turn}",
            "turn": turn,
            "request_id": message.get("id"),
            "started_ts": ts,
            "ended_ts": None,
            "prompt": params.get("prompt"),
            "chunks": [],
        }
        self.runs.append(run)
        self.current_run = run
        self.pending_prompts[message.get("id")] = run
        self._emit(
            "run.started",
            ts,
            source,
            {
                "run_id": run["run_id"],
                "turn": turn,
                "prompt": run["prompt"],
                "request_id": run["request_id"],
            },
            run,
        )

    def _run_end(self, entry: dict, message: dict, source: dict) -> None:
        ts = entry.get("ts") or ""
        run = self.pending_prompts.pop(message.get("id"))
        result = message.get("result") or {}
        content = result.get("content") or ""
        joined = "".join(run["chunks"])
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
                "content_matches": joined == content,
                "request_id": message.get("id"),
            },
            run,
        )
        if self.current_run is run:
            self.current_run = None

    def _sort_outcomes(self) -> None:
        self.outcomes.sort(
            key=lambda item: (
                item["_ts"],
                0
                if item["record"].get("source", {}).get("stream") == "acp.trace"
                else 1,
                item["record"].get("source", {}).get("seq")
                or item["record"].get("source", {}).get("line")
                or 0,
            )
        )
        for index, outcome in enumerate(self.outcomes, start=1):
            outcome["record"]["order"] = index

if __name__ == "__main__":
    from s0_4_support import selftest

    selftest()
