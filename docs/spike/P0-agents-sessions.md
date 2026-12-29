# P0: agents, sessions, concurrency and cancel on the pinned ZeroClaw

- Date: 2026-12-27
- Branch: `agent/abc-p0-pin-spikes`
- Status: spike only, no product code. All four spikes pass.
- Blueprint: "Hutch agents, bots and conversations blueprint", section 6, phase 0.
- Harness: `scripts/spike/p0_agents_sessions.py`, `p0_acp_client.py`,
  `p0_stub_model.py`.

## Binary under test

| Item | Value |
|---|---|
| Source | `zeroclaw-labs/zeroclaw` at `6c78ba59bce6a3d5079cf0c0310488770e264ad4` (tag `v0.9.0`) |
| `--version` | `zeroclaw 0.9.0 (6c78ba5)` |
| Build | `cargo build --release --locked --bin zeroclaw`, default features, 7 min 53 s on 4 cores |
| Profile override | `lto=off`, `codegen-units=16`, `opt-level=2` to fit the session; the pinned release uses `opt-level="z"`, fat LTO |
| Size and digest | 109,676,760 bytes; not the pinned digest in `supervisor/pin.rs`, because the profile differs |

The spikes exercise ACP behaviour, which does not depend on the optimisation
profile. Memory figures below are from this build and should be re-measured
on the pinned release binary before the pool default is fixed in code.

## Method

ZeroClaw runs `zeroclaw acp` with `ZEROCLAW_CONFIG_DIR` pointing at a
rendered config with two agents, `alpha` and `beta-two`, each with its own
provider entry, risk profile (`supervised`, `workspace_only = true`) and
workspace folder. Every model call goes to `p0_stub_model.py`, a local
OpenAI-compatible endpoint with scripted replies. The spikes test the
runtime's session machinery, not a model, so no provider key is needed. The
stub records each call's `Authorization` header and message counts.

Run it with:

```sh
python3 scripts/spike/p0_agents_sessions.py --binary PATH/TO/zeroclaw --out /tmp/hutch-p0
```

## Results

| Spike | Result | Evidence |
|---|---|---|
| A: two `[agents.<id>]`, `session/new` with `agentAlias` and `cwd` | Pass | `alpha` reads its own file; reading `beta-two`'s file returns `Error: Path blocked by security policy`; `beta-two` reads its own file. Each agent's calls arrive with its own bearer token. |
| B: `session/load` after a child restart | Pass | 25 prompts (50 messages), child restarted, `session/load` in 11.6 ms, 50 replayed updates (25 `user_message_chunk`, 25 `agent_message_chunk`). The next model call carried 26 user messages, so history reaches the model. |
| C: two sessions on two agents at once | Pass | Both streams of 16 words overlapped for 3.75 s; both ended `end_turn`; one call per agent, each with its own key; no call without a known key. |
| D: `session/cancel` as a notification | Pass | Turn ended with `stopReason: "cancelled"` 1.9 ms after the notification, no error. |

Resident memory of the child (VmRSS):

| Live sessions | KiB |
|---|---|
| 0 | 69,388 |
| 1 | 70,048 |
| 4 | 72,408 |
| 10 | 76,016 |

About 0.7 MiB per idle session after one short turn, on a 68 MiB base.

## Findings that change the design

1. **Per-agent keys must use dash-free provider aliases.** ZeroClaw ignores a
   `ZEROCLAW_providers__models__custom__<alias>__api_key` override when the
   alias contains `-`, and the request goes out with no `Authorization`
   header. Hutch therefore names each agent's provider entry
   `hutch_<hex of agent id>` and passes the token only through the child's
   environment. The token never reaches `config.toml`; the spike asserts
   this. Agent aliases themselves may keep dashes.
2. **Replayed updates carry no marker.** `session/load` replays history as
   ordinary `session/update` notifications before its response, with no
   `_meta` or replay field. Hutch must mark a session as loading from the
   request until the response and treat every update in that window as
   replay, never as new transcript records.
3. **Cancel works as a notification.** Open question 1 of the blueprint is
   answered: Hutch can send `session/cancel` without an id and wait for the
   prompt's `stopReason`, instead of a request with a 5 s timeout.
4. **Session cap is 10 and is not freed by turn end.** Spike D first failed
   with `-32001 Maximum session limit reached (10)` because earlier spikes'
   sessions were still open. Hutch's pool must `session/close` idle sessions
   and count open ones, not running turns.
5. **The custom provider sends no native tools.** ZeroClaw uses its
   prompt-guided `<tool_call>` protocol with a `custom` provider (the request
   has no `tools` array) and returns results as `<tool_result>` text in a
   user message. This is today's behaviour through Hutch's proxy too, and
   nothing in phase 1 depends on it.

## Gate

All four spikes pass on the pinned source, so phase 1 can start without the
S0.2 upgrade ritual for v0.9.1.
