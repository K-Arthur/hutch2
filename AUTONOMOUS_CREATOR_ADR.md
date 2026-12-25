# Autonomous Creator Pivot — Phase 0 Architecture Decision Record

- **Status:** Approved (2026-12-24; D1 & D11 amended to demote selected editing/planning surfaces to lazy secondary depth views rather than hard-deleting; read-only Phase 0 audit, no application code changed)
- **Date:** 2026-12-24
- **Repository:** `/home/karthur/CodingProjects/hutch`
- **Audited baseline:** branch `agent/media-adr-verification`, local HEAD `0b1281a` with the existing working-tree Creator Studio changes left untouched. Every claim below was checked against the working tree, not against committed HEAD alone.
- **Deliverables:** this file and `.agent/results/AUTO_PHASE0.json` (no commit, no source edits, no new dependencies).
- **Direction:** re-orient Hutch from an in-app manual video editor / social calendar toward a low-intervention autonomous creator assistant driven by **Text + Voice**, **progressive Skills**, **optional GitHub MCP servers**, and **multi-model routing**.
- **Relationship to prior docs:** `docs/creator-chat-first.md` already states the chat-first intent. This ADR makes the consequential architecture calls explicit and identifies what must be pruned or repaired before building on it. Earlier manual-editor sections in `CREATOR_STUDIO_ADR.md` are not a blueprint for further UI investment.

## 0. Executive decision

Hutch should own the **agent loop, policy/safety gates, transcript/memory, local media/publishing primitives, and the model router**. It should not own a hand-driven timeline editor, week-calendar UI, post inspector, or provider-specific wrapper zoo.

| Keep and harden | Prune or demote from the product front door | Build next (after approval) |
| --- | --- | --- |
| Lean daemon, C1/C2/C3 contracts, SSE, `Routines` scheduler, policy/spend/secret/scrub layers, local voice host | **Demote to lazy secondary depth view (not hard-deleted):** Desktop `Video studio` (`#/creator`) — remove from primary nav/onboarding; keep behind `"Open in Studio"` on Result Cards (zero warm-start impact, frozen UI scope) | Agent tool bridge behind policy (no daemon token in ZeroClaw) |
| `hutch-media` engine and typed media tools (probe/final-cut/QC/NLE/EditPlan/style `hard_no`) | **Demote to lazy secondary depth view (not hard-deleted):** Desktop week calendar, content queue & post inspector (`#/studio`) — remove from primary nav; keep behind `"View plan & schedule"` from Planner cards/Routines (frozen UI scope); collapse Settings > Creator forms into minimal Connections & MCP | Progressive-disclosure Skills catalog + on-demand references |
| Studio backend ledger: hash-bound approval, idempotency, backoff, missing-slot policy, Export Bundle | **Demote out of primary tabs:** TUI Creator Studio three-tab manager — keep behind explicit `/studio detail` slash command | Multi-model capability gaps for DeepSeek-V4.1-Flash (`1214`), vision, effort, parallel tools, off-peak routing |
| Ready-made assistants + shipped Skills + first-use digest gate + MCP allowlist classes/prices | **Prune from core:** `daemon/src/studio/videogen/*` provider wrappers + Desktop `creator-videogen-drawer` UI | MCP lazy supervisor, Streamable HTTP/SSE, image content blocks, pinned optional presets |
| Provider router, C4 capability records, fallbacks, pricing, secret allowlist | **Simplify:** 28 media + 31 studio model-facing tools → ~8–10 composite creator tools | Text + Voice creator job lane, result cards, content-free notices, evals |

**Three safety findings must be closed before autonomy levels are trusted.** They are verified in this tree and are not hypothetical:

1. **Model-facing approval tools exist.** `daemon/src/studio/tools.rs:66,72` exposes `studio_item_approve` and `studio_item_publish`; `daemon/src/ready_made/skills/creator-edit-video/SKILL.md:4` lists `edit_plan_approve` in `allowed-tools` even though its prose says the person decides. There is no agent tool bridge yet, but any bridge that forwards declared tools would hand the model self-approval capability. Approval actions must never be model-callable.
2. **Publishing bypasses `PolicyGate`.** `daemon/src/studio/publish.rs:68,191-211` gates dispatch on hash-bound item approval or `auto_publish_matches` (`publish.rs:213`), not on a `C2` `ActionClass::Send` decision. `studio/scheduler.rs` calls the same publish path directly. This conflicts with the contract that sending is consequential and always gated.
3. **Paid generative video is not actually parked.** `daemon/src/studio/videogen/service/exec.rs:31-74` checks draft/hard-no/spend caps, then calls `adapter.submit` at line 68; `record_videogen_spend` (approval anchor + budget tick) is recorded afterwards at line 74. `guard.rs:183-263` writes an `approval.requested`-shaped record but never waits for `PolicyGate` approval. Do not ship this path as a paid autonomous action; either route it through a real `ActionClass::Pay` gate or remove it from core.

---

## 1. Keep vs. prune: audit of prior video/planner code

Measured on the audited working tree: `media/src/` is 47 Rust files / ~10,250 LOC; `daemon/src/media/` is 47 files / ~10,608 LOC; `daemon/src/studio/` is 82 files / ~18,023 LOC; Desktop creator/studio JS+CSS is ~7,062 LOC with ~2,364 LOC of tests; TUI creator code is ~1,710 LOC with ~658 LOC of tests. The engine and ledger are substantial assets; the manual chrome around them is the part that conflicts with the pivot.

### 1.1 Keep, repurpose, or simplify

| Area / verified paths | What already exists in tree | Decision | Pivot action |
| --- | --- | --- | --- |
| Daemon channel, SSE, auth, run lifecycle (`daemon/src/channel/*`) | Bearer-gated loopback HTTP, SSE, single-active-run guard, persistence. | **Keep** | Keep as control plane. Add creator job lane/attachments rather than replacing it. |
| `Routines` scheduler (`daemon/src/scheduler/runner.rs:24`, `daemon/src/studio/scheduler.rs:16`) | 1 s tick, condvar wake, missed-slot policy, retry backoff; no separate poll thread. | **Keep** | Reuse for off-peak job wake and publishing; add provider peak windows, not a new timer. |
| Policy, spend, credentials, scrub (`daemon/src/policy/*`, `daemon/src/provider/credentials/*`, `daemon/src/scrub/*`) | C2 allow/deny/park, Send gating, spend caps, OS keychain/0600 fallback, `platform_tokens.*` and `videogen_key.*` slots, post-tool scrubbing. | **Keep and repair use-sites** | Wire publishing and paid generation through these gates; do not weaken existing checks. |
| Transcript store and run records (`daemon/src/store/*`, `contracts/c3-*`) | Append-only store, run joins, approval projections, cost rollups. | **Keep** | All UI counts, job state and cost remain derived from the store; never cache counters. |
| Voice host + voice routes (`voice/`, `daemon/src/voice/*`, `daemon/src/channel/voice/*`) | Local ASR/TTS, lazy host, SSE, `bot_id` run hand-off (`channel/voice/runs.rs:16`), cloud realtime disabled. | **Keep** | Add creator job metadata/handoff and spoken status updates; keep “voice never approves”. |
| Media engine (`media/src/*`, 47 files / ~10,250 LOC) | Pinned FFmpeg, OTIO, whisper.cpp, libass, pinned license bundle, probe/analyze/verify/thumbnail/render, VFR normalize, multicam, NLE FCPXML/XMEML/OTIO, two-stage QC/evidence, EditPlan, style `hard_no`. | **Keep** | Treat as deterministic local engine reached only through typed tools/services. Do not turn it into an editor UI. |
| Media daemon service (`daemon/src/media/*`, 47 files / ~10,608 LOC) | 28 typed tools (`catalog.rs` 12 + `catalog_assistant.rs` 16), job queue, SSE events, undo revisions, resumable provenance, host RPC. | **Keep, simplify agent surface** | Keep typed implementation; expose a small composite creator surface to models (see §1.2). |
| QC and evidence (`media/src/qc/*`, `daemon/src/media/qc.rs`) | Deterministic detectors; contact sheets + audio window stats saved per flagged finding; report JSON; explicit resolution. | **Keep and connect vision** | Return contact sheets as image content blocks/artifacts to the model, not only paths (§2.4). |
| Style/hard-no + EditPlan (`daemon/src/media/style/*`, `edit_plan/*`) | Confirm-once `CreatorStyleProfile`, workspace override preserves user `hard_no`, deterministic timeline/edit-plan enforcement. | **Keep** | Single source of truth for creator memory. Skills may reference it; skills never override it. |
| Studio backend ledger (`daemon/src/studio/{model,store,plans,platform,fit,preflight,staging,accounts,oauth,scheduler,publish,publisher,provenance,settings,workflows,tools}`) | Plan/variant model, hash-bound approval, idempotency ledger, OAuth PKCE, token refresh, export bundle, 31 tools, direct YouTube/Instagram/TikTok adapters. | **Keep thin; prune manual CRUD UI and optional wrappers** | Keep safety/ledger/adapters as tools. Freeze new provider wrappers; route optional networks via Skills/MCP. Remove auto-publish bypass (§1.3). |
| Studio workflows (`daemon/src/studio/workflows.rs`) | Four templates (`launch_pipeline`, `shorts_repurpose`, `weekly_calendar`, `export_fallback`). | **Repurpose** | Replace calendar-centric presets with skill-driven creator jobs; keep template data only if skills call it. |
| Ready-made assistants (`daemon/src/ready_made/`, 4 `SKILL.md` files) | Studio/Planner templates, install skills + bot with `skill.<id>` only, first-use gate not bypassed. | **Keep/expand** | Keep install flow; expand/rename shipped pack to the workflows in §3.6; remove approval tools from allowed-tools. |
| Skills engine (`daemon/src/skills/*`, 8 files / ~1,267 LOC) | `SKILL.md` frontmatter, scripts, digest, first-use gate, script proposals via policy, layer injection. | **Keep and upgrade** | Convert to progressive disclosure (§3); enforce loader caps currently only in drafts. |
| MCP host (`daemon/src/mcp/*`, 4 files / ~923 LOC) | Stdio JSON-RPC, per-server allowlist, tool classes/prices, `ToolHost` + policy gate, refusal records. | **Keep and upgrade** | Add lazy persistence, Streamable HTTP/SSE client, image/resource content, per-run tool bridge (§4). |
| Provider router (`daemon/src/provider/*`) | C4 capability model, live metadata/prices, routing/fallback/variants/ZDR, DeepSeek 1214 hardening module, Responses/Persistent path, proxy. | **Keep, extend** | Close DeepSeek-V4.1-Flash, effort, vision, parallel-tool and off-peak gaps (§2). |
| Desktop ready-made flow + connections (`views/ready-made.js`, `shell-ready-made.css`, settings connections) | Add-assistant dialog + one-at-a-time skill review + connect keys/OAuth. | **Keep** | This is the low-intervention front door seed. Keep UI small; do not link it to a calendar editor. |
| Desktop Tauri IPC (`commands_studio.rs`, `commands_videogen.rs`, registry) | Thin command forwarding to daemon. | **Trim with UI** | Retain only commands used by kept surfaces; delete wrappers for pruned panels. |

