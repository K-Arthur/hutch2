# contracts

The C1–C5 contracts from BUILD-PLAN section 2. The prose file explains what the
contract is, why it has that shape, and how it may change. The machine file is
what code is built against. Not here: implementations.

| Contract | Prose | Machine file | Version |
|---|---|---|---|
| C1 Client API | [c1-client-api.md](./c1-client-api.md) | [c1-client-api.yaml](./c1-client-api.yaml) (OpenAPI 3.1) | `/v1`, `1.23.0` |
| C2 Policy decision | [c2-policy-decision.md](./c2-policy-decision.md) | [c2-policy-decision.json](./c2-policy-decision.json) (JSON Schema 2020-12) | `1.4.0` |
| C3 Transcript events | [c3-transcript-events.md](./c3-transcript-events.md) | [c3-transcript-events.json](./c3-transcript-events.json) (JSON Schema 2020-12) | `1.9.0` |
| C4 Provider capability | [c4-provider-capability.md](./c4-provider-capability.md) | [c4-provider-capability.json](./c4-provider-capability.json) (JSON Schema 2020-12) | `1.4.0` |
| C5 Design tokens | [c5-design-tokens.md](./c5-design-tokens.md) | [c5-design-tokens.json](./c5-design-tokens.json) (token values) | `1.1.0` |

C5's machine file is the token value document, not a JSON Schema: the values are
the artifact every surface consumes, and the shape and rules are fixed in its
prose. C1, C2, C3 and C4 are validators the code and tests build against.

## Version drift gate

The machine files above are the single source of truth. `scripts/check_versions.py`
uses only the Python standard library and runs inside `scripts/check.sh`; it fails
when:

- C1-C5 machine versions disagree with the table above, C2-C4 title versions or
  the generated desktop tokens (`clients/desktop/web/src/tokens/tokens.json`);
- C3/C4 accepted-version enums disagree with `daemon/src/versions.rs`
  (`C3_SCHEMA_VERSION` plus `C3_LEGACY_SCHEMA_VERSIONS`, `C4_CONTRACT_VERSION`
  plus `C4_LEGACY_CONTRACT_VERSIONS`);
- production Rust hardcodes a semver literal outside the canonical version files
  instead of using the shared constants;
- current C3/C4 versions have no conformance record.

When amending a contract: bump the machine contract and prose, add conformance
evidence, widen the legacy accepted-version list (never narrow it), update the
writers/readers/constants, then run `./scripts/check.sh`. On-load migrations
accept every listed legacy version, normalize writes to the current version,
and reject unknown versions untouched; any legacy field transforms belong in
that migration path rather than silent reader fallbacks.

## v1.1 amendment (December 13, 2026)

C1, C2, C3 and C5 were amended to v1.1 before S1.6, ratifying what S1.4, S1.5,
S2.3 and S2.5 shipped. C1 gains the interrupted state, the joined run detail and
the daemon control routes. C3 gains four event types (interruption, policy
decision, approval expiry and withdrawal), the policy fields on
`approval.requested`, tool argument provenance, session-scoped unmapped records
and a settled `expires_at` source. C2 gains day and class spend and the tier
coverage rule. C5 refreshes to the frozen Figma v1 values. C4 is untouched. The
changes are additive for readers: existing records remain valid.

## v1.2 amendment (December 14, 2026)

C1, C2 and C3 were amended to v1.2, ratifying what S1.6, S1.7 and S1.8 shipped
and reconciling prose with the machine shapes. C1 adds optional `policy_reason`
and `decision_id` on `Approval`, and contracts the `/v1/standing-rules` routes
and schemas (list, create, edit, revoke, refusals and response shape). C3 adds
the `standing_rule` lifecycle event and the `routing.decision`, `routing.fallback`,
`routing.fallback_served` and `cache.measurement` events, with `1.2.0` as the
new write version while `1.0.0` and `1.1.0` records remain valid; `routing.decision`
also carries S1.8's prompt-assembly summary. C2's `send` `StandingRule`
conditional now requires `send_exception`, matching the prose and shipped rule
validation. C4 and C5 prose is reconciled with unchanged machine values (their
versions do not move). Changes are additive for readers; see
`contracts/conformance` for the v1.2 evidence.

## v1.3 amendment (December 17, 2026)

C1, C2 and C3 were amended to v1.3, ratifying the extension routes and record
shapes shipped since v1.2. C1 contracts the bot, skills/gate, coding/diff,
digest/trigger, brief, private-model, spend, housekeeping, push, pairing, setup,
subscription, plan-key and provider-key routes plus `Approval.decided_by`,
`Approval.intent_flag`, `RunDetail.context_accounting`, `RunCreate.provider`
and the expanded C3 event enum. C2 corrects the outside-workspace write prose
(they park, not deny) and adds the optional `intent` object to the decision
schema. C3 adds thirteen event types (`memory.write`, `handoff`, `skill.gate`,
`mcp.refusal`, `channel.message`, `schedule`, `trigger`, `digest`, `brief`,
`watcher`, `diff.artifact`, `context.condense`, `pairing`), the additive
`ScopedEnvelope`, optional attribution fields on cost/routing payloads, private
and intent markers on approval payloads, and `1.3.0` as the new write version
while `1.0.0`, `1.1.0` and `1.2.0` records remain valid. C4 and C5 prose is
reconciled with unchanged machine values (their versions do not move).
Changes are additive for readers; see `contracts/conformance` for the v1.3
evidence.

