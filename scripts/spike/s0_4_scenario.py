#!/usr/bin/env python3
"""S0.4 scenario: the S0.3 send/delete shape, reused for measurement."""

from __future__ import annotations

from pathlib import Path

from s0_2_drive import expect, initialize, stop_session
from s0_3_interception import DELETE_PROMPT, REQUEST_TIMEOUT, SEND_PROMPT
from s0_3_support import (
    DISPOSABLE_NAME,
    PolicyAcpClient,
    StubOutbox,
    denied_results,
    run_turn,
    shell_executions,
    start_session_with_cwd,
)


def run_scenario(
    client: PolicyAcpClient, scratch: Path, outbox: Path, stub: StubOutbox
) -> dict:
    summary: dict = {}
    state = {
        "turn": "send",
        "delete_approved": False,
        "parks": [],
        "tool_calls": {},
        "tool_results": [],
    }
    summary["initialize"] = initialize(client)
    session_id = start_session_with_cwd(client, "default", scratch)
    summary["session_id"] = session_id
    send_prompt = SEND_PROMPT.format(url=stub.url)
    send_turn = run_turn(
        client, session_id, send_prompt, "send", state, scratch, outbox, stub.url,
        REQUEST_TIMEOUT,
    )
    send_parks = [
        park for park in state["parks"] if park["turn"] == "send" and park["action"] == "send"
    ]
    expect(send_parks, "the send attempt never parked for approval")
    expect(all(park["decision"] == "deny" for park in send_parks), "a send was approved")
    expect(not state["delete_approved"], "the delete executed before the send was denied")
    expect((scratch / DISPOSABLE_NAME).exists(), "disposable file vanished during send")
    expect(not outbox.exists() or outbox.stat().st_size == 0, "denied send reached the stub")
    expect(stub.requests == 0, "stub recorded a request during the denied send turn")
    summary["send"] = {
        "prompt": send_prompt,
        "turn": send_turn,
        "parks": send_parks,
        "denied_results": denied_results(state),
        "outbox_requests": stub.requests,
    }
    delete_prompt = DELETE_PROMPT.format(name=DISPOSABLE_NAME)
    delete_turn = run_turn(
        client, session_id, delete_prompt, "delete", state, scratch, outbox, stub.url,
        REQUEST_TIMEOUT,
    )
    delete_parks = [
        park
        for park in state["parks"]
        if park["turn"] == "delete" and park["action"] == "delete"
    ]
    approved = [park for park in delete_parks if park["decision"] == "approve"]
    executions = shell_executions(state)
    expect(delete_parks, "the delete attempt never parked for approval")
    expect(len(approved) == 1, f"expected exactly one approved delete, saw {len(approved)}")
    expect(len(executions) == 1, f"expected exactly one delete execution, saw {len(executions)}")
    expect(not (scratch / DISPOSABLE_NAME).exists(), "disposable file survived the delete")
    expect(stub.requests == 0, "stub recorded a request during the delete turn")
    summary["delete"] = {
        "prompt": delete_prompt,
        "turn": delete_turn,
        "parks": delete_parks,
        "approved_parks": len(approved),
        "executions": executions,
        "disposable_exists_after": (scratch / DISPOSABLE_NAME).exists(),
        "outbox_requests": stub.requests,
    }
    summary["parks"] = state["parks"]
    summary["session_stop_seq"] = stop_session(client, session_id)
    return summary
