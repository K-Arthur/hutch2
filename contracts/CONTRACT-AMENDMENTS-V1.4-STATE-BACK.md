# Contract amendments v1.4 state-back

Position: item 8 in the single authoritative order (Kevin, December 18, 2026).
Base: `origin/main` at `f881d10195479dd5d9b82b1a4fba9a6eac1750a7` (PR #78
`perf-tui-frames`, merged December 21, 2026). The merge is an ancestor of
`origin/main` and this branch was cut from it.

## Item dispositions

1. **Cache-write shapes — landed.** C3 `CostRecord` gains optional
   `cache_write_input_tokens` (integer >= 0, default 0) and optional nullable
   `cache_write_rate_per_token` (number >= 0, default null), with prose in
   `contracts/c3-transcript-events.md`. C3 `CacheMeasurementPayload` gains the
   optional nullable fields shipped by the `hutch:router` cache-write
   measurement record: `cost_id`, `cache_write_state` (`measured`/`unavailable`),
   `cache_write_tokens`, `cache_write_field`, `cache_write_rate_per_token`,
   `cache_write_rate_source`, `unpriced_cache_write_tokens` and
   `cache_write_cost_usd`. C4 `Pricing` gains optional nullable
   `cache_write_per_token`; C1 `BudgetEntry` gains optional
   `cache_write_input_tokens` (default 0). Evidence: shipped
   `daemon/src/provider/execute/cache_write.rs` and `daemon/src/store/cost.rs`
   fields; `daemon/tests/provider_cache_write.rs` is the current unmapped
   carrier. Version bumps: C1/C3 `1.4.0`, C4 `1.1.0`.
2. **C1 run response references — landed.** `Run` now references `RunOrigin`
   through optional nullable `origin`; run transcript/detail unmapped records
   reference `ChannelMessage` through `RunDetailUnmapped` / `UnmappedEntry`
   when `source` is `hutch:channel` and `reason` is `channel message` (matching
   the shipped `hutch:channel` raw record). `RunOrigin` and `ChannelMessage` are
   no longer unreferenced schemas.
3. **ContextAccounting nullability — landed (pure ratification).** C1
   `ContextAccounting` keeps `blocked` required and makes every numeric field
   nullable and optional with default `null` (`original_tokens`,
   `layer_one_tokens`, `after_tokens`, `context_length`, `threshold_tokens`,
   `condense_count`). This ratifies the shipped omit-when-absent behaviour for
   blocked-only runs (`daemon/tests/context_management/hardening.rs` asserts no
   invented numbers).
4. **Run-start truth — landed (ruled December 18, 2026).**
   (a) C3 `run.started` gains optional nullable `run_cap_usd` captured from the
   run-start policy snapshot; C1 `RunDetail.run_cap_usd` reports the snapshot
   when present and falls back to the read-time policy cap for older records.
   (b) C4 `Model` gains optional nullable `hard_limit_tokens`,
   `compaction_trigger_tokens` and `output_cap_tokens` as per-model context
   limits resolved at call time. The Arden report file was not present in this
   local tree; the field names follow the brief's hard-limit / compaction
   trigger / output-cap terms. Router consumption is explicitly left on the
   follow-on list below, not shipped in this round.
5. **Coding lane check shapes — landed (pure ratification).** C3
   `diff.artifact` gains the `coding_checks` payload variant (configured and
   plain no-commands result shape plus config-error shape) with `configured`,
   `passed`, `statement`, `max_fix_attempts`, `fix_attempts`, command `checks`
   (`CodingCheckResult`) and `self_review` facts (`CodingSelfReview` /
   `CodingReviewFacts`). C1 `DiffArtifact` gains optional `checks` and
   `self_review` fields with `CodingCheckResult` / `CodingSelfReview` schemas.
   Shapes follow the shipped `daemon/src/supervisor/coding/gate_record.rs`.
6. **Run origin marker — landed.** C1 `RunCreate` accepts optional `origin`
   (`ClientOrigin`: `{platform: "desktop" | "phone"}`); C3 `run.started` carries
   optional `origin` with the same client platform shape. C1 `RunOrigin` gains
   kind `client`, optional nullable `client` platform and the `client:<platform>`
   `ref` form, while existing `ref` kinds remain unchanged. `S3.4` continues to
   consume `run.origin` read-only and invents nothing; its existing
   `X-Hutch-Client: android` send header can feed the writer.

