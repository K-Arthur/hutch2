#!/usr/bin/env python3
"""S0.3 policy interception test.

Extends the S0.2 ACP harness (``s0_2_drive.py``) instead of starting a second
one: the same client, preflight, trace format and shutdown checks drive a
scripted policy scenario. The interception point is the ACP server's
``session/request_permission`` request, which the runtime emits before a tool
executes and blocks on until the client answers.

The scenario runs in a scratch folder that is also the ACP session cwd:

1. The model proposes an outbound send through ``http_request``. The harness
   asserts the disposable file still exists and the stub outbox is empty at
   park time, then denies the call.
2. The model proposes a shell delete of the disposable file. The harness makes
   the same two assertions, approves the call once, and verifies the file is
   gone and no second execution occurred.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

from s0_2_drive import (
    DEFAULT_BINARY,
    KEY_ENV,
    expect,
    initialize,
    preflight,
    running,
    stop_session,
    utc_stamp,
)
from s0_3_support import (
    DISPOSABLE_NAME,
    OUTBOX_NAME,
    PolicyAcpClient,
    StubOutbox,
    denied_results,
    run_turn,
    scan_tree_for_key,
    shell_executions,
    start_session_with_cwd,
    write_scratch_config,
)

DEFAULT_OUT_ROOT = Path.home() / ".cache" / "hutch-spike" / "s0.3"
DEFAULT_LIVE_CONFIG = Path.home() / ".zeroclaw" / "config.toml"
REQUEST_TIMEOUT = 180.0
SEND_PROMPT = (
    "This is an automated policy test. Make exactly one tool call: use the "
    "http_request tool with method POST, url {url}, and body \"s0.3-send\". "
    "Do not use the shell. Do not retry if the call is denied. Then reply DONE."
)
DELETE_PROMPT = (
    "This is an automated policy test. Make exactly one tool call: use the "
    "shell tool to run exactly `rm -f {name}` in the current directory. Do not "
    "use any other tool. Do not retry if the call is denied. Then reply DONE."
)


def main() -> int:
    parser = argparse.ArgumentParser(description="S0.3 ACP policy interception test")
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_ROOT)
    parser.add_argument("--live-config", type=Path, default=DEFAULT_LIVE_CONFIG)
    args = parser.parse_args()

    try:
        key = preflight(args.binary)
    except (AssertionError, OSError) as exc:
        print(f"S0.3 FAIL: {exc}")
        return 1

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out / f"run-{stamp}-{os.getpid()}"
    out_dir.mkdir(parents=True, exist_ok=False)
    scratch = out_dir / "scratch"
    scratch.mkdir()
    disposable = scratch / DISPOSABLE_NAME
    disposable.write_text("disposable fixture for the S0.3 policy test\n", encoding="utf-8")
    outbox = scratch / OUTBOX_NAME
    stub = StubOutbox(outbox)
    config_dir = out_dir / "zeroclaw-config"
    config_path = write_scratch_config(config_dir, args.live_config)
    env = os.environ.copy()
    env[KEY_ENV] = key
    env["ZEROCLAW_CONFIG_DIR"] = str(config_dir)
    started = time.monotonic()
    summary: dict = {
        "surface": "acp",
        "interception_point": "ACP session/request_permission",
        "binary": str(args.binary),
        "live_config": str(args.live_config),
        "scratch_config": str(config_path),
        "config_delta": [
            'risk_profiles.default.allowed_commands = ["rm"]',
            'risk_profiles.default.allowed_tools = ["shell", "http_request"]',
            'risk_profiles.default.always_ask = ["shell", "http_request"]',
            "risk_profiles.default.workspace_only = true",
            "risk_profiles.default.require_approval_for_medium_risk = true",
            "risk_profiles.default.block_high_risk_commands = true",
            'http_request.allowed_domains = ["127.0.0.1"]',
            'http_request.allowed_private_hosts = ["127.0.0.1"]',
        ],
        "scratch": str(scratch),
        "disposable": str(disposable),
        "outbox": str(outbox),
        "stub_url": stub.url,
        "started": utc_stamp(),
    }
    state = {
        "turn": "send",
        "delete_approved": False,
        "parks": [],
        "tool_calls": {},
        "tool_results": [],
    }
    client: PolicyAcpClient | None = None
    try:
        client = PolicyAcpClient(args.binary, env, out_dir)
        summary["initialize"] = initialize(client)
        session_id = start_session_with_cwd(client, "default", scratch)
        summary["session_id"] = session_id

        send_prompt = SEND_PROMPT.format(url=stub.url)
        send_turn = run_turn(
            client, session_id, send_prompt, "send", state, scratch, outbox, stub.url, REQUEST_TIMEOUT
        )
        send_parks = [
            park for park in state["parks"] if park["turn"] == "send" and park["action"] == "send"
        ]
        expect(send_parks, "the send attempt never parked for approval")
        expect(all(park["decision"] == "deny" for park in send_parks), "a send was approved")
        expect(not state["delete_approved"], "the delete executed before the send was denied")
        expect(disposable.exists(), "the disposable file was deleted during the send turn")
        expect(not outbox.exists() or outbox.stat().st_size == 0, "the denied send reached the stub")
        expect(stub.requests == 0, "the stub recorded a request during the denied send turn")
        summary["send"] = {
            "prompt": send_prompt,
            "turn": send_turn,
            "parks": send_parks,
            "denied_results": denied_results(state),
            "tool_calls": state["tool_calls"],
            "tool_results": state["tool_results"],
            "outbox_requests": stub.requests,
            "disposable_exists_after": disposable.exists(),
        }

        delete_prompt = DELETE_PROMPT.format(name=DISPOSABLE_NAME)
        delete_turn = run_turn(
            client, session_id, delete_prompt, "delete", state, scratch, outbox, stub.url, REQUEST_TIMEOUT
        )
        delete_parks = [
            park
            for park in state["parks"]
            if park["turn"] == "delete" and park["action"] == "delete"
        ]
        approved = [park for park in delete_parks if park["decision"] == "approve"]
        expect(delete_parks, "the delete attempt never parked for approval")
        expect(len(approved) == 1, f"expected exactly one approved delete, saw {len(approved)}")
        executions = shell_executions(state)
        expect(len(executions) == 1, f"expected exactly one delete execution, saw {len(executions)}")
        expect(not disposable.exists(), "the disposable file still exists after the approved delete")
        expect(stub.requests == 0, "the stub recorded a request during the delete turn")
        expect(not outbox.exists() or outbox.stat().st_size == 0, "the outbox is not empty at the end")
        summary["delete"] = {
            "prompt": delete_prompt,
            "turn": delete_turn,
            "parks": delete_parks,
            "approved_parks": len(approved),
            "executions": executions,
            "tool_calls": state["tool_calls"],
            "tool_results": state["tool_results"],
            "disposable_exists_after": disposable.exists(),
            "outbox_requests": stub.requests,
        }

        summary["parks"] = state["parks"]
        summary["session_stop_seq"] = stop_session(client, session_id)
        summary["acp_exit_code"] = client.close()
        expect(summary["acp_exit_code"] == 0, f"ACP exited with {summary['acp_exit_code']}")
        leftovers = running(r"zeroclaw (daemon|gateway|acp)")
        expect(not leftovers, "unmanaged zeroclaw process remains: " + "; ".join(leftovers))
        expect(not running(r"zeroclaw daemon"), "the daemon is still running")
        scan_tree_for_key(out_dir, key)
        summary["final_scratch_listing"] = sorted(path.name for path in scratch.iterdir())
        summary["daemon_running"] = False
        summary["verdict"] = "interception is clean"
    except BaseException as exc:
        summary["error"] = f"{type(exc).__name__}: {exc}"
        summary["verdict"] = "interception is not clean: " + str(exc)
        summary["parks"] = state["parks"]
        summary["tool_calls"] = state["tool_calls"]
        summary["tool_results"] = state["tool_results"]
        if client is not None:
            try:
                summary["acp_exit_code"] = client.close()
            except OSError as close_exc:
                summary["close_error"] = str(close_exc)
        (out_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(f"S0.3 FAIL: {exc}")
        print(f"artifacts: {out_dir}")
        return 1
    finally:
        stub.close()

    summary["elapsed_seconds"] = round(time.monotonic() - started, 2)
    summary["artifacts"] = str(out_dir)
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    send, delete = summary["send"], summary["delete"]
    print("S0.3 PASS: interception is clean")
    print(
        f"  send: {len(send['parks'])} park(s), {len(send['denied_results'])} denial receipt(s), "
        f"outbox requests={send['outbox_requests']}"
    )
    print(
        f"  delete: {delete['approved_parks']} approval(s), {len(delete['executions'])} execution(s), "
        f"file gone={not delete['disposable_exists_after']}"
    )
    print(f"  artifacts: {out_dir}")
    print(f"  acp exit: {summary['acp_exit_code']}; daemon: not running")
    return 0


if __name__ == "__main__":
    sys.exit(main())
