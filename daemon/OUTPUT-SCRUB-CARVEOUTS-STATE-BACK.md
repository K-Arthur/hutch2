# Output scrub and in-tool carve-outs state-back

Item 10 (Kevin, December 18, 2026), adopted from the Arden research
(recommendations 6 and 7). This is the brief's state-back for the daemon's
second line of defence after the policy gate.

## Base and freshness

- Branch `agent/output-scrub-carve-outs`, cut fresh from `origin/main` at
  `3dc6d37c0ead` (PR #80 merge, which includes item 9's 13-operation secret
  allowlist). `git merge-base --is-ancestor 3dc6d37c0ead origin/main` passed
  before starting; local HEAD matched `origin/main` at start.
- Worktree `.worktrees/output-scrub-carve-outs` was used because the shared
  checkout carried unrelated uncommitted work. Write set is `daemon/` only
  (plus this state-back and `daemon/README.md`). No dependencies added or
  changed.

## Tool result routes inventoried

Research looked for every route a tool result, error or preview takes toward
the model and the transcript store. The reachable routes and where the scrub
now runs:

| Route | Code evidence | What the scrub covers |
| --- | --- | --- |
| Hutch-side tool execution (`ToolHost`) | `daemon/src/tools/mod.rs::ToolHost::run/execute`; callers `skills/runner.rs::invoke_script`, `mcp/host.rs::call_tool`, `websearch/mod.rs::invoke` | Result and error output scrubbed before `CallResult.output`, `tool.executed` payload and the embedded receipt are written. `ToolHost::deny` scrubs denial/error reasons too. |
| ACP tool result ingest (ZeroClaw channel) | `daemon/src/channel/ingest.rs::Ingest::observe_line` -> `update` -> `ingest/tools.rs::tool_update/append_terminal` | `scrub_message` runs on messages that can carry tool results, permission previews or responses before the store append; private runs push the scrubbed event to memory only and still write no record. |
| Coding lane ACP trace (OpenCode) | `daemon/src/supervisor/coding/trace/map.rs::TraceRecorder::record_inbound` (scrubber injected in `session.rs::open_session`) | Inbound tool updates, responses, permission previews and malformed-line records are scrubbed before `trace_file` and store writes. |
| Model context (proxied run) | `daemon/src/provider/execute/proxy/mod.rs::Router::run_proxied` after `context_body` | The processed outbound request body (messages including tool results) is scrubbed before `answer::parse_request` and `proxy_attempts`; private runs take this path too without creating records. |
| Web search report record | `daemon/src/websearch/mod.rs::WebSearchHost::record_report` | The per-search `hutch:web_search` unmapped record is scrubbed. |
| Receipts and previews | Covered by the routes above: `payload::ToolExecuted.result.output`, embedded/standalone `Receipt.output`, tool-update errors and permission previews | Replaced before writing. |

### Saved secret values and fail-closed behavior

- Values are collected in `daemon/src/scrub/saved.rs::SecretScrubber::collect`
  from configured credential references:
  - provider records (`providers/*.json`): `provider.auth.credential_ref` and
    `bot_keys[].key_ref`, checked with `provider_key_present` before resolving;
  - channel config (`channels/config.json`): Telegram token ref, email IMAP
    password ref and optional SMTP password ref;
  - subscription records (`subscriptions/opencode-go.json`,
    `subscriptions/commandcode.json` with a `key_ref`) and
    `subscriptions/chatgpt.json` when not signed out;
  - FCM credential reference when `push/devices.json` lists at least one
    device.
- Every read goes through the allowlisted `CredentialStore` operations from
  item 9 (no direct `secret-tool` access and no new operations).
- A reference that is not present is skipped (for example an unset optional
  provider env slot), so ordinary results with no saved values pass unchanged.
  A malformed config record, unreadable JSON secret or credential backend
  error means the scrub check cannot run: `scrub_text` returns
  `[tool result withheld: secret scrub unavailable]`, and `scrub_json` replaces
  non-control string leaves with that placeholder while preserving routing
  fields (`method`, `sessionUpdate`, `toolCallId`, `status`, etc.).
- Matching values are held only in `SecretScrub`; they are never logged,
  stored, written to a record or included in an error string. `Debug` on
  `SecretScrub` prints only the count. The scrub itself creates no records, so
  a private run's content still never enters the store.

## Sensitive classes and private-run carve-outs

