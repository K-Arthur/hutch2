#!/usr/bin/env python3
"""Phase 0 spikes for agents, bots and conversations on the pinned ZeroClaw.

Spike A  two [agents.<id>] blocks; session/new per alias with an explicit cwd
         jails file_read to that folder.
Spike B  session/load after a child restart replays a 50-message session;
         replay latency, and whether replayed updates can be told apart.
Spike C  two sessions on two agents stream at once, each model call carrying
         its own per-agent api_key.
Spike D  session/cancel sent as a notification ends the turn with
         stopReason "cancelled"; child resident memory with 1, 4, 10 sessions.

Model calls go to p0_stub_model (scripted, local): the spikes test the
runtime's session machinery, not a model. Usage:

  python3 scripts/spike/p0_agents_sessions.py --binary PATH [--out DIR]
"""

from __future__ import annotations

import argparse
import json
import shutil
import tempfile
import time
from pathlib import Path

import p0_acp_client as acp
import p0_stub_model as stub

AGENTS = ("alpha", "beta-two")
# ZeroClaw ignores a ZEROCLAW_* override whose provider alias has a dash, so
# each agent's provider alias is "hutch_" plus the hex of its id. The agent
# alias itself may keep the dash. Keys reach the child only by environment.


def provider_alias(agent: str) -> str:
    return "hutch_" + agent.encode().hex()


def render_config(base_url: str, root: Path) -> str:
    lines = ["schema_version = 4", "", "[tools]", 'optional = ["*"]', ""]
    for agent in AGENTS:
        lines += [
            f"[providers.models.custom.{provider_alias(agent)}]",
            'model = "p0-stub"',
            "max_tokens = 512",
            f'uri = "{base_url}"',
            "",
            f"[agents.{agent}]",
            f'model_provider = "custom.{provider_alias(agent)}"',
            f'risk_profile = "{agent}"',
            'runtime_profile = "default"',
            "",
            f"[risk_profiles.{agent}]",
            'level = "supervised"',
            "workspace_only = true",
            "",
        ]
    lines += ["[runtime_profiles.default]", ""]
    return "\n".join(lines)


def token_env(tokens: dict[str, str]) -> dict[str, str]:
    return {f"ZEROCLAW_providers__models__custom__{provider_alias(a)}__api_key": t
            for a, t in tokens.items()}


def spike_a(client: acp.Client, root: Path, recorder: stub.Recorder, tokens) -> dict:
    result: dict = {"name": "A agents and workspace jail"}
    sessions = {}
    for agent in AGENTS:
        workspace = root / f"ws-{agent}"
        (workspace / f"{agent}.txt").write_text(f"secret of {agent}\n")
        sessions[agent] = client.new_session(agent, workspace)
    own = client.prompt(sessions["alpha"], f"READ {root / 'ws-alpha' / 'alpha.txt'}")
    other = client.prompt(sessions["alpha"], f"READ {root / 'ws-beta-two' / 'beta-two.txt'}")
    beta_own = client.prompt(sessions["beta-two"], f"READ {root / 'ws-beta-two' / 'beta-two.txt'}")
    for session in sessions.values():
        client.close_session(session)
    result["own_file"] = own["text"]
    result["other_agent_file"] = other["text"]
    result["beta_own_file"] = beta_own["text"]
    auth = {call["authorization"] for call in recorder.snapshot()}
    result["model_call_roles"] = [c["roles"] for c in recorder.snapshot()[:3]]
    result["auth_headers_seen"] = sorted(a.replace(tokens["alpha"], "<alpha>").replace(tokens["beta-two"], "<beta>") for a in auth)
    result["token_in_config_file"] = any(
        t in (root.parent / "zeroclaw" / "config.toml").read_text() for t in tokens.values())
    result["pass"] = (
        not result["token_in_config_file"]
        and own["text"].startswith("TOOL_RESULT ok")
        and "secret of alpha" in own["text"]
        and not other["text"].startswith("TOOL_RESULT ok")
        and "secret of beta-two" not in other["text"]
        and beta_own["text"].startswith("TOOL_RESULT ok")
        and {f"Bearer {tokens['alpha']}", f"Bearer {tokens['beta-two']}"} <= auth
    )
    return result


