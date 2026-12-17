# Context hardening state-back: no request the budget can refuse

Minted Dec 16, 2026 from the S1.16 context hardening follow-up and the harness
comparison root-cause addendum. This is the brief's state-back for Lane A.

## Base and freshness

- Branch `agent/context-hardening`, cut fresh from `origin/main` at
  `04cb58056d8cc76baea8f707427e9fe6b51be82f` (PR #49, carrying context
  management PR #53 at `a1dd53d`). Local HEAD matched origin/main before any
  edit; no newer `origin/main` exists in this clone.
- The shared checkout carried uncommitted S3.1b changes in `clients/mobile/`
  and `daemon/src/push/`; this slice was built in a separate worktree from
  `origin/main` and touches none of that territory. Write set is `daemon/`
  only, excluding `daemon/src/push/` and its tests. No dependencies added or
  changed.

## Decisions and sizing

1. **Hard condense request cap.** One outbound condense request body is capped
   at `MAX_CONDENSE_REQUEST_TOKENS = 4096` estimated tokens using the landed
   deterministic bytes-over-4 estimate (`ceil(UTF-8 bytes / 4)` of the exact
   serialized outbound HTTP body). The chunk builder targets 3072 span tokens
   (`CHUNK_SPAN_TARGET_TOKENS`) to leave room for the condenser system prompt,
   goal, approvals and JSON envelope; the exact body check still runs before
   every send and returns a shrink signal if it exceeds 4096. Chunks are sent
   oldest first; each chunk's summary joins the running summary in order
   (blank-line join) and one summary block covers the whole span. Layer one is
   unchanged.
2. **Reserve rule and plain degradation.** Before any condense send the route's
   estimated cost is `estimated_input_tokens * prompt_per_token +
   explicit_output_ceiling * completion_per_token` (input plus allowed output
   held against the remaining budget, matching the failure case). Remaining
   budget is the minimum of `per_run_usd - run spend` and `per_day_usd - day
   spend` from the transcript store; no caps means unlimited, unknown spend
   refuses the check. A refusal shrinks the chunk; if a single message still
   cannot fit (cap or budget), the run stops condensing for that run in memory,
   records one `hutch:context` `event: "context.condense.blocked"` unmapped
   record in plain language (what is blocked, why, and that the run continues
   and stays resumable from the store), and continues the main request.
   Provider errors during a condense call are caught on the same blocked path;
   the provider's wording is never copied into the record or response.
   Private runs apply the same rule in memory only and write no content record.
3. **Cheapest housekeeping route, private exception kept.** Non-private
   condenser calls resolve the cheapest available tier in router provider
   order: `cheap` first, then `local`. If neither exists the condenser is
   blocked plainly and never silently uses the run's main model. Private runs
   keep the landed rule exactly: the run's own pinned model and its credential
   path, in memory only, with no second provider.
4. **Explicit output ceilings.** Every outbound router prompt request carries
   `max_tokens` explicitly and never relies on a provider/model default. The
   ceiling comes from the route's own setting or the router default, then the
   model's configured `max_output_tokens` caps it; value per route:
   - direct `run_task`: source = route's own `RunRequest.max_tokens`
     (router default value 256 when omitted), capped by the selected model's
     configured `max_output_tokens`;
   - proxied main request: source = client `max_tokens` when present, else
     router default value 256, capped by the attempted model's configured
     `max_output_tokens`;
   - condenser: source = route own setting value 512, capped by the
     housekeeping model's configured `max_output_tokens`;
   - intent checker: source = route own setting value 180, capped by the
     checker model's configured `max_output_tokens`;
   - all models: the model's configured `max_output_tokens` is the upper
     bound; `output_ceiling` treats missing/zero as the router default 256 and
     always emits a positive ceiling at or below `max_output_tokens`.
5. **One budget policy per run.** Housekeeping shares the run's policy caps
   and store spend. `router.json` accepts an optional `housekeeping` key only
   to refuse it when it attempts an independent pin: a `provider`, `model`,
   `provider_id` or `model_id` field at top level or under a step object is
   refused at load with a message naming the path and "independently of the
   run's budget policy".
6. **One inspectable place.** `GET /v1/housekeeping/routes` (C1 extension
   route) returns the effective step routes from
   `provider::housekeeping::summary_json`, the same resolver the condenser
   uses. Each route entry names `step`, `provider`, `model`, `tier`,
   `selection`, `rule_id` and `budget`; top-level `budget` carries the shared
   caps and `private_runs` documents the private exception. Client display is
   a later follow-up.
7. **Diagnostics ordering.** A housekeeping billing refusal produces
   `kind: "provider_billing"` with top-level `first_check:
   "housekeeping_route"`, `diagnostic.first_check:
   "housekeeping_route"`, `diagnostic.checks` ordered
   `["housekeeping_route", "run_budget", "provider_allowance"]`, and the
   unmapped record reason and plain language say the housekeeping route was
   checked first while the main agent continues.

## Edge cases and failure paths

- Empty approve/goal/history: layer one pins head and tail; no span means no
  condense and no blocked record.
- Oversized single middle message: chunk shrinks to one message, exact body
  exceeds 4096, blocked `condense_cap` record, main request continues.
- Zero/tiny cap with priced cheap route: blocked `run_budget` record before
  any provider call; repeated proxied requests do not retry condensing or
  duplicate the record.
- Provider 402 or billing-worded 4xx on condense: blocked
  `provider_billing` record; no raw provider body text in store, run detail or
  proxy response; main request succeeds.
- Unpriced/unknown spend for a capped run: conservative budget refusal
  (`run_budget`) rather than treating unknown as zero spend.
- Private run: own model, memory-only blocked state, zero store records beyond
  cost ticks.

## Brief vs older document

BUILD-PLAN's S1.16 addendum listed "provider billing error wording is never
the user-facing message" as a future principle; the minted brief makes it a
build requirement inside item 2 and its done-when. This slice follows the
brief and suppresses provider billing wording on the condenser failure path.

## Contract amendments seed list (contracts/ untouched)

- C1: add the housekeeping routes read shape (`GET /v1/housekeeping/routes`,
  route and budget fields) and the blocked-condense state/accounting field in
  run detail if it becomes first-class.
- C3: add a first-class condense/blocked event type or context accounting
  field; today both `context.condense` and `context.condense.blocked` ride
  `hutch:context` unmapped records. Provider billing wording stays out of the
  contract surface.

## Tests named

- `context_management::hardening::oversized_span_condenses_in_chunks_under_the_hard_request_cap`
- `context_management::hardening::budget_refusal_degrades_plainly_and_stops_condensing`
- `context_management::hardening::hard_cap_refusal_degrades_plainly`
- `context_management::hardening::billing_failure_checks_housekeeping_route_first_and_leaks_no_provider_text`
- `context_management::hardening_housekeeping::every_outbound_request_carries_an_explicit_output_ceiling`
- `context_management::hardening_housekeeping::housekeeping_pin_configuration_is_refused_with_the_reason_named`
- `context_management::hardening_housekeeping::housekeeping_route_summary_matches_the_route_the_run_used`
- existing `context_management::layer_two` asserts the non-private condenser
  lands on `cheap-model`; `context_management::private` asserts the private
  condenser keeps `cloud-model`; `provider::request` adds billing
  classification coverage.