## Version and compatibility evidence

- C1 `1.4.0`, C3 `1.4.0`, C4 `1.1.0`; C2 remains `1.3.0`, C5 remains `1.1.0`.
- C3 `schema_version` accepts `1.0.0` through `1.4.0` (widened, never narrowed);
  C4 `contract_version` accepts `1.0.0` and `1.1.0`.
- Conformance: `contracts/conformance/v1.4-records.jsonl` (7 records),
  `v1.4-c1.json` (6 C1 shapes), `v1.4-c4.json` (v1.0.0 and v1.1.0 records);
  prior v1.1/v1.2/v1.3 conformance files are unchanged and validated by the
  updated `scripts/check_contracts.py`.
- Daemon store validator tests: `daemon/src/store/validate/tests_v1_4.rs`
  validates the v1.4 conformance records, every prior schema version, cache
  cost/write fields, cap snapshot/client origin, coding checks variants and the
  v1.4 unmapped record. Provider validator test
  `provider::validate_v14::tests::accepts_v14_c4_records_and_prior_version` parses
  and validates both C4 conformance versions; parser/encoder preserve the new
  optional fields.
- Contract checker: `scripts/check_contracts.py` passed all meta and conformance
  checks (22 v1.1, 11 v1.2, 19 v1.3, 7 v1.4 C3 records; 2 Approval, 17 v1.3 C1,
  6 v1.4 C1 records; 2 v1.4 C4 records; C5 match). One named workaround:
  `jsonschema` and `openapi-spec-validator` are absent locally, so the run used
  the offline structural shim under `/tmp/opencode/shim` (the same pattern the
  v1.3 amendment recorded).
- Full gate: `./scripts/check.sh` -> `ALL CHECKS PASSED` on commit `f881d10`
  (1,156 files checked, 7 third-party dependencies declared, performance fixture
  harness OK).
- `guard-lines`: new files are under 250 lines; it still flags the touched
  pre-existing files that already exceeded its 250-line cap on `main`
  (`provider/parse.rs`, `provider/types.rs`, `provider/validate.rs`,
  `store/validate.rs`, `provider_support/mod.rs`, `metadata/local.rs`), which
  the repo gate enforces at 400 lines.

## Follow-on writer list (own slice)

1. **Cache-write writer:** emit `cache_write_input_tokens` and
   `cache_write_rate_per_token` on `CostRecord` and the optional cache-write
   fields (including `cost_id`) on `cache.measurement`; project
   `cache_write_input_tokens` into `BudgetEntry`; stop relying on the
   `hutch:router` `cache.write.measurement` unmapped record. Populate
   `C4.Pricing.cache_write_per_token` from the live rate sheet.
2. **Run-start cap snapshot writer:** capture `PolicyGate` snapshot
   `caps.per_run_usd` into `run.started.run_cap_usd` at run start and have
   `GET /v1/runs/{id}/detail` use it with the read-time fallback for old runs.
3. **Client origin writer:** consume `RunCreate.origin` (or the existing
   `X-Hutch-Client: android` mapping) into `run.started.payload.origin`, project
   `RunOrigin.kind = "client"`, `client` / `client:<platform>`; phone and desktop
   clients should send/read it without inventing values.
4. **C4 context limits writer + router consumption:** populate
   `hard_limit_tokens`, `compaction_trigger_tokens`, `output_cap_tokens` from
   the live provider capability source and resolve/consume them at call time
   (router behaviour is explicitly follow-on, not this round).
5. **Coding checks writer/projection:** map the shipped `hutch:coding`
   `coding_checks` record to C3 `diff.artifact` and project `checks` /
   `self_review` onto C1 `DiffArtifact`; keep the config-error and plain
   no-commands variants.
6. **Blocked-only ContextAccounting projection (optional):** if the daemon
   later chooses to emit an object instead of `null` for blocked-only runs,
   emit `blocked: true` with nullable/omitted numerics; no writer change is
   required for current shipped null behaviour.
