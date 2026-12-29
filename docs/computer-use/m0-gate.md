# M0: close the approval gap

## What was wrong

Hutch wrote `[tools] optional = ["*"]` and per-agent risk profiles with no
`auto_approve` list. In ZeroClaw 0.9.0 (pin `6c78ba59`) that meant:

- Every compiled-in built-in was offered to the model. On the real engine a
  Hutch session listed 41 tools, among them ZeroClaw's own scheduler
  (`cron_add`, `cron_update`, `cron_run`, `schedule`), `http_request`,
  `model_routing_config`, `proxy_config`, `sessions_send`,
  `send_message_to_peer`, `git_forge`, `spawn_subagent` and `backup`.
- A risk profile without `auto_approve` takes ZeroClaw's serde default
  (`zeroclaw-config/src/schema.rs:14105`), which approves `web_fetch`,
  `web_search_tool` and `browser_open` on its own. Those calls never sent
  `session/request_permission`, so Hutch's gate never saw them.

## What changed

`daemon/src/provider/zeroclaw.rs` now renders:

- `[tools] optional = ["ask_user"]`, plus `"delegate"` only when an agent has
  delegates. With `optional = []` ZeroClaw keeps its eleven core tools
  (`shell`, `file_read`, `file_write`, `file_edit`, `glob_search`,
  `content_search`, `memory_recall`, `memory_store`, `memory_forget`,
  `web_fetch`, `git_operations`).
- In every `[risk_profiles.<alias>]`: `auto_approve = ["file_read",
  "glob_search", "content_search", "memory_recall"]` (reads inside the
  workspace or the agent's own memory) and `always_ask = ["web_fetch",
  "web_search_tool", "browser_open"]`, so a network call asks even after an
  "allow always" answer inside a session.

### Why `ask_user` stays

ZeroClaw builds its approval back-channel from the `ask_user` tool's channel
handle (`zeroclaw-runtime/src/tools/mod.rs:3623`, `agent/agent.rs:5124`).
With `optional = []` and no `ask_user`, the real engine refused every call
that needed approval with "no operator decision was available" and never sent
`session/request_permission`. Hutch must keep `ask_user` on for its gate to
work. An `ask_user` call itself is not auto-approved, so it reaches the gate
and parks as `Other`.

### Classes for the built-ins left on

`daemon/src/policy/bridge/permission.rs` is unchanged. `shell` is Execute,
`web_fetch` is Network with a URL target, and `file_write`, `file_edit`,
`git_operations`, `memory_store`, `memory_forget`, `ask_user` and `delegate`
are `Other`, which the gate parks for the person (`policy/src/rules.rs`).
`delegate` keeps its own delegation guard. A test in
`daemon/tests/policy_bridge.rs` holds this table.

## Verification

Run on the real pinned engine, built from source at `6c78ba59`
(`zeroclaw 0.9.0 (6c78ba5)`):

```sh
HUTCH_ZEROCLAW_BIN=/path/to/zeroclaw cargo test -p hutch-daemon \
  --test zeroclaw_gate_real --test zeroclaw_real --test zeroclaw_delegation \
  -- --ignored --test-threads=1
```

`daemon/tests/zeroclaw_gate_real.rs` (spike S-CU1, kept as a regression
test):

- A session offers only the core tools and `ask_user`; no `cron_*`,
  `schedule`, `browser*` or `screenshot`. The scripted model reads the tool
  list ZeroClaw puts in its prompt.
- A `web_fetch` outside the agent's tools gets Hutch's `deny`
  (`denied_permission_tier`), and the model sees "Denied by user", not
  ZeroClaw's own refusal.
- A `web_fetch` the agent may use, to a host the policy lists without
  auto-allow, parks as a pending approval; denying it through
  `/v1/approvals/{id}/decision` stops the call.

With the old render all three fail: the session lists 41 tools and the fetch
runs on ZeroClaw's own approval. The existing real-engine tests
(`zeroclaw_real`, `zeroclaw_delegation`) pass with the new render.

Unit tests in `daemon/src/provider/zeroclaw_tools_tests.rs` read the rendered
TOML and fail on `"*"`, on any built-in outside Hutch's list, on a risk
profile that leaves `auto_approve` to ZeroClaw's default, or on an
auto-approved tool that reaches out.

## Parked-approval CPU

The December 18 baseline measured 101% of one core while an approval waited.
Measured again on this branch with `scripts/perf/baseline_soak.py` (a debug
build of the daemon, scripted ACP, a 10-second window):

| Records | Daemon CPU | Pending list p95 |
| --- | --- | --- |
| 20 | 0.2% of a core | 1.2 ms |
| 4,000 | 0.3% of a core | 1.3 ms |

The target was under 1%, so no code change was needed; the earlier cost went
with the pending-list work that landed since. The soak script now accepts
`409 already_running` from `/v1/daemon/start`, since the daemon starts its
engine by itself. Results are in
[../performance/2026-12-28-approval-soak.md](../performance/2026-12-28-approval-soak.md).
