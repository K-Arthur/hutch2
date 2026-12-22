# Prefix stability for the router state-back

Item 11 (Kevin, December 18, 2026), adopted from the Arden research
(recommendation 2). This is the brief's state-back for keeping provider
requests prefix-stable and making mid-run prefix changes visible as a cost.

## Base and freshness

- Branch `agent/prefix-stability`, cut fresh from `origin/main` at
  `8ebb370ec4f1` (PR #81 merge, item 10). `git merge-base --is-ancestor
  8ebb370ec4f1 origin/main` passed before starting; local `origin/main` matched.
- Write set is `daemon/` only (router, context request construction, tests,
  README, this state-back). No dependency added or changed.
- Work was done in `.worktrees/prefix-stability` because the shared checkout
  carried unrelated uncommitted client work.

## Router research: where prefixes could break

The multi-step run path is the ACP proxy: `Router::run_proxied` in
`daemon/src/provider/execute/proxy/mod.rs` receives each client step for one
`run_id`, runs `prepare_context`, scrubs the body, re-parses the request and
forwards `answer::upstream_body` (which changes only `model`, `max_tokens`,
OpenRouter `usage`/`provider`/`stream_options`, never `messages` or `tools`).
Routing/fallbacks are per-step; prompt caches are per route.

Findings before the change:

1. **Layer one rewrote earlier messages as the window slid (avoidable, fixed).**
   `context/layer_one.rs` collapsed every non-approval tool message between
   the head and the last `KEEP_RECENT_EXCHANGES = 4` assistants and capped tail
   tool outputs at 4,096 bytes. Across an append-only multi-step run, a tool
   result first sent capped/verbatim in the tail moved into the middle once a
   fifth assistant arrived and was replaced by the one-line
   `[observation collapsed: ...]` marker. The step-5 request was not a prefix
   extension of step 4. Measured on the fixture cache server (OpenAI and
   OpenRouter routes): cached prefix tokens `[0, 1119, 2184, 3249, 0, 0]`;
   first rewrite at step 5, message index 3 (`[truncated: kept=4096 ...]` ->
   `[observation collapsed: ...]`). The regression test fails on this before
   the fix (see `daemon/tests/prefix_stability.rs`).
2. **Layer two condensation (unavoidable, named and priced).** At the threshold
   the oldest unsummarized middle span is replaced by a summary block; this is
   the context defence and must rewrite that part of the request. It is the
   named unavoidable in-daemon mutation: `context/prefix.rs` + `prefix.rs`
   record `prefix.mutation` with reason `context_condense`, the first changed
   message index and the re-read suffix tokens/cost; the existing
   `context.condense` record keeps before/after tokens and bytes, and PR #65's
   `cache.measurement` / `cache.write.measurement` keep the provider's actual
   cache tokens. Reasoned cost: every token from the first rewritten message to
   the end misses the cache (provider may need to write it back).
3. **Hard context-limit fallback (unavoidable escape hatch, named).** If a
   frozen history has already reached the model's hard `context_length`,
   `context/mod.rs::layer_one_for_run` re-runs layer one without the freeze so
   the run does not fail on a context error; the prefix guard reports
   `context_limit_shrink` with the same suffix re-read estimate.
4. **Client-side mid-run mutations (visible as cost).** The proxy never
   rewrites the client's `tools` array or earlier history. Progressive tool
   loading under the S1.10 catalogue, or any client changing tools/history
   between steps, changes the cached prefix; `prefix.rs` records
   `tool_list_changed` (tools precede messages, so the whole tools+messages
   payload is estimated as re-read) or `history_rewritten` (suffix from the
   first differing message). No daemon code path currently adds or removes
   proxy tools mid-run; the guard makes the external mutation visible.
5. Non-mutating observability kept: private runs still write no new record
   (prefix stability/freeze runs in memory; only their cost ticks are stored),
   and direct `run_task` runs are one request per run so have no mid-run steps.

## Change

- `context/layer_one.rs::process` takes the run's frozen entries (raw message
  SHA-256 + processed representation) and reuses the processed form verbatim
  for every raw message whose hash still matches. New/appended messages are
  processed normally (head intact, new tail capped, new middle collapsed);
  once sent, a message is never re-collapsed or re-capped. `FrozenPrefix`
  stores digests plus processed forms (no duplicate raw history).
- `context/mod.rs::process_history` accepts the frozen prefix, carries it
  through layer two, and returns the updated frozen entries. `ContextMemory`
  stores frozen entries and the per-route prefix snapshot (bounded by the
  existing `MAX_TRACKED_RUNS = 256`).
- `context/prefix.rs` compares the outbound `tools` + `messages` prefix per
  route (`provider/model`) using SHA-256 per message; `proxy/prefix.rs` appends
  one `hutch:router` / `prefix stability` unmapped record on any change:
  `event: "prefix.mutation"`, `reasons`, `route`, `first_changed_message`,
  `re_read_bytes`, `re_read_tokens_estimate`, `estimated_re_read_cost_usd`
  (tokens * configured `prompt_per_token`), `cache_mechanism`, `cost_basis`,
  `note`. Prompts are untouched.
- `provider/execute/proxy/context.rs` returns `ContextBody { body, condensed,
  context_limit_shrink }` so the guard can name condense vs limit shrink.

## Before and after evidence (fixture cache run)

Fixture server simulates provider prefix caching: it returns
`cached_tokens = previous_prefix_bytes / 4` only when the current `tools` and
`messages` prefix extends the previous request unchanged; otherwise 0.

Before fix (checked out `8ebb370ec4f1` in a detached scratch worktree with the
same test support):

```
BEFORE route=OpenAi cached_reads=[0, 1119, 2184, 3249, 0, 0] first_rewrite=Some((5, 3))
BEFORE route=OpenRouter cached_reads=[0, 1119, 2184, 3249, 0, 0] first_rewrite=Some((5, 3))
```

After fix (`cargo test -p hutch-daemon --test prefix_stability -- --nocapture`):

```
route=OpenAi cached_reads=[0, 1119, 2184, 3249, 4314, 5378]
route=OpenRouter cached_reads=[0, 1119, 2184, 3249, 4314, 5378]
condense_mutation={"event":"prefix.mutation","reasons":["context_condense"],"route":"test/cloud-model","first_changed_message":2,"re_read_bytes":4999,"re_read_tokens_estimate":1250,"estimated_re_read_cost_usd":0.00125,...}
tool_mutation={"event":"prefix.mutation","reasons":["tool_list_changed"],...,"re_read_tokens_estimate":182,...}
history_mutation={"event":"prefix.mutation","reasons":["history_rewritten"],...,"first_changed_message":1,"re_read_tokens_estimate":143,...}
```

## Tests and edge cases

- `daemon/tests/prefix_stability.rs`:
  - `prefix_stability_and_cache_reads_hold_on_openai_and_openrouter_routes`
    (6 append-only steps on both proxy routes; asserts every step's messages
    begin with the previous step's messages unchanged, tools unchanged, cache
    reads non-decreasing after the first step, no mutation record).
  - `condense_prefix_rewrite_is_recorded_with_re_read_cost` (condense fires on
    step 2; asserts `context_condense` mutation with first changed index,
    positive tokens/cost, and the existing `context.condense` record).
  - `tool_list_mutation_is_recorded_with_re_read_cost` (tool list change only).
  - `rewritten_earlier_history_is_recorded_with_re_read_cost` (client rewrite).
- Edge cases: empty/short history freezes trivially; identical repeated body
  produces no mutation; route switch resets the snapshot (different cache
  anyway); branch/rewrite falls back to fresh layer one and is reported;
  messages only appended in chunks stay prefix-extending; private runs keep
  zero new records; `MAX_TRACKED_RUNS` bounds memory.
- Existing suites still cover private-only cost ticks, layer-one/layer-two,
  context hardening, PR #65 cache-write pricing and ACP proxy.

## Gate

`./scripts/check.sh` ran in full on this tree: ALL CHECKS PASSED (receipt
pasted in the PR). Targeted evidence:
`cargo test -p hutch-daemon --test prefix_stability` (4 passed, 0 failed),
`cargo test -p hutch-daemon --test context_management --test acp_proxy --test
prompt_cache --test provider_cache_write`.
