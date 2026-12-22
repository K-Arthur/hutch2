# DeepSeek 1214 hardening state-back (item 12)

## Base and scope

- Branch `agent/item12-deepseek-hardening`, cut fresh from `origin/main` at
  `ef9999ea71f9b86befe5a11229ca0a18234bc665` (PR #82 / item 11
  ARDEN-PREFIX-STABILITY merge on `origin/main`).
- Write set: provider router and ACP proxy code plus tests and daemon docs
  (`daemon/src/provider/`, `daemon/tests/deepseek_hardening/`,
  `daemon/src/subscription/plan_key.rs` for the Command Code setup header,
  `daemon/README.md`, this state-back). No contracts, policy/approval
  semantics, clients, dependencies, or private-run rules changed.

## Shape-by-shape evidence

1. **Parallel tool calls.** Reproduced in the ACP proxy: a proxied
   conversation whose assistant turn carried two `tool_calls` and only one
   matching `role: tool` message was forwarded with the missing call
   unanswered (the provider's 400 shape). Fixed by
   `provider/deepseek/tools.rs::complete_tool_results`: every assistant
   `tool_calls` entry gets a result message under its own id, preserving
   supplied results (including denied/failed text) and synthesising a
   denied-or-failed result only for an unanswered call. Applied in
   `proxy/mod.rs::run_proxied` before context processing for all chat routes
   (a request with a missing tool result is invalid on any OpenAI-compatible
   route; paired conversations are unchanged). Test:
   `deepseek_hardening::tools::parallel_tool_calls_all_get_results_under_their_own_ids`.
2. **Reasoning replay.** Did not reproduce as a stripping defect in the
   current tree: `proxy/answer.rs::upstream_body` clones the body,
   `context/layer_one.rs` only caps/collapses tool-role messages, and
   `context/layer_two.rs` copies tail/head messages intact (the existing
   `acp_proxy::tool_carrying_request_passes_reasoning_content_back_in_full`
   already covered a tool turn). Added the requested coverage for both a
   tool-call turn and a no-tool-call turn with `reasoning_content` and
   `reasoning`, including after a long tool output goes through layer one:
   `deepseek_hardening::tools::reasoning_content_is_replayed_whole_on_tool_and_plain_turns`.
   No request-rewriting path removes the field; `complete_tool_results` also
   clones every message intact.
3. **Silent failures at HTTP 200.** Reproduced: proxy parsing recorded only
   metadata and never inspected content/tool calls/reasoning/finish reason, so
   any HTTP 200 was accepted as success; direct router parsing also returned
   empty content as success. Added conservative detection for prose tool
   calls (including DeepSeek tool-call markers/JSON-in-prose), empty
   content+reasoning with zero completion tokens after a tool result,
   one-sentence unfinished stops, and invalid tool-call arguments. Failures
   are retried once per model (`MAX_SILENT_RETRIES = 1`) then failed over
   through the existing fallback path (`outage` trigger), recorded in
   `routing.fallback`/`hutch:router` error records. The empty-content shape
   bumps the per-conversation session epoch before retry and on the final
   failure, so the next request uses a fresh session id; the error message
   carries `empty_after_tool_result` and `escalate to a fresh session`.
   Streaming assembly in `proxy/answer/sse.rs` concatenates content,
   reasoning, tool-call name/arguments fragments by `index`, ignores empty
   name fragments, and validates arguments before the response is accepted.
   Tests:
   `silent::prose_tool_calls_retry_then_fail_over`,
   `silent::unfinished_single_sentence_stop_is_retried_and_fails_over`,
   `silent::empty_after_tool_result_rotates_the_session_and_fails_closed`,
   `streaming::invalid_streamed_tool_arguments_fail_before_execution`, and the
   `sse` unit test for index/fragment assembly.
4. **Verbosity and context deaths.** Reproduced: effort existed only as an
   ad-hoc caller value, every direct reply defaulted to 256 output tokens
   with no reasoning headroom, and layer two triggered at 0.70 of the model
   window (734k for a 1M DeepSeek model). Fixed in `provider/deepseek/mod.rs`:
   per-turn-class effort (`routine` low, `standard` medium, judged work
   high), reasoning headroom added inside the requested completion budget and
   clamped to the model maximum, and a DeepSeek-family compaction threshold
   capped at 300,000 estimated tokens. The condenser uses the same
   model-aware path (`context/history.rs::process_history_for_model`) and
   keeps layer-one/layer-two preservation of assistant reasoning on retained
   turns, respecting shape 2. Tests:
   `effort_context::direct_effort_and_budget_follow_turn_class`,
   `effort_context::proxy_effort_is_high_for_judged_work_and_low_on_tool_followups`,
   `compaction::long_deepseek_run_compacts_before_the_context_limit`
   (a 30-exchange DeepSeek-shaped proxy run with compaction completes and
   writes one `context.condense` record, zero blocked/death records), plus
   the unit test capping a 1,048,576-token window at 300,000 tokens.
5. **Effort and route quality for judged work.** The judged-work top effort
   (`high`) is requested explicitly for DeepSeek routes; routine turns get
   `low` instead of a single default. OpenRouter DeepSeek routes send
   `provider.quantizations = [fp32, fp16, bf16, fp8, int8, fp6, unknown]`,
   excluding 4-bit (`fp4`/`int4`) while preserving unlabelled endpoints via
   `unknown`; non-DeepSeek routes keep no quantization filter. Tests:
   `effort_context::direct_effort_and_budget_follow_turn_class`,
   `effort_context::proxy_effort_is_high_for_judged_work_and_low_on_tool_followups`,
   `quantization::deepseek_route_excludes_4bit_endpoints_but_keeps_unknown`,
   `quantization::non_deepseek_routes_do_not_get_a_quantization_filter`.
6. **Session identity on plan routes.** Reproduced: OpenCode Go sent a session
   header from `run_id` (not a conversation identity), Command Code sent no
   session header at all, and setup chat calls had no Command Code header.
   Fixed in `provider/directory.rs` (Command Code `CommandCode-Session-Id`),
   `provider/proxy` (active conversation id; coding lane passes `chat_id` via
   `ProxyAttribution::set_conversation`), and
   `subscription/plan_key.rs` (plan-key HTTP calls send the provider's header).
   User-Agent is `Hutch/<version>` for every directory/plan call. Tests:
   `session::direct_plan_routes_send_identity_headers_stable_per_run_and_distinct_across_runs`
   (both direct plan routes: header and user agent present, stable within a
   run, distinct across runs),
   `session::proxy_session_is_stable_within_a_conversation_and_distinct_across_them`
   (same conversation/run and a new run in the same chat keep the same id;
   another chat differs), and
   `session::proxy_command_code_route_sends_command_code_session_and_user_agent`.
   ACP path evidence: `supervisor/coding/config/render.rs` renders OpenCode's
   only provider with `baseURL = <loopback ACP proxy>`, so OpenCode's own
   HTTP request terminates at the proxy and never reaches a plan provider
   directly; the proxy supplies the session header and user agent on every
   upstream request. There is no remaining ACP path that reaches a plan
   provider without those headers (Anthropic still fails closed, and direct
   router calls use the same `directory::request_headers` helper).

## Gate

`./scripts/check.sh` runs in full on this tree: format, clippy (`-D warnings`),
check, workspace tests, `guard-lines`/`check_limits.py`, dependency manifest
and performance harness check. Targeted evidence:
`cargo test -p hutch-daemon --test deepseek_hardening` (14 passed),
`cargo test -p hutch-daemon --test acp_proxy --test context_management --test
prefix_stability --test provider_router --test provider_openrouter --test
provider_keys --test subscription` (all passed), and the existing context
hardening private-run test (private runs still record only cost ticks).