### 1.2 Prune / demote inventory (manual editor and calendar app)

| Prune candidate | Evidence / size | Disposition |
| --- | --- | --- |
| Desktop Video studio timeline, caption/B-roll lanes, reframe/silence/preset controllers, decoder/player transport, job queue panel | `clients/desktop/web/src/shell/views/creator-video.js` (230), `creator-video-model.js` (58), `creator-actions.js` (60), `creator-stage.js` (146), `creator-videogen-drawer.js` (124), `creator-videogen-model.js` (134); shell `creator-video-controller.js` (361), `creator-videogen-controller.js` (207), `creator-video-bind.js` (146), `creator-stage-controller.js` (124), `creator-presets.js` (56), `creator-silence.js` (38), `creator-reframe.js` (16), `creator-project.js` (14), `creator-jobs.js` (13), `creator-notice.js` (14); 4 CSS files (~1,105). | **Demote to lazy secondary depth view.** Remove from primary sidebar nav and warm-start path; front door is the inline Result Card (480p draft + 3 plain sentences + checks + Looks good / Change / Stop). Keep existing lazy-loaded local player, safe-zone overlay, trim/silence/reframe tweaks, QC evidence, and NLE/Export Bundle actions behind an explicit `"Open in Studio"` link, with UI scope frozen (no new manual NLE chrome). Still prune the VideoGen drawer (`creator-videogen-*`). |
| Desktop Content calendar, queue table, post inspector, plan/platform/settings forms, creator OAuth/app forms | `views/studio.js` (177), `studio-inspector.js` (166), `studio-rail.js` (53), `studio-model.js` (115), `studio-fields.js` (86), `studio-preflight.js` (43), `studio-settings-view.js` (261), `studio-settings-model.js` (230); shell `studio-bindings.js` (309), `studio-item-actions.js` (47), `studio-notice.js` (16), `studio-settings-drawer.js` (189), `screens-studio.js` (76); `settings-creator-{bind,modals,model,oauth}.js` (565), `views/settings-creator*.js` (329); 6 CSS files (~1,060). | **Demote to lazy secondary depth view (simplify forms).** Remove from primary sidebar nav; planning starts in chat/Skills. Keep existing lazy-loaded week/queue overview and Post Inspector behind a contextual `"View plan & schedule"` link from Planner chat cards and Routines for visual scanning/copy tweaks, with UI scope frozen. Collapse Settings > Creator forms into one minimal Connections & MCP panel. |
| Desktop creator/studio tests | 23 test files in `clients/desktop/web/tests/` for the demoted/pruned surfaces (~2,364 LOC). Keep `ready-made.test.js` and tests for retained lazy depth views (plus `lazy-bundles.test.js` guaranteeing depth views never enter the warm-start graph); delete tests for pruned VideoGen drawer and removed settings forms; add result-card and bridge tests. | **Keep for retained depth views; prune VideoGen & removed-form tests**, keep backend coverage. |
| TUI Creator Studio three-tab calendar/queue manager + filter/approve/export keys | `clients/tui/src/work/creator.rs` (296), `worker/creator.rs` (284), `app/creator.rs` (243), `ui/creator_rows.rs` (320), `ui/creator.rs` (221), `api_creator.rs` (116), `work/creator_actions.rs` (137), `input/creator.rs` (93); 3 tests (658 LOC); `/render /queue /workflow` commands. | **Demote out of primary tabs.** Front-door TUI surface is chat + waiting/result panel; keep existing `/studio` detail view reachable only via explicit slash command (`/studio detail`), with zero idle polling. |
| Duplicated generative-video Rust wrappers in core | `daemon/src/studio/videogen/` 12 files / ~3,304 LOC (`xai.rs`, `meta_muse.rs`, `local.rs`, poll runner, guard, types, HTTP utils) plus `channel/studio_videogen.rs` and Tauri `commands_videogen.rs`. | **Prune from core.** Either remove or move behind an optional plugin/MCP adapter. If retained, first replace the simulated Pay gate with real `PolicyGate` parking (§0 finding 3). |
| Broad social-publisher wrapper surface | `daemon/src/studio/publisher/` 16 files / ~2,816 LOC; direct YouTube/Instagram/TikTok adapters are security-sensitive and already tested. | **Keep the three direct adapters as a thin baseline, freeze new wrappers.** Optional networks belong in Skills/MCP presets, not more Rust adapters. Revisit moving all three if MCP presets mature. |
| Flat agent tool catalog (28 media + 31 studio = 59 tools) | `daemon/src/media/tools/catalog*.rs`; `daemon/src/studio/tools/catalog/groups_a..c.rs`. Small local models degrade with large tool lists. | **Simplify model-facing surface.** Offer composite jobs/tools to agents (`creator_status`, `creator_cancel`, `creator_draft`, `creator_qc`, `creator_repurpose`, `creator_plan_draft`, `creator_export`, `creator_preflight`); keep low-level typed tools behind depth/admin only. |
| Legacy UI-coupled smoke/scripts/docs | `scripts/creator_phase2_smoke.py`, `creator_phase3_ui_smoke.mjs`, `creator_phase3_tui_smoke.py`, `creator_upgrade_b_smoke.py`, UI sections of `CREATOR_STUDIO_ADR.md`. | **Retire or redirect** to daemon/API tests; do not spend future slices keeping manual UI green. |

**Not to prune:** the deterministic media/publishing backend, policy/secrets, scheduler, store, provider router, voice host, ready-made assistants, or shipped Skills. Those are the substrate the autonomous system needs.

### 1.3 Verified security and architecture blockers (fix before Phase 1 autonomy)

| Finding | Verified evidence | Required fix / ADR rule |
| --- | --- | --- |
| No agent tool bridge | `daemon/src/supervisor/acp.rs:92` sends empty client capabilities; `supervisor/runtime/child.rs` spawns ZeroClaw with only a provider config; `mcp::offered_tools` is called only by CLI (`cli/mcp.rs:61`), and `skills::layer_for_bot` is used by the native provider router (`provider/execute/mod.rs:194-197`), not ACP runs. Documented in `docs/creator-chat-first.md` §13.2 and `CREATOR_STUDIO_ADR.md` §13.2. | Build an in-process tool bridge or per-run scoped loopback tool bridge behind `PolicyGate`. Never give the agent child the daemon bearer token. Scope by bot, skill and run. |
| Approval actions are declared to the model | `studio_item_approve` (`studio/tools.rs:66`), `studio_item_publish` (`:72`), `studio_item_schedule`, `studio_item_submit`; `edit_plan_approve` in `ready_made/skills/creator-edit-video/SKILL.md:4`. | Approval/publish/schedule/submit/approve tools are denied to agents at the bridge. Remove them from shipped `allowed-tools`. Keep approval as UI click, key or signed phone path. |
| Publish gate is local ledger only, not C2 Send | `studio/publish.rs:68,191-211`; `auto_publish_matches` `:213`; scheduler dispatch `studio/scheduler.rs`. | Every external publish (including `inbox` upload) must park/allow through `PolicyGate` as `ActionClass::Send`; `auto_publish` cannot bypass C2. Default autonomy asks before publish. |
| Paid video generation writes an approval record but does not await one | `videogen/service/exec.rs:68-74` submits before `record_videogen_spend`; `guard.rs:183-263` only appends `approval.requested`/budget tick. | Remove from core or reorder: estimate → `ActionClass::Pay` policy/approval → submit → record ledger. Never trust an approval-shaped unmapped record as permission. |
| Config/reference hardcoding of an old model id | `provider/directory.rs:82`, `provider/zeroclaw.rs:8`, `cli/serve.rs:42` default to `deepseek/deepseek-v4.1-flash-1017`; tests and fixtures also use `1017` or unversioned names. | Canonical alias + configurable provider model mapping (§2). Move default to `1214` only through approved provider/router changes, not hand-edited provider records. |
| Manual Create/Approve/Publish transitions in UI/TUI | Desktop `studio-bindings.js` / `studio-item-actions.js`; TUI `worker/creator.rs:110-175` calls preflight→schedule→approve→submit directly. | Replace with one decision card backed by a daemon job/approval; the client never drives multi-step state mutation itself. |