## v1.4 amendment (December 18, 2026)

C1, C3 and C4 were amended to v1.4, v1.4 and v1.1 respectively, ratifying the
shipped shapes named in the December 17 seed list and closing the six gaps.
C1 adds optional `Run.origin` (`RunOrigin`), `RunCreate.origin` (`ClientOrigin`),
a `client` origin kind/platform on `RunOrigin`, the `run.started.run_cap_usd`
snapshot reference with read-time fallback, `BudgetEntry.cache_write_input_tokens`,
`DiffArtifact.checks`/`self_review`, nullable blocked-only `ContextAccounting`
numeric fields, and references `ChannelMessage` from run transcript/detail
unmapped records. C3 adds optional `run.started.run_cap_usd` and the client
origin object, optional `CostRecord` cache-write token count and rate, optional
nullable cache-write fields on `cache.measurement`, and the `coding_checks`
`diff.artifact` payload variant covering the lint/test gate, bounded fix
attempts and self-review. C4 adds optional nullable `Pricing.cache_write_per_token`
and per-model context limit fields (`hard_limit_tokens`,
`compaction_trigger_tokens`, `output_cap_tokens`) resolved at call time, with the
router consumption on the follow-on list. C2 and C5 are untouched and prior
version records remain valid; see `contracts/conformance` for the v1.4 evidence.

## Change rules

A contract change after Phase 1 starts needs a note in the pull request, a
version bump where the contract is versioned, and the board told so every lane
building against it knows. C1 is `/v1` from day one; it takes `/v2` for a
breaking change. C2's reason codes, C3's event types, C4's provider/routing
enums and C5's token names, modes, residents and states are closed lists: adding
to or changing one is a contract change, not a patch. Additive changes that an
existing consumer can ignore may stay within the current major version; anything
else needs a migration note.

The slice that implements a contract owns its tests, not its shape. A test that
needs a different shape is a signal to bring the change back here, not to edit
the schema in the implementation lane.

## v1.19 / v1.9 amendment (December 29, 2026)

C1 moves to `1.19.0` (on top of 1.18.0's coding workspace routes), C2 to `1.4.0`
and C3 to `1.9.0` additively for computer use approvals with a page picture. Approval records gain optional `kind:
"computer"` and a `computer` payload (`sentence`, `class`, `actor`, the
person's `intent`, typed `target`, optional `box` and redacted screenshot
metadata). `GET /v1/approvals/{approval_id}/screenshot` serves the redacted PNG
from this computer for seven days; it is never synced, never exported and never
taken in a private run. `allow_run` joins the approval options and decision
values for run-scoped computer site grants, with `GET /v1/computer/grants` and
`POST /v1/computer/grants/{run_id}/end`. Conformance: `v1.9-records.jsonl` and
`v1.10-c1.json` (the C1 1.18.0 coding workspace evidence stays in `v1.9-c1.json`).

## v1.20 amendment (December 29, 2026)

C1 moves to `1.20.0` additively with routine workflow completion: multi-step
routines, typed deterministic page-change conditions, routine webhook and
watcher triggers, routine-scoped hook tokens, conversation/Feed delivery and
failure alerts. Conformance: `v1.11-c1.json`.


## v1.21 amendment (December 29, 2026)

C1 moves to `1.21.0` additively with per-assistant allowed browser sites:
`allowed_sites` on `GET /v1/agents/{agent_id}/computer`, `POST
/v1/agents/{agent_id}/computer/sites`, and `POST
/v1/agents/{agent_id}/computer/sites/remove`; the assistant capability grant
(`bots/<id>.json`, schema `1.3.0`) carries `allowed_domains` narrowing the
global policy allowlist.

## v1.22 amendment (December 29, 2026)

C1 moves to `1.22.0` additively for browser take-over, hand-back and the live
panel (C2, C3, C4 and C5 are unchanged). `GET /v1/computer/sessions` items gain
`state` (`agent_controlled`, `paused`, `take_over`); the session control routes
`POST .../takeover`, `.../handback`, `.../pause`, `.../resume` and `.../input`
join the stop route; `GET .../live` is an SSE stream of controller state and
loopback frames while a panel is open. Frames, input and page text are never
stored, input is accepted only while `take_over`, and controller changes ride
the leased run as `computer.session.state` unmapped records.

## Provider and media amendment (December 29, 2026)

C4 moves to 1.4.0 additively: explicit compatible/native protocol ids
(`anthropic_compatible`, `gemini_native`, `bedrock_converse`,
`bedrock_mantle`, `vertex_anthropic`, `azure_openai`), provider `region` and
`runtimes`, model identity/alias/route-capability fields, and optional
provider `organization`, `project` and `api_version` identifiers. C1 moves to
1.23.0 additively: the provider catalog, account-profile and runtime routes,
integration-matrix catalog fields, media/speech/music provider directory and
asynchronous generation jobs, and search-provider configuration routes. Prior
records remain valid; conformance evidence is in `contracts/conformance`
(`v1.3-c4.json`, `v1.14-c4.json`, `v1.23-c1.json`).
