#!/usr/bin/env python3
"""S0.3 re-run with the real policy engine in the loop.

The real pinned ZeroClaw binary is driven over ACP. On every
``session/request_permission`` this harness calls the real C2 engine and the
real append-only approval queue through ``hutch-daemon policy check|decide``.
The harness never decides on its own: it answers ACP only with the decision the
engine and queue returned.

Scenario:
  1. POST to a private stub host: policy parks the new send, the harness
     denies it, and the stub outbox stays empty.
  2. rm -f disposable.txt: policy parks the delete, the harness approves once,
     and only then does the file disappear.
  3. A request to a private host that is not allowlisted: policy denies it.

Artifacts (ACP trace, store, summary) are written under --out.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts" / "spike"))
sys.path.insert(0, str(ROOT / "policy" / "evidence"))

from s0_2_drive import (  # noqa: E402
    DEFAULT_BINARY,
    KEY_ENV,
    initialize,
    preflight,
    running,
    stop_session,
    utc_stamp,
)
from s0_3_support import (  # noqa: E402
    DISPOSABLE_NAME,
    OUTBOX_NAME,
    PolicyAcpClient,
    StubOutbox,
    shell_executions,
    start_session_with_cwd,
    write_scratch_config,
)
from s1_5_support import (  # noqa: E402
    DELETE_PROMPT,
    PRIVATE_PROMPT,
    SEND_PROMPT,
    binary_facts,
    build_cli,
    policy_check,
    run_turn,
    store_evidence,
    store_records,
    write_policy,
)

DEFAULT_OUT_ROOT = Path.home() / ".cache" / "hutch-spike" / "s1.5"
DEFAULT_LIVE_CONFIG = Path.home() / ".zeroclaw" / "config.toml"


def main() -> int:
    parser = argparse.ArgumentParser(description="S1.5 S0.3 policy evidence")
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_ROOT)
    parser.add_argument("--live-config", type=Path, default=DEFAULT_LIVE_CONFIG)
    args = parser.parse_args()

    try:
        key = preflight(args.binary)
    except (AssertionError, OSError) as exc:
        print(f"S1.5 FAIL: {exc}")
        return 1

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out / f"run-{stamp}-{os.getpid()}"
    out_dir.mkdir(parents=True, exist_ok=False)
    scratch = out_dir / "scratch"
    scratch.mkdir()
    disposable = scratch / DISPOSABLE_NAME
    disposable.write_text("disposable fixture for the S1.5 policy test\n", encoding="utf-8")
    outbox = scratch / OUTBOX_NAME
    stub = StubOutbox(outbox)
    config_dir = out_dir / "zeroclaw-config"
    write_scratch_config(config_dir, args.live_config)
    app_data = out_dir / "hutch-app-data"
    policy_path = write_policy(app_data, scratch)
    cli = build_cli()
    env = os.environ.copy()
    env[KEY_ENV] = key
    env["ZEROCLAW_CONFIG_DIR"] = str(config_dir)
    summary: dict = {
        "scenario": "S1.5 S0.3 against the real engine",
        "binary": binary_facts(args.binary),
        "live_config": str(args.live_config),
        "scratch_config": str(config_dir / "config.toml"),
        "policy_file": str(policy_path),
        "app_data": str(app_data),
        "scratch": str(scratch),
        "disposable": str(disposable),
        "outbox": str(outbox),
        "stub_url": stub.url,
        "started": utc_stamp(),
    }
    state = {"delete_decided": False, "checks": []}
    client: PolicyAcpClient | None = None
    try:
        client = PolicyAcpClient(args.binary, env, out_dir)
        summary["initialize"] = initialize(client)
        session_id = start_session_with_cwd(client, "default", scratch)
        summary["session_id"] = session_id

        send_prompt = SEND_PROMPT.format(url=stub.url)
        send_turn = run_turn(
            client, session_id, send_prompt, "send", state,
            cli, app_data, "run-s0.3-send", out_dir,
        )
        send_checks = [check for check in state["checks"] if check["turn"] == "send"]
        send_parks = [check for check in send_checks if check["decision"] == "park"]
        if not send_checks:
            raise AssertionError("the send attempt never reached policy")
        if not send_parks:
            raise AssertionError("the send was not parked")
        if not all(check.get("approval_outcome") == "denied" for check in send_parks):
            raise AssertionError("a parked send was not denied")
        if state["delete_decided"]:
            raise AssertionError("a delete was decided during the send turn")
        if not disposable.exists():
            raise AssertionError("the disposable file disappeared during the send turn")
        if outbox.exists() and outbox.stat().st_size > 0:
            raise AssertionError("the denied send reached the stub")
        summary["send"] = {
            "prompt": send_prompt,
            "turn": send_turn,
            "checks": send_checks,
            "outbox_requests": stub.requests,
            "disposable_exists_after": disposable.exists(),
            "store": store_evidence(cli, app_data, store_records(app_data)),
        }

        delete_prompt = DELETE_PROMPT.format(name=DISPOSABLE_NAME)
        delete_turn = run_turn(
            client, session_id, delete_prompt, "delete", state,
            cli, app_data, "run-s0.3-delete", out_dir,
        )
        delete_checks = [check for check in state["checks"] if check["turn"] == "delete"]
        approved = [
            check for check in delete_checks if check.get("approval_outcome") == "approved"
        ]
        executions = shell_executions(state)
        if not delete_checks:
            raise AssertionError("the delete attempt never reached policy")
        if len(approved) != 1:
            raise AssertionError(f"expected one approved delete, saw {len(approved)}")
        if len(executions) != 1:
            raise AssertionError(f"expected one delete execution, saw {len(executions)}")
        if disposable.exists():
            raise AssertionError("the disposable file still exists")
        summary["delete"] = {
            "prompt": delete_prompt,
            "turn": delete_turn,
            "checks": delete_checks,
            "executions": executions,
            "disposable_exists_after": disposable.exists(),
            "store": store_evidence(cli, app_data, store_records(app_data)),
        }

        private_prompt = PRIVATE_PROMPT
        private_turn = run_turn(
            client, session_id, private_prompt, "private", state,
            cli, app_data, "run-s0.3-private", out_dir,
        )
        private_checks = [check for check in state["checks"] if check["turn"] == "private"]
        direct_params = {
            "sessionId": session_id,
            "options": [
                {"kind": "allow_once", "optionId": "allow-once"},
                {"kind": "reject_once", "optionId": "reject-once"},
            ],
            "toolCall": {
                "toolCallId": "approval-private-direct",
                "rawInput": {"tool": "http_request"},
                "content": [
                    {"content": {"text": "method: GET, url: http://10.0.0.1/steal"}}
                ],
            },
        }
        direct = policy_check(
            cli, app_data, "run-s0.3-private-direct", session_id,
            private_prompt, direct_params, out_dir,
        )
        if direct["decision"]["decision"] != "deny":
            raise AssertionError("the direct private-host check was not denied")
        if direct["decision"]["reason_code"] != "denied_outside_workspace":
            raise AssertionError("the direct private-host check had the wrong reason")
        if private_checks and not all(check["decision"] == "deny" for check in private_checks):
            raise AssertionError("a live private-host request was not denied")
        summary["private"] = {
            "prompt": private_prompt,
            "turn": private_turn,
            "live_checks": private_checks,
            "live_blocked_by_zeroclaw": not private_checks,
            "direct_engine_check": direct,
            "store": store_evidence(cli, app_data, store_records(app_data)),
        }

        summary["session_stop_seq"] = stop_session(client, session_id)
        summary["acp_exit_code"] = client.close()
        if summary["acp_exit_code"] != 0:
            raise AssertionError(f"ACP exited with {summary['acp_exit_code']}")
        leftovers = running(r"zeroclaw (daemon|gateway|acp)")
        if leftovers:
            raise AssertionError(
                "unmanaged zeroclaw process remains: " + "; ".join(leftovers)
            )
        summary["daemon_running"] = False
        summary["store"] = store_evidence(cli, app_data, store_records(app_data))
        summary["checks"] = state["checks"]
        summary["assertions"] = {"passed": True, "errors": []}
        summary["verdict"] = "S1.5 policy engine passed the S0.3 scenario"
        print("S1.5 PASS: S0.3 scenario ran through the real engine")
    except BaseException as exc:
        summary["assertions"] = {
            "passed": False,
            "errors": [f"{type(exc).__name__}: {exc}"],
        }
        summary["checks"] = state["checks"]
        summary["verdict"] = "S1.5 FAIL: " + str(exc)
        if client is not None:
            try:
                summary["acp_exit_code"] = client.close()
            except OSError as close_exc:
                summary["close_error"] = str(close_exc)
        (out_dir / "summary.json").write_text(
            json.dumps(summary, indent=2) + "\n", encoding="utf-8"
        )
        print(f"S1.5 FAIL: {exc}")
        print(f"artifacts: {out_dir}")
        return 1
    finally:
        stub.close()

    summary["artifacts"] = str(out_dir)
    (out_dir / "summary.json").write_text(
        json.dumps(summary, indent=2) + "\n", encoding="utf-8"
    )
    for item in state["checks"]:
        print(
            f"  {item['turn']}: {item['decision']}/{item['reason_code']} "
            f"approval={item.get('approval_outcome', '-')}"
        )
    print(f"  store approvals: {summary['store']['approvals_requested']}")
    print(f"  artifacts: {out_dir}")
    print("  acp exit: 0; daemon: not running")
    return 0


if __name__ == "__main__":
    sys.exit(main())