- `daemon/src/policy/carve_out.rs` centralizes the in-path refusals.
- Sensitive action classes: **pay, sign and delete**
  (`SENSITIVE_CLASSES`). `ToolHost::run` checks the class right after
  `tool.proposed`, before `PolicyGate::evaluate_action`, and returns a denial
  receipt (`denied_barred_class`, no executor call). This covers skills
  (`skills/runner.rs`), MCP tools (`mcp/host.rs`) and web search
  (`websearch/mod.rs`, network class); it refuses even when the policy file has
  no barred classes and auto-allows paths/commands, and it refuses even a
  park/approval path rather than waiting. A coding-lane or ACP tool executed
  by the external ZeroClaw/OpenCode child does not pass through `ToolHost`;
  the policy gate remains the interception for those (out of scope of
  in-daemon execution).
- Private-run refusals re-checked inside execution paths:
  - proposals: `proposals/apply.rs::verify_ready` and `apply` refuse a private
    run id (`private_proposal_refused`) before any disk change;
  - memory writes: `bots/memory.rs::apply_for_run` refuses a private run id
    before the store lookup or file write;
  - approvals: `PolicyGate::decide_with_rule` refuses `approve_class` and any
    supplied standing rule for a `private-approval-*` id
    (`private_approval_class_not_supported`), in addition to
    `PrivateRuns::decide` and `decide_private`;
  - push: `PushService::deliver` re-checks a private-approval notice and skips
    it, in addition to `notify_parked` and the policy park hook;
  - private run proposal submission in `policy/proposal.rs` checks both the
    registry and the `private-` prefix; private record writes remain refused by
    `channel/ingest.rs::Ingest::append` and private routes keep their existing
    refusals.
- **Paths the research found it could not cover**, recorded honestly:
  - ACP/ZeroClaw and coding-lane/OpenCode tools are executed by the external
    child, not by daemon code; their only pre-execution control is the policy
    gate (the tool result scrub still covers what returns through ingestion and
    the coding trace).
  - Tool *inputs* (`tool.proposed.raw_input`) and outbound prompts are not
    scrubbed: the brief scopes the post-execution check to results, previews and
    errors. Direct `Router::run_task` model requests and proposal
    render/diff previews are not tool result routes and were left unchanged.
  - A custom FCM credential reference supplied only through
    `SupervisorConfig::push_credential_reference` is not persisted in app-data;
    the scrubber uses the default/env reference (`HUTCH_FCM_CREDENTIAL` /
    `env:HUTCH_FCM_SERVICE_ACCOUNT`) when devices exist.
  - Pairing session hashes, device push tokens, the channel bearer token and
    the temporary FCM key file are local/paired material outside the
    credential store (same boundary as item 9's inventory) and are not
    "saved secret values" resolved through `CredentialStore`.
  - Scrubbing runs per tool result/model request by resolving configured
    references through the allowlist; there is no separate secret-value cache
    (values are not copied anywhere new).

## Tests

- `daemon/tests/scrub_carveouts/scrub.rs`:
  - `tool_result_with_saved_secret_is_redacted_in_result_and_records`
  - `ordinary_tool_result_passes_unchanged`
  - `tool_error_with_saved_secret_is_redacted`
  - `unavailable_scrub_check_withholds_the_result`
- `daemon/tests/scrub_carveouts/paths.rs`:
  - `proxied_request_redacts_tool_result_before_the_model`
  - `acp_tool_result_is_scrubbed_before_the_record`
- `daemon/tests/scrub_carveouts/carve_outs.rs`:
  - `sensitive_classes_refuse_inside_tool_path_under_permissive_policy`
    (pay, sign, delete)
  - `private_proposal_execution_is_refused_even_with_permissive_policy`
  - `private_approval_class_is_refused_inside_the_decision_path`
- `daemon/src/scrub.rs` unit tests:
  `scrub_replaces_saved_values_and_leaves_ordinary_text`,
  `withheld_json_keeps_routing_fields_and_replaces_content`.
- Existing suites continue to run through the gate, including
  approvals/refusals, policy_gate, private_run, channel, provider,
  coding_lane and mcp.

## Gate

`./scripts/check.sh` ran in full on this working tree and ended with
`ALL CHECKS PASSED` (format, clippy `-D warnings`, typecheck, all workspace
tests including the 9 new `scrub_carveouts` tests, size limits:
`OK 1166 files checked`; dependency manifest:
`OK 7 third-party dependencies declared`; performance fixture harness ok).
Targeted evidence: `cargo test -p hutch-daemon --test scrub_carveouts`
(9 passed, 0 failed).