---

## 2. Multi-model capability & routing specification

### 2.1 Current baseline and gaps

| Area | What is verified now | Gap for the autonomous creator |
| --- | --- | --- |
| Capability contract | C4 `v1.2.0` (`contracts/c4-provider-capability.json`) declares provider kind, live metadata/prices, parameters, modalities, tool formats, execution modes, Responses API, routing, fallbacks, variants, ZDR, bot keys. | No canonical model alias, no effort dialect/map, no explicit parallel-tool capability, no input-content block set, no off-peak metadata. |
| Provider kinds | `ProviderKind` = Anthropic, OpenAI, OpenRouter, Ollama, LM Studio, Local, Other (`provider/types.rs`). Directory has OpenRouter, Anthropic, OpenAI, Google, xAI, Mistral, DeepSeek (kind `Other`), Groq, Together, Fireworks, Cerebras, Moonshot, OpenCode Go, Command Code (`provider/directory.rs`). | No OrcaRouter entry. Direct DeepSeek is `Other`; Claude native route works, but ACP proxy rejects Anthropic and only forwards OpenAI chat-completions (`provider/execute/proxy/mod.rs:201`). |
| Model routing | C4 tiers (`frontier/balanced/cheap/local`), difficulty rules, fallback chains, variants (`:floor`, `:nitro`, `:exacto`, `:free`), ZDR, max price, caps. | No task-class profiles such as frame QC/execution vs high-stakes planning; no requirement propagation for image QC or persistent work. |
| DeepSeek-V4.1-Flash | `provider/deepseek/mod.rs` hardens DeepSeek routes: per-turn effort strings `low/medium/high`, output headroom, 300k compaction cap, 4-bit quantization exclusion; `tools.rs` repairs parallel tool results and parses reasoning/usage; silent-completion retries exist. | Defaults still point at `1017`; no aliases `deepseek-flash` / `deepseek-v4.1-flash-1214`; effort is a string not DeepSeek's `1–100` integer scale; explicit caller effort is overwritten by turn-class heuristic; no direct/Orca routing policy; no vision content blocks. |
| Vision / content blocks | C4 can declare `modalities: ["text","image"]` and `supported_parameters: ["vision"]`; local metadata detects vision (`metadata/local.rs`); proxy `upstream_body` clones the client JSON, so raw arrays can pass through if already in the agent request. | `RunRequest` is string-only (`provider/routing.rs:41-57`); `prompt::assemble` joins strings (`provider/prompt.rs:38`); `request_body.rs:139` writes `content: string`; `request.rs:312` extracts only text; proxy request parser `proxy/answer.rs:81` flattens content to text. `provider/context/layer_one.rs:209-224` and `:267-277` stringify/cap tool content, destroying image blocks when history is compacted. MCP client keeps only `type == "text"` (`mcp/protocol.rs:177-184`). QC returns paths only (`media/src/qc/evidence.rs`). No request sets `needs.modality = image` for frame QC. |
| Parallel tool calls | `parse_tool_calls` handles arrays (`deepseek/tools.rs:30`); SSE fragments reassembled by index; `complete_tool_results` (`:175`) synthesises missing results with matching IDs to prevent HTTP 400. | No capability flag or endpoint policy; no graceful serialization/fallback when an endpoint rejects or serializes parallel calls; native direct path returns only answer content (no agent tool loop); bridge concurrency/approval semantics unspecified. |
| Responses API / Persistent | C4 v1.2 Responses capability; Persistent mode loop for hosted OpenAI API-key records with verification checks, step/spend/deadline guards. | Not available for direct DeepSeek/Orca; Responses request builder is text-only (`responses/request.rs` writes string input); no image blocks or parallel-tool capability on this path. |
| Off-peak scheduling | 1 s scheduler tick and Studio due processing; no peak/off-peak concept (`rg off_peak` returns none). | Add configurable off-peak windows for batch work; never delay interactive turns or user-scheduled publishes. |
| C1 run creation | `POST /v1/runs` accepts prompt string, bot_id, private, persistent, verification (`channel/create.rs`). Only one active run at a time (`channel/run.rs:40`); scheduler skips when any run active (`scheduler/runner.rs:250`). | Cannot carry attachments/image blocks, `autonomy_level`, `task_class`, model effort override or creator job metadata; background creator work cannot run while chat is active. |

### 2.2 Canonical model identity and provider adapters

Introduce a provider-neutral canonical id resolved by the router before selection, while preserving the actual requested/served ids in the routing record:

| Canonical id | Accepted aliases | OpenRouter id | Direct DeepSeek id | OrcaRouter | Notes |
| --- | --- | --- | --- | --- | --- |
| `deepseek-v4.1-flash` | `deepseek-flash`, `deepseek-v4.1-flash-1214`, `deepseek/deepseek-v4.1-flash-1214` | `deepseek/deepseek-v4.1-flash-1214` | `deepseek-v4.1-flash-1214` on `https://api.deepseek.com/v1` | Map per router's live models list | Default model for frame QC and fast execution loops when its endpoint advertises vision; otherwise visible fallback. |
| Claude family (e.g. `claude-sonnet-4-5`) | Provider aliases as declared | `anthropic/claude-...` | n/a | as declared | Direct Anthropic Messages route, thinking budgets, vision. ACP proxy translation required for agent runs. |
| OpenAI Responses models (e.g. `gpt-5.1`) | Provider ids | OpenRouter equivalent if listed | n/a | as declared | Persistent mode, `reasoning.effort`, Responses `input_image` blocks. |
| Gemini / other OpenAI-compatible | Provider ids | as listed | n/a | n/a | Directory id `google`; vision if declared; keep as fallback provider. |
| Local (Ollama/LM Studio) | local model ids | n/a | n/a | n/a | Pinned zero-cost metadata; private/offline lane; vision only if detected. |

Rules:

- `is_deepseek_route` must resolve canonical id/provider id; keep substring tolerance as a compatibility shim only inside the DeepSeek adapter, not as general routing logic.
- Add **OrcaRouter** to the provider directory as an OpenAI-compatible hosted provider with live `/models` and a declared rate-sheet source. Do not guess its model ids; use live metadata plus the alias table, and fail closed with `model_not_declared` when an id is absent.
- Update `directory.rs`, `zeroclaw.rs`, `serve.rs` defaults from `...-1017` to canonical/1214 in a later approved slice, with fixtures/tests updated together. Never hand-edit provider JSON files.
- C4 v1.3 additive fields (hosted metadata rules still apply): `Model.canonical_id` (optional), `Model.aliases` (array), `Model.reasoning_effort` capability object, `Model.parallel_tool_calls` (`supported|serialized|unknown`), `Model.content_inputs` (e.g. `["text","image"]`). Effective values come from live metadata and provider adapter probes; never hand-enter hosted context/prices to satisfy validation.

### 2.3 Reasoning effort normalization

Hutch should expose one canonical effort vocabulary and translate per adapter. Caller-specified effort always wins; the existing per-turn-class heuristic becomes a **default only when the request has no explicit effort**.

Canonical input: `none | minimal | low | medium | high | max | integer 1..=100` (integer only accepted where the target adapter supports a numeric scale). Out-of-range, unknown, or non-finite values fail with `invalid_reasoning_effort` before spend.

| Canonical | DeepSeek-V4.1-Flash (`1–100`) | OpenAI Chat `reasoning_effort` | Responses `reasoning.effort` | OpenRouter `reasoning.effort` | Anthropic `thinking` |
| --- | --- | --- | --- | --- | --- |
| `none` | omit field | omit | omit | omit | omit |
| `minimal` | `1` | `low` | `low` | `low` | `budget_tokens: 1024` |
| `low` | `25` | `low` | `low` | `low` | `budget_tokens: 2048` |
| `medium` | `50` | `medium` | `medium` | `medium` | `budget_tokens: 4096` |
| `high` | `75` | `high` | `high` | `high` | `budget_tokens: 8192` |
| `max` | `100` | `high` | `high` | `high` | `budget_tokens: 16000` |
| `integer n` | pass through `n` (1–100) | reject | reject | dialect-dependent | map by nearest canonical level, never exceed budget |