def spike_b(binary: Path, env: dict, root: Path, out: Path, recorder: stub.Recorder) -> dict:
    result: dict = {"name": "B session/load after restart"}
    first = acp.Client(binary, env, out / "b-first")
    first.initialize()
    session = first.new_session("alpha", root / "ws-alpha")
    for index in range(25):
        first.prompt(session, f"turn {index} remember the number {index * 7}")
    first.close()
    second = acp.Client(binary, env, out / "b-second")
    init = second.initialize()
    result["load_capability"] = init.get("agentCapabilities", {}).get("loadSession")
    started = time.monotonic()
    replay = second.load_session(session, root / "ws-alpha")
    result["load_ms"] = round((time.monotonic() - started) * 1000, 1)
    result["replayed_updates"] = replay["updates"]
    result["replay_kinds"] = replay["kinds"]
    result["replay_marker_fields"] = replay["markers"]
    before = len(recorder.snapshot())
    follow = second.prompt(session, "COUNT")
    calls = recorder.snapshot()[before:]
    result["follow_up_reply"] = follow["text"]
    result["follow_up_user_messages_sent"] = max((c["user_messages"] for c in calls), default=0)
    second.close()
    result["pass"] = (
        bool(result["load_capability"])
        and replay["error"] is None
        and result["follow_up_user_messages_sent"] >= 26
    )
    return result


def spike_c(client: acp.Client, root: Path, recorder: stub.Recorder, tokens) -> dict:
    result: dict = {"name": "C two sessions at once, per-agent key"}
    sessions = {a: client.new_session(a, root / f"ws-{a}") for a in AGENTS}
    before = len(recorder.snapshot())
    pending = {a: client.prompt_async(sessions[a], "SLOW 16") for a in AGENTS}
    outcomes = {a: client.await_prompt(p) for a, p in pending.items()}
    calls = recorder.snapshot()[before:]
    for session in sessions.values():
        client.close_session(session)
    windows = {a: (o["first_update"], o["last_update"]) for a, o in outcomes.items()}
    overlap = min(w[1] for w in windows.values()) - max(w[0] for w in windows.values())
    result["stop_reasons"] = {a: o["stop_reason"] for a, o in outcomes.items()}
    result["stream_overlap_s"] = round(overlap, 2)
    result["calls_by_key"] = {
        a: sum(1 for c in calls if c["authorization"] == f"Bearer {tokens[a]}") for a in AGENTS
    }
    result["calls_without_known_key"] = sum(
        1 for c in calls if c["authorization"] not in {f"Bearer {t}" for t in tokens.values()}
    )
    result["pass"] = (
        overlap > 1.0
        and all(o["stop_reason"] == "end_turn" for o in outcomes.values())
        and all(n >= 1 for n in result["calls_by_key"].values())
        and result["calls_without_known_key"] == 0
    )
    return result


def spike_d(client: acp.Client, root: Path) -> dict:
    result: dict = {"name": "D cancel as notification, memory"}
    session = client.new_session("alpha", root / "ws-alpha")
    pending = client.prompt_async(session, "SLOW 60")
    time.sleep(1.5)
    sent = time.monotonic()
    client.notify("session/cancel", {"sessionId": session})
    outcome = client.await_prompt(pending, timeout=30)
    result["stop_reason"] = outcome["stop_reason"]
    result["cancel_to_end_ms"] = round((outcome["ended"] - sent) * 1000, 1)
    result["error"] = outcome["error"]
    client.close_session(session)
    memory = {"0_sessions_kib": client.rss_kib()}
    count = 1
    opened = [client.new_session(AGENTS[0], root / "ws-alpha")]
    client.prompt(opened[0], "hello")
    memory["1_session_kib"] = client.rss_kib()
    for target in (4, 10):
        while count < target:
            agent = AGENTS[count % 2]
            opened.append(client.new_session(agent, root / f"ws-{agent}"))
            client.prompt(opened[-1], "hello")
            count += 1
        memory[f"{target}_sessions_kib"] = client.rss_kib()
    result["rss"] = memory
    result["pass"] = outcome["stop_reason"] == "cancelled" and outcome["error"] is None
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, default=Path(tempfile.gettempdir()) / "hutch-p0")
    args = parser.parse_args()
    out = args.out
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    server, recorder = stub.start()
    base_url = f"http://127.0.0.1:{server.server_address[1]}/v1"
    root = out / "work"
    for agent in AGENTS:
        (root / f"ws-{agent}").mkdir(parents=True)
    tokens = {a: f"p0tok-{a}-{time.time_ns()}" for a in AGENTS}
    config_dir = out / "zeroclaw"
    config_dir.mkdir()
    (config_dir / "config.toml").write_text(render_config(base_url, root))
    env = acp.child_env(config_dir, token_env(tokens))
    results = []
    client = acp.Client(args.binary, env, out / "main")
    client.initialize()
    for spike in (lambda: spike_a(client, root, recorder, tokens),
                  lambda: spike_c(client, root, recorder, tokens),
                  lambda: spike_d(client, root)):
        results.append(acp.guarded(spike))
    client.close()
    results.insert(1, acp.guarded(lambda: spike_b(args.binary, env, root, out, recorder)))
    server.shutdown()
    report = {"binary_version": acp.version(args.binary), "spikes": results}
    (out / "report.json").write_text(json.dumps(report, indent=2))
    print(json.dumps(report, indent=2))
    return 0 if all(r.get("pass") for r in results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