DeepSeek wire dialect: direct DeepSeek and OrcaRouter emit `reasoning_effort: <int 1..=100>` (or whatever live endpoint probe proves; the adapter owns the key shape). DeepSeek turn-class defaults: `routine → low (25)`, `standard → medium (50)`, `judged → high (75)`. Keep the existing reasoning-headroom behavior (`deepseek::output_ceiling`) by canonical level (`low 512`, `medium 1024`, `high/max 2048` tokens) and clamp to model max; reject if the final budget cannot accommodate the requested Anthropic thinking budget plus output margin.

Adapter gaps to fix: current `chat_body`/`openrouter_body` (`request_body.rs:46-50,79-83`) always send `reasoning: { effort: "<string>" }`; Anthropic body ignores effort entirely; `proxy/answer.rs:143-150` rewrites `reasoning.effort` as a string; Responses path uses string effort. Move to a per-provider `EffortDialect` enum with request-capture tests per provider.

### 2.4 Native vision and image content blocks

To let a multimodal model visually QC its own edits, image data must survive from media/MCP tools into the next model request.

**Content block contract (C1/C3 extension, additive):**

```json
{
  "role": "tool",
  "tool_call_id": "media-qc-1",
  "content": [
    { "type": "text", "text": "delivery_check: 2 blocking findings; contact sheets attached." },
    { "type": "image", "artifact_id": "sha256:…", "mime": "image/png",
      "width": 960, "height": 540, "alt": "contact sheet at 12.4s" }
  ]
}
```

- **Artifact store:** `<app-data>/media/artifacts/<sha256>.<ext>` plus JSON metadata (width/height/mime/sha256/origin). Tools that produce frames/contact sheets return artifacts (`media_thumbnail`, `delivery_check`, `media_verify`) in addition to workspace paths. Raw bytes never enter C3 transcript records; private runs keep temp artifacts in memory/temp and delete them after the run.
- **Limits:** MIME allowlist PNG/JPEG/WebP only (no SVG/HTML); reject decompression bombs by dimension cap (e.g. max 8192 px/side), per-image max 8 MiB, max 4 images per model turn and 16 MiB total unless a provider declares lower limits; strip EXIF; hash/dedupe; GC by retention. Remote URLs are fetched only from allowlisted origins or already-local artifacts (prevent SSRF); base64 payloads are size-checked before decode.
- **MCP tool results:** `McpCallResult` gains structured content/blocks. MCP `image` content (`data`+`mimeType`), `resource` blobs, and text-resource references are normalized to artifacts; unknown/unsupported types are reported explicitly (never silently dropped). Audio can be stored as artifact but only sent to models declaring `audio`.
- **Provider adapters:**
  - OpenAI Chat: `content: [{type:"text"}, {type:"image_url", image_url:{url:"data:<mime>;base64,..."}}]`.
  - OpenAI Responses / Persistent: `input_image` content item or `image_url` data URI per declared API shape.
  - Anthropic Messages: `{type:"image", source:{type:"base64", media_type, data}}` (keep text blocks alongside).
  - OpenRouter / DeepSeek / OrcaRouter / Gemini OpenAI-compatible: OpenAI `image_url` blocks only when the selected model declares `image` + `vision`; otherwise route to a declared vision fallback and record it.
  - Ollama/LM Studio: use the adapter that provider actually accepts (e.g. OpenAI-compatible image blocks or Ollama `images` field); never send images to a local model that did not declare vision.
- **Capability routing:** set `CapabilityNeeds.modality = Some("image")` for frame QC, `delivery_check` follow-up, thumbnail review and any turn whose content includes an image block. Selection must reject non-vision endpoints before spend. If DeepSeek-V4.1-Flash at a given endpoint lacks vision, route visibly to Claude/Gemini/Responses vision or return `vision_not_supported`; never strip the image and pretend QC happened.
- **History/compaction rules:** update `provider/context/layer_one.rs` so recent tool image blocks are preserved; older tool results become a text marker plus `artifact_id` (re-openable on demand), not `set_content` stringification. Condensation must preserve artifact ids/hashes and must not claim visual inspection. The ACP proxy's `upstream_body` clone continues to pass arrays through; only text fields get rewritten.
- **Media/QC acceptance:** `delivery_check` must attach its contact sheets to the tool result (bounded to 12 evidence windows), and the model's next request must contain those image blocks (request-capture test with a direct DeepSeek and an OpenRouter/Claude fallback).

### 2.5 Parallel tool-call handling and graceful fallback

Current good behavior to keep: multi-call parsing, SSE index assembly, id-matched results, and synthetic denied/failed results for unanswered calls (`deepseek/tools.rs:175`). Add:

1. **Capability declaration:** `parallel_tool_calls: supported | serialized | unknown` and `max_parallel_tool_calls` (default 1 when unknown/serialized; e.g. 8 for supported). Record in C4 effective capability and routing decision.
2. **Request/retry policy:** send `parallel_tool_calls: true` only for supported endpoints. If a provider returns a 400/422 specifically rejecting parallel tool calls (or omits/drops calls in a way detectable from `finish_reason`/tool_call count), record a visible `routing.fallback`/`tool.parallel_degraded` event, retry once with `parallel_tool_calls: false` (endpoint-level serial mode), then fall over to another declared endpoint if still failing. Never loop blindly.
3. **Execution semantics in the bridge:** dispatch read-only tools in a batch with bounded concurrency (configurable, default 2); serialize side-effect classes (`Send`, `Pay`, `Delete`, `Write`, `Execute`) in call order. If two calls need approvals, park each independently; an approval denial resolves that call with a synthetic result and does not deadlock the batch. Always emit one result per tool call id, including cancellation/timeout/denied paths.
4. **Batch limits:** reject or split batches larger than the model's declared limit; preserve ordering in the transcript; never drop extra calls. Add tests for missing ids, duplicate ids, >max batch, partial approval, provider serialization rejection, and cancellation mid-batch.

### 2.6 Task-class routing and multi-model profiles

Extend `RunRequest`/bot config with a task profile (or derive from creator job stage) so routing is based on requirements, not a single global model:

| Task class | Requirements | Primary | Visible fallbacks | Notes |
| --- | --- | --- | --- | --- |
| `frame_qc` / `vision_qc` | image input + vision, tools, optional structured outputs | `deepseek-v4.1-flash` (vision endpoints) | Gemini vision → Claude vision → OpenAI Responses vision | Low/medium effort; batch/off-peak eligible; attach contact sheets/artifacts. |
| `agent_execute` | tools, streaming | `deepseek-v4.1-flash` | Claude Haiku/Sonnet, OpenAI small, local if capable | Medium/high effort; fast execution loop; no paid tools without gate. |
| `high_stakes_plan` | tools, structured outputs, long context, reasoning | Frontier Claude/OpenAI Responses/DeepSeek high effort | configured frontier fallback | Used for initial creative/strategy plan, not every fix loop. |
| `persistent_verify` | Responses API `persistent`, tools, streaming | OpenAI Responses models with verified capability | none unless another Responses-capable model is verified | Reuse existing Persistent loop; extend with image inputs and parallel capability. |
| `private_local` | local tier only, no cloud | Ollama / LM Studio | none | Private runs never carry memory layer or cloud artifacts; images stay local. |
| `batch_background` | no latency SLA, off-peak eligible | cheap/balanced Flash or local | frontier only if explicitly allowed | Draft prep, bulk repurposing, batch QC. |

Routing order: explicit pinned model (if compatible) → capability filter (modality/image, tools, structured outputs, context, streaming, persistent) → task profile/tier/cost/policy caps/ZDR → provider order/ignore/variant → visible fallback chain. Every routing decision records canonical model, requested model/key, served model, endpoint, effort value/dialect, image count, and parallel mode. No silent feature drop.

### 2.7 Off-peak scheduler awareness

Add provider/router scheduling policy, not hardcoded vendor claims:

```json
"off_peak": {
  "enabled": true,
  "timezone": "UTC",
  "windows": [{"days": ["mon","tue","wed","thu","fri"], "start": "22:00", "end": "06:00"}],
  "applies_to": ["batch_background", "frame_qc_batch"],
  "max_defer_seconds": 28800
}
```

- Only `batch_background` / explicitly batch-eligible work may defer; interactive runs never wait for a window. User-scheduled publishing and retry deadlines are not delayed by model off-peak policy.
- Reuse the existing 1 s `Routines` tick and `studio.next_wake_delay` to wake at the next window; record `deferred_off_peak` with window/reason in the job record; if the next window exceeds `max_defer_seconds`, run immediately and record `off_peak_skipped`.
- Timezone/DST tests are required; never mark a job stuck because a window boundary is ambiguous.

### 2.8 Edge cases and acceptance checks for the model layer

- No vision-capable route → fail with `vision_not_supported` before provider spend; do not silently send text-only.
- Oversized/decompression-bomb/unsupported MIME image → reject with `image_too_large`/`image_unsupported`; local temp cleaned.
- DeepSeek effort `0`, `101`, float, NaN, string `"extreme"`, or unsupported integer on a non-numeric adapter → `invalid_reasoning_effort`; Anthropic budget ≥ max_tokens → reject or lower to safe canonical level, never exceed model max.
- Provider endpoint rejects parallel calls → one serialized retry, then visible fallback; missing tool results repaired with matching IDs; no infinite retry.
- ACP proxy Anthropic route → either implement Messages translation in the proxy or fail closed with a clear route error; never silently convert Claude to OpenAI shape.
- Private run with images → artifacts in memory/temp only, no transcript bytes, no cloud fallback.

---

## 3. Hutch Skills runtime specification

### 3.1 Current state and what is missing

Verified existing pieces:

- `SKILL.md` loader/frontmatter parser: `daemon/src/skills/loader.rs`, `parse.rs:31`; scripts discovered under `scripts/` or declared in `skill.json` (`skills/parse.rs`); digest covers all files; symlinks rejected (`loader.rs:68`); script tools `skill.<id>.<script>` run via `ToolHost` and policy (`skills/runner.rs`).
- First-use gate: `skills/gate.rs`; full content view before acceptance; digest change re-arms gate; proposals/applied edits also gated (`proposals/apply_skill.rs`, `skills/draft.rs`).
- Bot binding: `skill.<id>` / `skill.<id>.<script>` in bot `tools`; layer injection via `skills/layer.rs:33`.
- Caps exist only in draft validation (`skills/draft.rs:7-10`: 64 files, 512 KiB/file, 1 MiB total, 200-char paths), not enforced by `load_skill` on arbitrary installed folders.

Gaps for true progressive disclosure:

1. `load_skill` reads **every file** into memory (`loader.rs:32-66`); `layer_for_bot` injects **full `SKILL.md` instructions for every available skill** into the stable prompt prefix (`layer.rs:33-47`). This is eager, not progressive.
2. No catalog-first metadata flow, no on-demand `references/` or `assets/` reads, no per-run load budget, no triggers/`when_to_use`.
3. Skills are not reachable from ZeroClaw ACP runs (same bridge gap as §1.3); only the native provider prompt layer consumes them.
4. `hard_no` is implemented for media style/edit-plan/videogen but there is no single runtime rule that a skill cannot override; one shipped skill declares an approval tool in `allowed-tools`.

### 3.2 Portable folder and manifest contract

```
<app-data>/skills/<skill-id>/
  SKILL.md                 # frontmatter: name, description, allowed-tools, optional when_to_use/version
  skill.json               # optional: schema_version, web_search, scripts[]
  scripts/<name>.(py|sh|js|...) # explicitly policy-gated; never auto-run
  references/<topic>.md    # loaded only on demand (platform rules, QC protocol, style notes)
  assets/<file>            # templates/schemas; read-only on demand; never executed
```

- Enforce existing draft limits in the loader too (64 files, 512 KiB/file, 1 MiB total, path rules, no symlinks, `.git`/dotdot rejected). `SKILL.md` must be UTF-8 and cap catalog frontmatter contribution.
- Script declarations only from `skill.json` or `scripts/`; default class `Execute`; explicit Read/Write/Network classes allowed only with matching target handling; argv-only execution with no shell interpolation, workspace cwd, `HUTCH_SKILL_ID`/`DIR`/`WORKSPACE`, controlled env, timeout, bounded stdout/stderr and secret scrubbing. A script output is a tool result, not new instructions.
- Scripts are never exposed merely because they exist; bot tools and bridge allowlist must name `skill.<id>.<script>`.

### 3.3 Progressive discovery and loading lifecycle

| Step | Surface | What is loaded | Budget / rule |
| --- | --- | --- | --- |
| 1. Install/author | Ready-made or proposals (`proposals/*`, `ready_made/`) | Folder written only after validation/approval; digest computed. | No auto-allow; private runs cannot propose skills/memory. |
| 2. Catalog | `GET /v1/skills` (UI) and new agent tool `skill_catalog` | Compact entries only: id, name, description, `when_to_use`, digest, gate state, declared tool names/script names. | Stable prompt prefix carries at most e.g. 20 entries / 4 KiB, sorted, scoped to bot `skill.<id>` grants and passed gate. No instructions/references. |
| 3. Activate | New agent tool `skill_use {id}` | Verify digest + gate; return `SKILL.md` instructions as a volatile/tool result. | Max 1 skill body per turn; at most 3 active skill bodies per run (covers one workflow + QC + shared platform facts) and 32 KiB total instructions per run; cache by `(id, digest)`; changed digest re-verifies gate and refuses if stale. Read is recorded (`hutch:skills` unmapped; content-free summary, or in-memory only for private). |
| 4. Reference | `skill_read {id, path}` | One file under `references/` or `assets/` on demand. | Path traversal/symlink refused; path must be listed in catalog or resolved inside skill root; max 32 KiB/read, max 4 reads/turn, max 64 KiB/run, truncation explicit; text only (binary refused for prompt; hashes listed). |
| 5. Script | Tool call `skill.<id>.<script>` | No source injected; manifest description only. | Through `ToolHost` + `PolicyGate`; first-use gate checked; action class/target mapped; timeout/cap/scrub; refusal recorded; never auto-run on load. |
| 6. Gate review | `GET /v1/skills/{id}`, `POST /v1/skills/{id}/gate` (existing) | Full contents shown to the person once per digest. | User accepts digest; no voice/agent auto-accept; changed file invalidates until re-reviewed. |

The catalog must be inspectable and portable: no hidden daemon code executes on catalog load. Skill instructions never grant tools; `allowed-tools` is documentation for the UI/bridge, while actual authority remains bot tool list + policy.

### 3.4 Memory and `hard_no` rules

- **Memory files (existing):** `memory/about-you.md` and `memory/bots/<bot>.md`, optional `shared_with`; loaded by `bots::memory`; writes require proposals/approval, private runs never write memory. Keep file paths fixed; no secrets in memory.
- **Creator style memory (existing, keep single source):** `<app-data>/studio/style-profiles/*.json` with workspace override `.hutch/creator-style.json`; merge preserves user `hard_no` (`media/style/mod.rs:126-152`). Confirm-once hash/time; no silent skill-level override.
- **`hard_no` schema:** `{id, rule, scope, severity: "block"|"warn"}`. Deterministic Rust evaluation, not prompt text. Current rules include `no_all_caps_captions` (captions), `no_stock_whoosh_sfx` (audio), `no_broll_over_talking_head_hook` (timeline), `no_ai_generated_faces` (videogen; `videogen/guard.rs:55`), `no_fast_zoom_cuts` (reframe), `no_publish_without_nle_polish` (publish). Enforce at timeline ops (`media/validate.rs` / `media/style/hard_no.rs`), `edit_plan_create/revise` audit, `cut_and_render` approval, and any optional videogen submit. A skill instructs the agent to check and report the audit; it cannot mark a block as warn or disable a rule. Changes to `hard_no` go through the memory/style proposal/confirm path.

### 3.5 Creator skill pack (portable, inspectable)

Replace/alias the current four shipped skills with a clear pack; keep `ready_made` Studio and Planner templates as installers of `skill.<id>` only:

| Workflow | Skill folder (proposed id) | Trigger / purpose | Model-facing tools (no approve/publish tools) | On-demand references | Hard gate |
| --- | --- | --- | --- | --- | --- |
| Autonomous Video Editor | `creator-autonomous-edit` (from `creator-edit-video`) | Raw clip + script/request → planned cut → 480p draft → QC loop → result card | `creator_preflight`, `creator_draft`, `creator_qc`, `creator_export`, `video_tool_preflight`, `media_probe` composite(s) | `references/edit-playbook.md`, `references/platform-specs.md` | Plan-before-cut gate per autonomy level; hard_no audit; no publish tools. |
| YouTube / IG / TikTok Repurposer | `creator-repurpose` | Long video/audio → hook windows → vertical cuts → variants | `creator_repurpose`, `creator_draft`, `creator_qc`, `studio_platforms` (read facts) | `references/repurpose-patterns.md`, platform limits loaded from daemon | Platform validation; hard_no; no manual calendar. |
| Visual Delivery QC | `creator-visual-qc` (from `creator-qc-and-fix`) | Draft QC with contact sheets/audio evidence, bounded fix loop | `delivery_check`, `delivery_check_resolve` only when person confirms, `creator_draft`, `creator_qc` | `references/qc-protocol.md`, `references/evidence-format.md` | Max 2 fix rounds; report remaining findings; never self-dismiss findings. |
| Social Publisher | `creator-social-publish` | Prepare publish-ready metadata/drafts; request user approval to publish/schedule | `creator_export`, `studio_platforms`, `studio_account_list` (read-only) — never `studio_item_publish/approve/schedule/submit` | `references/publishing-checklist.md` (accounts, platform quirks, synthetic disclosure) | External publish/schedule/upload only via user click/key/phone + C2 Send gate. |
| Content Planner | `creator-content-plan` (existing) | Draft week/month plan as chat result/skill output | `studio_plan_create`, `studio_item_add/update/validate/draft`, `studio_variants_derive` | `references/planning-cadence.md` | Every post left as draft; no automatic schedule/submit/approve. |
| Shared platform facts | `creator-platform-specs` (existing) | Read-only limits/safe zones from daemon | `studio_platforms` | none | Never rely on model memory for limits. |

`ready_made` templates should keep installing only `skill.<id>` entries and never auto-allow. Add a test asserting every declared tool exists in the daemon catalog **and** that approval/publish/schedule/submit names are absent from shipped skills and from the agent bridge.

### 3.6 Edge cases and acceptance checks for Skills

- Huge/oversized/malformed skill folder → loader rejects same way as draft caps; never loads partial content.
- Changed file after gate pass → digest mismatch → refuse use/script until re-gated; stale cache never serves old instructions.
- Path traversal, symlink swap, `.git`, NUL/backslash/absolute path, reference to binary asset → explicit refusal event; no file written.
- Script timeout/cancel/non-zero exit/huge stdout/secret in stdout → bounded failure, scrubbed output, receipt/refusal recorded.
- Private run invoking skills → keep the same gate check; skill instructions/script results stay in memory only; no skill/memory proposals.
- Agent calls `skill_use` without gate → refused with same reason code as CLI; tool bridge never bypasses gate.
- Load budgets exceeded → explicit `skill_budget_exceeded`, suggest narrower reference, never truncate silently or drop a needed workflow step.

---

## 4. Curated GitHub MCP servers

Research snapshot: GitHub REST API queried 2026-12-24 UTC. Stars/last-push drift; verify pinned release/tag and license text before adopting. Selection bias: permissive licenses (MIT/Apache-2.0/BSD/ISC), recent pushes, no Docker/Postgres/Redis monoliths required for local defaults, stdio or loopback HTTP/SSE, and bounded tool surfaces that fit small local models.

### 4.1 Video, audio, probing, transcription, motion

| Repository | Stats / license / last push | Transport & runtime footprint | Role / lazy-start strategy | Verdict |
| --- | --- | --- | --- | --- |
| [kajisho5/ffmpeg-skill](https://github.com/kajisho5/ffmpeg-skill) | 18,674★ · MIT · 2026-12-24 | **stdio** MCP via `npx ffmpeg-skill`; Node 16+ launcher + Python standard library + system FFmpeg; 41 tools total, 12 core advertised by default (`FFMPEG_SKILL_MCP_FULL=1` for all). | Optional external FFmpeg fallback/reference. Lazy-start on explicit skill demand; pin version; never let its `setup` command run package managers from Hutch. Cache tool list; idle-kill after 120 s. | **Best active general FFmpeg MCP**, but overlaps `hutch-media`. Use as opt-in preset/allowlist only (core 12); do not make it primary engine. |
| [KyaniteLabs/kinocut](https://github.com/KyaniteLabs/kinocut) | 330★ · Apache-2.0 · 2026-12-24 | **stdio** via `uvx --from kinocut==2.4.0 kino --mcp`; Python 3.11+ + FFmpeg; **210 MCP tools**/179 CLI commands. | Guardrailed typed edits, but too wide for local-model context. Lazy-start only if a user explicitly enables a curated allowlist (≤10 tools); pin release. | **Optional power tool, not default.** Tool count/context cost makes it unsuitable as a default agent surface. |
| [MakeMyClip/editor](https://github.com/MakeMyClip/editor) | 137★ · MIT · 2026-12-24 | **stdio** via `npx -y @makemyclip/editor mcp` or CLI; Node 24+ + FFmpeg + optional whisper.cpp model; 19 FFmpeg tools + timeline ops. | Transcript/silence/retake editing without a Rust wrapper. Lazy-start with `MAKEMYCLIP_WORKSPACE`; allowlist timeline/check/transcribe only; optional whisper model path from key/secret config. | **Optional transcript-editing preset.** Stronger than generic FFmpeg MCP if user wants transcript-based cuts; still duplicates core media. |
| [guimatheus92/mcp-video-analyzer](https://github.com/guimatheus92/mcp-video-analyzer) | 156★ · MIT · 2026-12-24 | **stdio** via `npx mcp-video-analyzer@latest`; Node 22.12+; bundled ffmpeg-static; yt-dlp optional for platform URLs; Chrome optional. | URL ingestion → transcripts/keyframes/OCR/metadata; return keyframes as image blocks (requires §2.4). Lazy-start on URL/video analysis requests; disable URL fetching until origin allowlist is set. | **Recommended optional ingestion preset** (network/tool class allowlist; not for offline-only profile). |
| [zhouxiaoka/autoclip](https://github.com/zhouxiaoka/autoclip) | 24,996★ · MIT · 2026-12-24 | **stdio** via `uvx autoclip-mcp` (also desktop app/Docker); Python 3.10+ + FFmpeg + optional local Whisper/Ollama/LM Studio. | Full clipping pipeline alternative; heavier footprint and its own model assumptions. Lazy-start only if user explicitly wants AutoClip; sandbox downloads/workspace; cap output. | **Defer/optional heavy preset.** Not default; violates “single lightweight tool” preference when core media already covers cuts. |
| [ChatCut-Inc/agent-plugin](https://github.com/ChatCut-Inc/agent-plugin) | 1,225★ · Apache-2.0 · 2026-12-24 | **Remote Streamable HTTP** `https://api.chatcut.io/api/external-mcp/mcp` with OAuth, plus ChatCut Desktop local MCP; desktop installer needed for full local editing. | Hosted/desktop video editor connector. Lazy-start remote only if user explicitly connects account; never send workspace paths/keys automatically; OAuth token in keychain. | **Not local-first; prune/do not bundle.** Good UX reference only for hosted creative tools. |
| [DojoCodingLabs/remotion-superpowers](https://github.com/DojoCodingLabs/remotion-superpowers) | 229★ · MIT · 2026-12-24 | `npx skills add` + 3 stdio MCP servers; Node 22.18+; third-party keys (Replicate/TwelveLabs/Pexels, etc.). | Optional title-card/motion-graphics workflow. Requires Remotion runtime, whose own licensing is not OSI-permissive for all company sizes (verify before bundling); keep authoring in user workspace, not core. | **Optional motion preset only**, license/runtime caveat; not core. |
| [misbahsy/video-audio-mcp](https://github.com/misbahsy/video-audio-mcp) | 92★ · MIT · last push 2025-05-24 | Python stdio/source; FFmpeg. | Stale >18 months; no recent maintenance evidence. | **Reject** (stale). |

### 4.2 YouTube, Instagram, TikTok publishing / analytics / drafting

| Repository | Stats / license / last push | Transport & runtime footprint | Role / lazy-start strategy | Verdict |
| --- | --- | --- | --- | --- |
| [eat-pray-ai/yutu](https://github.com/eat-pray-ai/yutu) | 766★ · Apache-2.0 · 2026-12-23 | **stdio** MCP + Go single binary CLI; Google OAuth via GCP project; YouTube Data/Analytics/Reporting APIs. | Primary optional YouTube preset. Lazy-start; token stored outside Hutch repo (keychain/env via Hutch credential reference); allowlist upload/update/list/analytics tools; every upload/schedule class = `Send`; prefer `private`/draft defaults. | **Recommended YouTube MCP** (with direct Rust adapter still default). |
| [ZubeidHendricks/youtube-mcp-server](https://github.com/ZubeidHendricks/youtube-mcp-server) | 634★ · MIT · 2026-08-08 | **stdio** (Node/TS) + optional HTTP/Docker; YouTube API keys. | Secondary/older YouTube option; wider API-key scope and no OAuth per-channel flow for personal uploads. Lazy-start only as fallback; pin version; no Docker default. | **Runner-up only.** |
| [kimtaeyoon83/mcp-server-youtube-transcript](https://github.com/kimtaeyoon83/mcp-server-youtube-transcript) | 621★ · MIT · 2026-12-17 | **stdio** (Node/TS); transcript fetch only. | Optional read-only transcript tool when local Whisper is not desired; mark class `Network` read; no upload tools. | **Optional niche**; not needed if hutch-media whisper path is configured. |
| [jlbadano/ig-mcp](https://github.com/jlbadano/ig-mcp) | 223★ · MIT · 2026-12-22 | **stdio default**; optional **Streamable HTTP** loopback (`127.0.0.1:8000/mcp`, DNS-rebinding protected); npx Node wrapper → Python/uv; Instagram Graph API. | Primary optional Instagram Graph preset (read/publish/analytics/DM with Meta permissions). Lazy-start; default stdio, no public HTTP bind; access token via Hutch credential reference; every publish/comment/DM = `Send`. | **Recommended Instagram MCP option** (direct Rust adapter stays baseline). |
| [mcpware/instagram-mcp](https://github.com/mcpware/instagram-mcp) | 113★ · MIT · 2026-12-24 | **stdio**; Python 3.10+; 23 Graph API tools. | Secondary Instagram option; simple source-run setup. Lazy-start; allowlist same class/pricing review. | **Runner-up.** |
| [adelaidasofia/instagram-mcp](https://github.com/adelaidasofia/instagram-mcp) | 25★ · MIT · 2026-12-18 | **stdio**; Python 3.10+/FastMCP; multi-account Graph API, built-in secret scrubber. | Newer small project; good scrubber/ToS-safe design reference; not enough maturity for default. Lazy-start opt-in. | **Watch / optional.** |
| [davidmosiah/tiktok-agent-publisher](https://github.com/davidmosiah/tiktok-agent-publisher) | 5★ · MIT · 2026-12-24 | **stdio default**; optional **loopback Streamable HTTP** (`--http`); npm/npx TS; official TikTok Content Posting API; OAuth PKCE + dry-run safe. | Primary local-first TikTok candidate, but very small/new. Lazy-start; pin version; audit code before enabling; dry-run default; live publish requires `Send`; never auto-enable live mode. | **Evaluate for optional preset**; direct Rust TikTok adapter remains safer default until maturity. |
| [taisly/agent](https://github.com/taisly/agent) | 216★ · MIT · 2026-12-16 | **Remote Streamable HTTP** `https://app.taisly.com/mcp` + OAuth; local stdio CLI/server in same package; posts to TikTok/Reels/Shorts/X/FB. | Hosted SaaS connector; remote path requires public `videoUrl` (cannot read local files). Optional only if user explicitly accepts hosted service; OAuth in keychain; publish `Send`; do not cache media URLs/credentials. | **Optional hosted preset, not default** (local-first conflict). |
| [publora/skills](https://github.com/publora/skills) | 80★ · MIT · 2026-12-22 | Skills + **remote Streamable HTTP** `https://mcp.publora.com/mcp` OAuth (hosted Publora). | Hosted multi-network publishing skills; not a standalone local server. Only if user explicitly connects Publora; class every publish/schedule `Send`; skills are untrusted until reviewed. | **Optional hosted; do not bundle.** |
| [pipeboard-co/meta-ads-mcp](https://github.com/pipeboard-co/meta-ads-mcp) | 1,416★ · **NOASSERTION** · 2026-12-01 · **archived=true** | Remote HTTP/hosted Meta Ads MCP. | Archived and non-permissive/ambiguous license. | **Reject.** |

### 4.3 Generative B-roll, images, thumbnails

| Repository | Stats / license / last push | Transport & runtime footprint | Role / lazy-start strategy | Verdict |
| --- | --- | --- | --- | --- |
| [shinpr/mcp-image](https://github.com/shinpr/mcp-image) | 215★ · MIT · 2026-12-24 | **stdio** via `npx -y mcp-image`; Node 22+; API keys for Gemini (default), OpenAI, BytePlus Seedream. | Thumbnail/cover/image generation and editing; returns saved files as MCP resources → artifact blocks. Lazy-start with explicit `IMAGE_OUTPUT_DIR` inside workspace/artifact store; provider key via keychain/env; every paid call `Pay`; prompt-enhancement output logged cost-free. | **Recommended optional image preset.** |
| [MiniMax-AI/MiniMax-MCP](https://github.com/MiniMax-AI/MiniMax-MCP) | 1,622★ · MIT · 2026-11-10 | **stdio** and **SSE**; Python/`uvx minimax-mcp`; official MiniMax TTS/image/video APIs; API keys (region-matched). | Optional async video/B-roll or voice provider adapter; async submit/poll should be wrapped so MCP call returns job id, not held open. Lazy-start on demand; secrets via Hutch keychain; `Pay` gate + 480p ≤5s draft-first policy before final; provenance disclosure. | **Optional video/image provider preset** (paid). |
| [zhongweili/nanobanana-mcp-server](https://github.com/zhongweili/nanobanana-mcp-server) | 420★ · MIT · 2026-12-23 | **stdio**; Python; Gemini image generation/editing, 4K. | Single-provider alternative to mcp-image; useful fallback if user already has Gemini key. Lazy-start; `Pay` gate. | **Optional fallback.** |
| [artokun/comfyui-mcp](https://github.com/artokun/comfyui-mcp) | 1,037★ · MIT · 2026-12-24 | **stdio** via `npx -y comfyui-mcp`; Node 22+; requires local ComfyUI (GPU/models) or remote endpoint. | Power-user local generation control plane; heavy footprint/GPU; not a default install. Lazy-start only if ComfyUI already exists; bind loopback; workspace output cap; `Pay` only if remote/paid. | **Optional power-user preset**, not bundled. |

### 4.4 Lazy-start supervision contract for MCP

1. **Presets are metadata, not running processes.** `mcp/servers/<name>.json` gains optional fields: `source`/`version`/`sha256` pin, `transport: stdio | streamable_http | sse`, `launch: on_demand`, `idle_timeout_s`, `connect_timeout_s`, `tool_timeout_s`, `max_output_bytes`, `content: {images: true|false}`, `env_refs` (credential refs, never raw keys), `oauth_ref`. Defaults: no server spawned at daemon boot; idle kill after 120 s; connect timeout 10 s; read tool timeout 30 s; heavy tools should return async job ids with timeout ≤120 s.
2. **Installation is explicit.** Never auto-run `npx -y`/`uvx`/package managers as a side effect of listing tools. Pin a version, record digest, require an approved "Install/Connect" step; run from a user-scoped tool directory or explicitly approved package cache. Server config must not receive the daemon bearer token.
3. **Process supervision.** One supervisor task per configured server; single-flight spawn; initialize handshake; cache `tools/list` keyed by config + version + allowlist; cap stdout line/response size; drain stderr into a bounded ring buffer; kill process group on timeout/cancel/shutdown; bounded restart backoff; no idle polling (wake only on calls or shutdown). Local OS processes get zero CPU/RAM when stopped.
4. **Content and policy.** Normalize MCP `content` (`text`, `image`, `resource`) into text + artifact blocks; apply MIME/size limits from §2.4; never drop unknown content silently. Every tool call goes through `ToolHost` + `PolicyGate` with per-server allowlist, action class and price; `Send`/`Pay` always park; outputs scrubbed. OAuth/token material lives in keychain/env refs; hosted remote MCPs must be explicitly opted in and allowlisted (no default remote endpoints).
5. **Recommended optional preset order:** YouTube = **Yutu**; Instagram = **jlbadano/ig-mcp**; TikTok = **davidmosiah/tiktok-agent-publisher** (evaluate/pin) or direct Rust adapter; URL/video analysis = **mcp-video-analyzer**; external FFmpeg fallback = **ffmpeg-skill** (core 12); transcript editing = **MakeMyClip/editor**; image/thumbnails = **mcp-image**; video/voice generation = **MiniMax-MCP** (paid); motion = **Remotion-superpowers** only after license audit; ComfyUI = power-user only. Everything else stays out until security review.

---

## 5. Low-intervention Text + Voice autonomy loop

### 5.1 Product invariant: ask, leave, decide

The user should be able to say one sentence by text or voice, attach/drop a clip or watch a folder, and leave. Hutch runs the job in the background, surfaces only three decision moments (draft ready; money or posting; hard-no/ambiguity/credential block), and posts nothing without an explicit human approval. Every status/count/cost is computed from the transcript/job store. `"Open in Studio"` (video draft tweaks, safe zones, QC evidence, NLE/Export Bundle) and `"View plan & schedule"` (Planner week/queue overview & Post Inspector) remain optional, lazy-loaded secondary depth views — never primary sidebar destinations and never required to complete a workflow.

`autonomy_level` (stored on the assistant/plan/run/job; default **`ask-before-publish`**):

| Action | Class / gate | `ask-before-cut` | `ask-before-publish` (default) | `hands-free-drafts` |
| --- | --- | --- | --- | --- |
| Probe/analyze/plan/style/hard_no audit | Read/local | Auto | Auto | Auto |
| Timeline cut / EditPlan apply / 480p draft / QC + up to 2 fix loops | Local compute | **Ask: approve plan before any cut** | Auto | Auto |
| Final local render (platform size, no paid API) | Local compute | After plan approval and "Looks good" on the 480p draft | Auto 480p draft + QC; final local render after "Looks good" (draft card still shown before publish) | Auto through final local render/export; publish still asks |
| Create local Export Bundle | local write | Auto | Auto | Auto |
| Paid generation / any paid external API | **`Pay` C2 gate** | Always asks | Always asks | Always asks (hands-free only removes draft/cut friction; spending is never silent) |
| Platform inbox upload / external network draft delivery | **`Send` C2 gate** | Always asks | Always asks | Always asks (not implied by "drafts"); separate explicit setting only if approved later |
| Publish / schedule / DM / upload public or private | **`Send` C2 gate** | Always asks (click/key/signed phone) | Always asks | Always asks |
| Delete/sign / change policy, memory, skills | C2/policy | Always asks | Always asks | Always asks |
| Hard-no block / ambiguous request / missing credentials | Blocked | Ask/stop with plain reason | Ask/stop with plain reason | Ask/stop with plain reason |

No autonomy level may weaken `hard_no`, secret handling, policy gates, or the rule that a skill/notice/voice cannot approve.

### 5.2 End-to-end loop

1. **Intake (Text + Voice + drop):**
   - Text: `POST /v1/runs` extended (C1 additive) with `attachments`/content blocks (§2.4), `autonomy_level`, `task_class`, `creator_job` metadata, workspace/bot. File drop/watch folder creates the same job via watcher/trigger.
   - Voice: existing `POST /v1/voice/sessions` with `bot_id`; final transcript calls the same run/job start (`channel/voice/runs.rs:16`). Spoken request maps to a creator job; the assistant answers in one spoken sentence and continues in background. Voice can ask/change/stop; "looks good" is not approval; the card must say "Voice can't approve" (existing rule).
   - A `CreatorJob` record has `job_id`, `run_id`, `bot_id`, `workspace`, `autonomy_level`, `task_class`, input artifacts, target platforms, budget cap, deadline, `idempotency_key`, state.
2. **Plan/execute:** agent reads `skill_catalog` → activates one skill → calls composite creator tools through the policy bridge → deterministic media/edit-plan/QC run in `hutch-media` child processes (SSE progress, buffered EventLog, no polling). Fix loop capped at 2 rounds; plan revisions capped (proposal: 3) then ask.
3. **Decide:**
   - *Draft ready:* in-chat result card with local 480p draft preview, three plain sentences (what changed), one line of checks; buttons **Looks good / Change something / Stop** ("Show what I did" opens read-only detail or Export Bundle; no manual timeline).
   - *Cost/publish:* one approval card generated by `PolicyGate` with action/target/summary; publish wait targets `Send`, paid generation `Pay`; phone signed approval is a separate existing path; no notification can approve anything.
   - *Blocked:* hard-no violation, ambiguity, missing tool/credential; plain reason + next action; no silent fallback or hallucinated edit.
4. **Background lane and scheduling:** current daemon has one active run (`channel/run.rs:40`) and the scheduler skips when any run is active (`scheduler/runner.rs:250`); a long creator job would block chat and scheduled runs would be skipped. Add a separate creator job worker lane (default 1 concurrent creator job; configurable `max_parallel_jobs` read from style profile, currently unread) so interactive chat stays responsive; queue extra jobs; cancel kills model run + media job; crash recovery sweeps scratch/restores state from files/store. Reuse `Routines` tick/condvar for off-peak batch wakeups (§2.7); no new polling thread.
5. **Notifications:** in-chat card, Activity "Needs you", sidebar dot, TUI `/studio` status; add a content-free phone notice kind (assistant name + verb + short title only; never script/path/transcript/private content). Desktop OS alert open decision: recommended first-party `notify-send`/`osascript`/PowerShell command (no new dependency), falling back to web `Notification` only if WebKitGTK proves it; notifications open the chat and never approve. Voice status updates can speak one-sentence outcomes when the voice session is active; otherwise text/notice.
6. **Publish/ledger:** approval click/key/phone → C2 `ActionClass::Send` decision bound to `(plan_id, item_id, content_hash, account_id, scheduled_for)` → studio ledger/idempotency/backoff (keep) → publisher adapter/MCP → receipt record. `auto_publish` plan rules must not bypass C2; default disabled, revisit only via explicit policy decision.

### 5.3 Text/Voice edge cases and acceptance checks

- Ambiguous request ("make it viral"): one clarifying question; no cut/render/spend before answer.
- No active voice session/voice unavailable: job continues in chat/Activity; spoken update skipped, not lost.
- Voice says "approve"/"looks good": refused as approval; card remains pending; text/click/key/phone required.
- Two rapid submissions / duplicate click: job/run idempotency key + input hash deduplicates; one draft/job, no double publish or double pay.
- Job crashes mid-render: state recovered from job/transcript records; scratch swept; user sees `blocked/failed` with retry/resume, never silent partial publish.
- Offline/missing key: fail with `provider_auth_missing`/`offline`, no cloud fallback; private run stays local.
- Model returns prose/tool-call malformed or silent completion: existing DeepSeek silent checks + bridge validate tool calls; bounded retry/fallback; record visible failure.
- Private job: no transcript content, no memory/skill writes, no desktop/phone notice content, artifacts temp only.

### 5.4 What is verified vs not verified

Verified in this tree: all file/line claims above, existing tests/counts, current provider/skills/MCP/media/studio surface structure, and the security findings in §0/§1.3. Not verified here: live provider behavior for DeepSeek-V4.1-Flash 1214/OrcaRouter or MCP servers, third-party MCP security/licenses beyond GitHub metadata, model compliance with skills, post-prune UI behavior, and real evaluations. No push/commit was made; the working tree was already dirty before this audit and was not modified except for this ADR and the result JSON.

---

## 6. Approved decisions (2026-12-24)

All decisions D1–D12 were approved on **2026-12-24**, with **D1** and **D11** amended per user direction to keep selected video editing and content planning surfaces as lazy-loaded secondary depth views rather than hard-deleting them.

| ID | Decision | Approved resolution |
| --- | --- | --- |
| D1 | Approve the prune/demotion set in §1.2 (manual timeline/calendar/inspector/settings forms + TUI queue manager; prune videogen wrappers from core; freeze publisher wrappers). | **Approved (amended):** Demote Desktop Video Studio and Content Calendar/Inspector out of primary nav into lazy-loaded secondary depth views (`"Open in Studio"` / `"View plan & schedule"`, frozen UI scope, zero warm-start load); demote TUI Creator view to explicit `/studio detail`; still **prune** `daemon/src/studio/videogen/*` wrappers + Desktop VideoGen drawer and simplify Settings > Creator into minimal Connections & MCP. |
| D2 | Define `autonomy_level` default and semantics exactly as §5.1 (default `ask-before-publish`; `hands-free-drafts` never implies paid/publish). | **Approved:** Adopt table; disable `auto_publish` bypass and require C2 Send/Pay gates. |
| D3 | Agent tool bridge architecture. | **Approved:** In-process `ToolHost` executor behind `PolicyGate` with per-run scoped tool grants (or per-run loopback MCP with scoped capability if isolation demands it). Never hand ZeroClaw the daemon token. Deny approval/publish/schedule/submit/approve tools to agents. |
| D4 | Background creator job lane vs expanding supervisor to multi-session runs. | **Approved:** Add a creator job worker lane (default 1) so interactive chat is never blocked; implement multi-session supervisor only if concurrency proves necessary. |
| D5 | Model identity/effort/vision rollout: canonical `deepseek-v4.1-flash` → `1214` on OpenRouter/direct/OrcaRouter; DeepSeek `1–100` effort mapping; vision route/failover; OrcaRouter directory entry; proxy Anthropic translation. | **Approved:** Adopt §2; update defaults/fixtures through provider config slice; require request-capture + live-probe evidence before declaring vision/effort supported. |
| D6 | Skills progressive disclosure protocol, budgets, and new shipped skill pack names/mapping. | **Approved:** Adopt §3; enforce caps in loader, catalog-first prompt, on-demand references, single source `hard_no`; remove approval tools from skill declarations. |
| D7 | MCP preset allowlist and installation policy: local stdio only initially; pinned versions; no auto-install; optional hosted only explicit opt-in; which servers from §4.4. | **Approved:** Adopt recommended order; start with local stdio presets pinned after security review; keep all MCPs off by default. |
| D8 | Fate of `studio/videogen/*`: remove/move to optional plugin/MCP vs repair gate. | **Approved:** Move/prune from core; if kept later, require real C2 Pay approval before submit and 480p ≤5 s draft-first. |
| D9 | Off-peak scheduling policy: configurable provider windows, batch-only deferral, `max_defer_seconds`, never delay interactive or scheduled publish. | **Approved:** Adopt §2.7; ship with no default windows (no vendor claims). |
| D10 | Desktop OS notifications implementation. | **Approved:** First-party Tauri command using OS tool (no new dependency), content-free, opens chat, never approves; fall back to web Notification only after WebKitGTK check. |
| D11 | Depth UI scope: fully delete manual editor/calendar, or retain secondary "Open in Studio" / "View plan & schedule" views. | **Approved (amended):** Keep selected existing Video Studio (Range-206 player, safe zones, light manual tweaks, QC evidence, NLE/Export Bundle) and Planner (week/queue view & Post Inspector) screens as **lazy-loaded secondary depth views** behind contextual links — never in primary navigation, with no further manual editor/calendar feature investment. |
| D12 | Agent-facing tool consolidation: replace 59 flat media/studio tools with composite creator tools for models. | **Approved:** Adopt composite surface (~8–10 tools) + keep typed tools for depth/admin and tests. |

## 7. Suggested post-approval slices (for planning, not started)

1. **Slice A — Demote/prune + gates:** demote Desktop Video Studio & Calendar/Inspector out of primary nav into lazy secondary depth views (verified by `lazy-bundles.test.js`) and TUI queue to `/studio detail`; prune `videogen/*` wrappers and VideoGen drawer; route publish/paid generation through real C2 gates; remove model-callable approval tools; add regression tests and update docs/CHANGELOG/PLAN.
2. **Slice B — Bridge + job lane:** in-process scoped tool bridge behind policy; composite creator job model; background lane; result-card/Activity state from store; private-run tests.
3. **Slice C — Model layer:** canonical DeepSeek-V4.1-Flash/1214 aliases, OrcaRouter/direct routing, effort dialect mapping, image artifact/content blocks, parallel-tool capability/fallback, task profiles, off-peak scheduling.
4. **Slice D — Skills progressive runtime + MCP supervisor:** catalog-first skills with on-demand references and loader caps; MCP pinned presets, lazy supervisor, Streamable HTTP/SSE, image/resource blocks, policy-gated tools.
5. **Slice E — Text/Voice loop + notifications + evals:** voice handoff/spoken updates, draft/result cards, content-free phone notices, optional desktop alerts, per-model golden creator eval set and per-model results.
