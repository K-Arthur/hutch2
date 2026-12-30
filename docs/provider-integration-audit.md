# Hutch 2 — provider integration audit, research and slice plan

Audit date: 2026-12-29 (UTC). This is a research/design deliverable only: no product
feature code was implemented. It covers the actual working tree, not a clean main.
Implementation status for the integrations below is tracked separately in
[provider-integration-matrix.md](provider-integration-matrix.md) (registered
catalogs, auth-route statuses, protocols, capabilities and research-only items).

## 0. Repository state, controls and freshness

- **Local HEAD:** `4bdbaab2a451a9de52af173eb28919359615ed16` on `agent/vault-secure-signin`
  (1 commit not on `origin/main`, 184 commits behind it).
- **Remote HEAD (`origin/main`):** `b7425f5db9e65e778e31bf6c75e5d8c78ef00043`
  (verified with `git ls-remote`).
- **Working tree:** dirty — 83 modified, 29 deleted, 30 untracked paths at audit close
  (counts shift when another session edits; this is the root checkout, not a worktree).
  It includes uncommitted Autonomous Creator work (`daemon/src/creator/`, removed
  `daemon/src/studio/videogen/`, creator UI/TUI/voice changes) and untracked
  `docs/adr/`, `docs/design/`, `docs/provider-integration-audit.md`. Audit findings below
  describe this working tree.
- **Pinned ZeroClaw (must not change silently):** `0.9.0`, commit
  `6c78ba59bce6a3d5079cf0c0310488770e264ad4`, binary 49,444,960 bytes, SHA-256
  `665ea1334c9ca85fd62325dfbbdf88475982f2000cedd5c126bc05d0da715982`
  (`daemon/src/supervisor/pin.rs`); installed `/home/karthur/.cargo/bin/zeroclaw`
  reports `zeroclaw 0.9.0 (6c78ba5)`.
- **Upstream research snapshot (captured 2026-12-29 04:20 UTC):** ZeroClaw HEAD
  `63a01b230b85de13f7826f98d772187d4164ddee` (workspace version `0.9.1`, release
  `v0.9.1` 2026-12-13); OpenClaw HEAD `3ac1c54a0c5dee8584acdfd225df3fc69490db64`
  (stable `v2026.12.22`, `@openclaw/ai` 2026.12.21); OpenCode HEAD
  `e09c3dfb8245fbd2ef97823420e5b9b213c45b51` (Hutch spike pinned CLI `2.4.1`); ACP
  crate HEAD `507bb6e52d209f2e923ac27493478d4661b2fb1b`; models.dev HEAD
  `85e835e1f208291c3e11757427b82d72670fa867`. Re-checked 04:56 UTC: ZeroClaw HEAD
  unchanged; OpenClaw `main` advanced to `48c9e689eb8fe2c2b3a3df4dad9c736d53c923dd`
  with pre-release `v2026.12.24-beta.3` (stable still `v2026.12.22`). File-level
  references below stay pinned to the snapshot commit; no binary or pin changes.
- **Freshness rule:** the implementation work in the plan below must begin from a clean
  rebased branch, not this dirty stale branch. Figma work is in the existing file
  `lqUxHTLyVIWyqEMw2Fwo1G` (see §4).

## 1. Existing implementation audit

### 1.1 Provider catalog, protocols and metadata

- **Directory:** `daemon/src/provider/directory.rs` contains 14 hosted entries:
  OpenRouter, Anthropic, OpenAI, Google Gemini, xAI, Mistral, DeepSeek, Groq, Together AI,
  Fireworks AI, Cerebras, Moonshot AI (Kimi), OpenCode Go and Command Code. Local setup
  adds Ollama and LM Studio (`daemon/src/setup/catalog.rs`). Subscription catalog entries
  are ChatGPT (OAuth), OpenCode Go and Command Code (plan keys) and Claude (prohibited)
  (`daemon/src/subscription/catalog.rs`).
- **Provider kinds:** `ProviderKind` has `Anthropic`, `OpenAi`, `OpenRouter`, `Ollama`,
  `LmStudio`, `Local`, `Other` (`daemon/src/provider/types.rs`). Only `OpenAi` declares the
  Responses API route; OpenRouter carries ZDR and variants; Anthropic is the only
  non-OpenAI wire shape.
- **Wire adapters today:** OpenRouter, OpenAI, Google and the long-tail vendors use
  chat completions or OpenAI-compatible endpoints; Anthropic uses `/messages`
  (`request_body.rs`, `request.rs`). Streaming, tool parsing, reasoning and response
  parsing are hand-written in `provider/parse.rs`, `provider/deepseek/*` and
  `provider/responses/*`; no `reqwest` or HTTP client crate is in the daemon.
- **Live metadata and pricing:** `provider/metadata/directory.rs` fetches the provider's
  own `/models`, then rate-sheet prices from `https://models.dev/api.json` for most
  vendors; OpenRouter fetches `/models` and `/models/{id}/endpoints` and compares endpoint
  rates at run time (`metadata/openrouter.rs`, `pricing.rs`). Missing prices/limits fail
  rather than guess; `unknown` cost remains null under C3. Failures are explicit.
- **C4 contract:** `contracts/c4-provider-capability.json` is v1.2.0 and holds provider
  kind/auth reference, live model metadata, pricing source, parameters, modalities,
  caching, tool formats, execution modes, verified Responses API, routing, fallbacks,
  variants and per-bot keys. It has no canonical-alias, effort-dialect, parallel-tool,
  content-input, off-peak, account-profile or runtime fields (already noted in
  `AUTONOMOUS_CREATOR_ADR.md` §2.1).
- **Routing:** `provider/routing.rs`, `selection.rs`, `route_resolve.rs` and
  `registry.rs` implement difficulty/tier routing, per-bot sticky choices, fallbacks
  visible in the transcript, `:floor/:nitro/:exacto/:free` variants, ZDR (OpenRouter
  only), max-price ceilings, roles (`default_agent`, `vision_qc`, `voice_fast`,
  `background_routine`), prompt-cache measurements, multimodal attachments, effort
  normalization and off-peak policy. The ACP proxy forwards chat completions and fails
  closed for Anthropic (`provider/execute/proxy/mod.rs:201`); OpenAI Responses/Persistent
  has its own verified path.
- **Legacy/reference strength:** `provider/deepseek/*` handles parallel tool-call repair,
  reasoning/usage parsing, silent-completion retries and the direct DeepSeek 1–100 effort
  dialect; `registry_presets.rs` carries canonical aliases for DeepSeek, Claude, GPT and
  Gemini. Tests cover capability derivation and live metadata refusal.

### 1.2 Credentials, setup, plans and OAuth

- **Credential seam:** `daemon/src/provider/credentials.rs` exposes only named operations
  through a strict allowlist (`credentials/allowlist.rs`, `allowlist/slots.rs`):
  provider keys, plan keys, ChatGPT tokens, FCM, channel/MCP/studio credentials. Slots are
  `keychain:<service>/<provider>` (default `keychain:hutch/...`), or `env:` references;
  headless fallback is `<app-data>/secrets/credentials.json` 0600 in a 0700 folder.
- **Setup routes:** `POST /v1/setup/provider/key|local|check`, workspace/bot routes,
  `GET /v1/setup`, `GET /v1/setup/options` (`channel/setup.rs`, `setup/*`). Options are
  built from the same directory/subscription catalogs, so desktop, TUI and CLI see one
  list. Provider keys are validated by a real test call; a failed attempt restores the
  previous key and leaves no marker.
- **ChatGPT sign-in:** `daemon/src/subscription/*` implements PKCE S256 + state + nonce,
  dynamic client registration with `dynamic_agent_client`, loopback callback on
  `127.0.0.1:1455` (or free port), ID-token JWKS/issuer/audience/expiry/nonce/subject
  checks, one refresh at a time because tokens rotate, revocation, and plan usage calls
  only on `POST /v1/responses` with `store: false`, `stream: true`. Tokens live only at
  `keychain:hutch/chatgpt`. **Limit:** ChatGPT plan can list models/test a reply but
  cannot run tasks yet; no router plan-cost rule exists and Responses/plan routing is not
  wired to runs.
- **Plan keys:** OpenCode Go and Command Code are verified against the plan before
  storage; stable session headers (`x-opencode-session`, `CommandCode-Session-Id`) and
  User-Agent are sent; OpenCode usage windows come from `GET /v1/usage`. Command Code GO
  is refused (no API access); Claude plan sign-in is prohibited with a plain reason.
- **Client surfaces:** Desktop uses live `GET /v1/setup/options`, Settings > Connections
  and Models; TUI has Providers, Models and First-run screens (`clients/tui/src/ui/`).
  Shared C1 records the setup/subscription/provider-key routes as extensions; no full
  provider-directory/detail/account/runtime contract exists.
- **Decisions and slice cards already on record:** `BUILD-PLAN.md` S2.8 (Settings
  provider keys), the Dec 22 Command Code/plan-provider slice (plan-aware profile: own
  credential class, dated plan catalog, per-plan quota adapter, cap parking with
  reset/upgrade, never auto-fallback to metered), the token-plan rule (MiMo/GLM plan
  keys only inside OpenCode ACP; Kimi/MiniMax gated), and `HUTCH-REBOOT-PLAN.md` §10
  item 4 (OAuth clients are Hutch's own). `docs/providers/README.md` and
  `docs/subscriptions/README.md` are the current operator contracts.

### 1.3 Media, voice, web search and artifacts

- **Images (input):** native image blocks exist for OpenAI/Anthropic/Responses, with
  PNG/JPEG/WebP allowlist, 8 MiB per image, 8192 px side, 4 images/turn, 16 MiB total,
  EXIF stripping, hash-id artifacts and path confinement to `<app-data>/media`
  (`provider/image.rs`, `provider/multimodal/*`). No raw base64 enters transcripts.
- **Image/video/music generation:** not in core. `daemon/src/studio/videogen/*` and its
  UI/Tauri wrappers are deleted in this working tree per the Autonomous Creator ADR;
  optional MCP presets `mcp-image` (MIT) and `minimax-mcp` (MIT) are the current path, not
  native provider adapters. Local video editing/rendering via FFmpeg/OTIO is supported
  (`media/`), not generation.
- **Voice/audio:** local voice host (`voice/`, sherpa-onnx 2.0.4 ASR + Kokoro TTS, cpal,
  rubato, decibri AEC) is supported; `mode: cloud` is refused with
  `voice_cloud_not_available` (`voice/service/preflight.rs`). No cloud TTS/STT or music
  adapter is in core.
- **Web search:** one tool, `web_search`, wraps OpenRouter's `openrouter:web_search`
  (Exa) behind skill opt-in, first-use gate, tool allowlist and policy; per-result cost is
  recorded and the UI states search sits outside ZDR (`daemon/src/websearch/*`). No other
  search provider is wired.
- **Artifacts/tools:** multi-modal tool results load local media artifacts; MCP image,
  audio and resource blocks normalize to artifacts (`mcp/protocol.rs`,
  `mcp/content.rs`); history collapse preserves artifact ids/hashes.

### 1.4 What works, what is partial, what is missing

- **Works:** hosted API-key connect + live metadata + test call; OpenRouter/OpenAI/
  Anthropic direct routing; Python-free Rust router; fallback/role/ZDR/variants/off-peak;
  keychain isolation and redaction; ChatGPT OAuth sign-in state machine; plan-key
  verification; local Ollama/LM Studio detection; image-input guardrails; local voice
  host; OpenRouter web search; transcript-cost accounting.
- **Partial:** Anthropic is direct-router only (ACP proxy fails closed); ChatGPT plan is
  sign-in/check only; LM Studio metadata does not declare tools/vision; model catalog is
  fetch-at-connect, not a browsable provider/model directory; no account profiles beyond
  one provider key plus OpenRouter per-bot keys; no independent runtime selector; no
  diagnostics service beyond setup check; media/search capability is mostly outside core;
  four settings surfaces overlap (AI service, Connections, Models, onboarding).
- **Missing:** provider directory/search/filter read model; provider detail and account
  management contract; multi-account credential slots and scope/expiry view; general
  OAuth/device-code adapters; native Responses/Gemini/Bedrock/Azure protocol adapters;
  provider-native image/video/audio/music services; cloud TTS/STT; native CLI runtime
  registry; unified diagnostics; C4 fields for aliases/effort/parallel/content/off-peak/
  runtime/media; a C1 amendment for the above.

## 2. Upstream research and reuse recommendations

### 2.1 ZeroClaw pinned 0.9.0 vs current upstream HEAD

- **Same repo/name trap:** only `zeroclaw-labs/zeroclaw` is official; license is dual
  `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`; Hutch elects Apache-2.0).
- **Delta:** pinned `0.9.0` (6c78ba5) vs HEAD `0.9.1` (63a01b2) adds provider-side
  `acp_cli` shared host plumbing, `antigravity_cli` (Gemini CLI replacement; personal
  OAuth refused), Qwen video-file input (`qwen_video.rs`), TTS providers (OpenAI,
  ElevenLabs, Google, Edge, Piper), transcription providers (Groq, OpenAI Whisper,
  Deepgram, AssemblyAI, Google, local Whisper), OpenAI-compatible embeddings, OpenAI
  Codex catalog/search/usage, Gemini Interactions/SSE, Azure identity, DPoP, reasoning
  and turn-accounting modules, integration registry and MCP OAuth modules. It retires
  `gemini_cli` and adds new long-tail gateway slots (97 vs 79 families). `zeroclaw-providers`
  gains `zeroclaw-infra`, `zeroclaw-tool-call-parser`, `reqwest 0.12.28` and
  `tokio-tungstenite 0.29`.
- **Do not upgrade the pin:** keep binary 0.9.0, hash verification and config rendering
  (`schema_version = 4`) unchanged; decide upgrades via a dedicated slice with a new pin,
  hash, config migration and tests.
- **Worth reusing (Apache-2.0, port selectively or use as reference, not as a dependency):**
  `crates/zeroclaw-providers/src/{catalog.rs,models_dev.rs,openrouter_catalog.rs,model_pin.rs,pricing.rs}`
  (catalog discovery/ranking); `auth/{profiles.rs,oauth_common.rs,openai_oauth.rs,xai_oauth.rs,gemini_oauth.rs,dpop.rs}`
  (state-machine/reference; do **not** reuse their OAuth client IDs or encrypted secret
  file storage); `openai_codex.rs` + `openai_codex/{catalog,search,usage}.rs` (Responses
  subscription reference); `anthropic.rs`, `openai.rs`, `compatible.rs`, `gemini.rs`,
  `reliable.rs`, `stream_guard.rs` (protocol/stream/retry fixtures); `acp_cli.rs`,
  `antigravity_cli.rs`, `grok_cli.rs` (managed CLI/ACP boundaries); master
  `tts.rs`, `transcription.rs`, `qwen_video.rs`, `embedding.rs` and `zeroclaw-tools/src/web_search_tool*`
  (media/voice/search adapters). All are Rust but assume reqwest/tokio; Hutch's daemon
  currently has neither, so link-free ports behind `HttpTransport` are preferred.
- **Do not copy:** client IDs, ambient `~/.codex/auth.json`/`~/.qwen/oauth_creds.json`
  reading, or encrypted `zeroclaw` credential store; those conflict with Hutch's own
  OAuth registration, keychain rule and terms review.

### 2.2 OpenClaw (reuse as reference, not as a runtime)

- `openclaw/openclaw`, MIT (Copyright 2026 OpenClaw Foundation), HEAD
  `3ac1c54...`, stable `v2026.12.22`; Node `>=22.19`, `@openclaw/ai` 2026.12.21 with
  provider SDKs (`openai 7.68`, `@anthropic-ai/sdk 0.137`, `@google/genai 3.9`, Mistral).
- **Useful source modules:** `packages/ai/src/providers/*` (Anthropic, OpenAI
  completions/responses/ChatGPT-responses, Google/Interactions/Vertex, Mistral, Azure);
  `src/agents/auth-profiles/*` and `packages/ai/src/utils/oauth/*` (profile ordering,
  cooldowns, rotating-refresh rules, OAuth failure classes); `src/acp/*` and
  `extensions/acpx` (ACP lifecycle); `extensions/*` provider plugins and media plugins
  (image/video/music/speech/search); `docs/concepts/model-providers*`,
  `plugins/architecture-internals/provider-hooks.md`,
  `plugins/sdk-provider-plugins/{media-and-search,voice-and-audio}.md` and
  `docs/tools/{media-overview,image-generation,video-generation,music-generation}*`.
- **Adoption decision:** MIT/Node/TypeScript is incompatible with adding a second Rust
  provider router or a Node daemon dependency. Use its hook taxonomy, provider quirks,
  auth-profile semantics, provider catalog facts and protocol test cases; port specific
  wire rules only when a Hutch slice needs them. Preserve MIT notices for any copied code.

### 2.3 Other maintained candidates

| Repo | Commit / version | License | Fit for Hutch | Recommendation |
| --- | --- | --- | --- | --- |
| `sst/opencode` | `e09c3df...`; Hutch spike pins 2.4.1 | MIT | Already managed coding backend over ACP; not a model router | Keep subprocess-over-ACP; do not embed or fork; use as ACP reference |
| `zed-industries/agent-client-protocol` | `507bb6e...` | Apache-2.0 | Rust ACP types/protocol | Compare with Hutch hand-rolled ACP; candidate only if replacing duplication without dependency bloat |
| `sst/models.dev` (same commit as anomalyco mirror) | `85e835e...` | MIT | Already Hutch's rate-sheet source (`https://models.dev/api.json`) | Keep as data source; no vendoring; pin cache tests |
| `BerriAI/litellm` | `ce95685...` | MIT outside `litellm/enterprise/` | 100+ provider gateway, Rust core/Python SDK | Reference for provider matrix/wire quirks; do not embed (second router, dependency weight) |
| `ggml-org/llama.cpp` | `4ce0974...` | MIT | Local OpenAI-compatible server | Add generic loopback local profile rather than adapter per server |
| `ollama/ollama` | `58d821d...` | MIT | Already supported local server | Keep `/api/tags` + `/v1` support |
| `vllm-project/vllm` / `sgl-project/sglang` | `26a57d9...` / `cffc606...` | Apache-2.0 | Local OpenAI-compatible servers | Same generic loopback profile; no new runtime dependency |
| `searxng/searxng` | `34c1913...` | AGPL-3.0 | Self-hosted meta-search | Avoid linking/embedding; external self-hosted HTTP only after legal review; use Brave/Exa/Tavily API adapters first |
| `MiniMax-AI/MiniMax-MCP`, `shinpr/mcp-image` | presets in current tree | MIT | Optional media/voice MCP | Already curated MCP presets; keep policy-gated, no core wrapper |
| `k2-fsa/sherpa-onnx`, `ggml-org/whisper.cpp`, FFmpeg, OTIO | current pins in `voice/`, `media/` | Apache-2.0 / MIT / LGPL-2.1+ or GPL-2.0+ / Apache-2.0 | Existing local voice/media stack | Keep; no new media engine dependency in this phase |

**Evaluation against the reuse criteria (snapshot 2026-12-29 04:20 UTC).** Ratings judge
each candidate as a *reuse source for Hutch*, not as a product. "Maintenance" is the
release/HEAD activity observed in the snapshot; commit hashes are in the table above or
§2.1/§2.2. Any copied code keeps the upstream copyright/license header and adds its
notice in the slice that copies it.

| Candidate | Performance / resource | Rust / native fit | Maintenance & releases | License / dependency fit | Protocol completeness | Security / credentials | Integration ease |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ZeroClaw provider crates (pin `6c78ba5`, HEAD `63a01b2`) | Low idle native binary (31 MB idle at S1.3); HEAD crates add `reqwest` + `tokio-tungstenite` | Native Rust; Apache-2.0 elected | Active: `v0.9.1` 2026-12-13, HEAD 2026-12-29 | Dual MIT/Apache-2.0; heavy async deps vs zero-dep daemon | Broad: OpenAI/Anthropic/Gemini/Azure/Bedrock/Codex, OAuth, CLI/ACP, TTS/STT, embeddings | Own encrypted store + ambient file OAuth; do not copy secrets/client IDs | Medium: port pure logic/fixtures behind `HttpTransport`; never link as second router |
| OpenClaw (`3ac1c54` snapshot) | Heavy Node >=22.19 + provider SDKs; not a daemon dependency | TypeScript/Node; reference only | Very active: stable `v2026.12.22`, beta `v2026.12.24-beta.3`, HEAD `48c9e68` | MIT (preserve notice for copied snippets) | Most complete: provider SDKs, OAuth profiles, media/voice/search, ACP plugins | Good rotation/cooldown/failure semantics; own client IDs | Medium-low: port wire rules, fixtures and UX semantics; no runtime embedding |
| `sst/opencode` (`e09c3df`; CLI `2.4.1` pinned) | Managed subprocess only when a coding run is active; idle 0 req/s measured | TS/Bun CLI over ACP; already a subprocess boundary | Active (spike pin verified `2.4.1`) | MIT; existing dependency-free ACP lane | Coding-agent tool loop + ACP, not a general model catalog | CLI owns its own login; Hutch sends no provider secrets to it | High: already integrated; keep via OpenCode ACP |
| `zed-industries/agent-client-protocol` (`507bb6e`) | Small Rust protocol crate | Native Rust | Active | Apache-2.0; adds a crate if linked | ACP types/protocol only | No credential handling | Medium: replace hand-rolled ACP only if it removes code without new weight |
| models.dev (`85e835e`) | Static JSON fetch; cached by Hutch rate sheet | Data only | Active data source | MIT; no vendoring | Model metadata/pricing coverage, no runtime | Public, no key attached | High: already the live rate-sheet source; pin cache tests |
| LiteLLM (`ce95685`) | Python gateway; 100+ providers; heavy footprint | Python; not Rust-native | Active | MIT outside `litellm/enterprise/` | Very broad gateway/cost matrix | Holds many provider keys; its own store | Low: reference for matrix/quirk comparison only; second router forbidden |
| Local servers: llama.cpp `4ce0974`, vLLM `26a57d9`, SGLang `cffc606`, Ollama `58d821d` | GPU/VRAM heavy, but local and user-controlled; vLLM/SGLang are Python servers | llama.cpp/Ollama native; vLLM/SGLang Python | Active; Ollama already supported | MIT (llama.cpp, Ollama) / Apache-2.0 (vLLM, SGLang); no new crate | OpenAI-compatible chat/models; tools/vision vary by model | Loopback only; no cloud credentials | High: one generic loopback OpenAI-compatible profile, reuse `/models` |
| SearXNG (`34c1913`) | Self-hosted Python service | Not linked; HTTP only | Active | AGPL-3.0: avoid linking/embedding | Meta-search results, no model protocol | Self-hosted; still needs legal review | Low: external self-hosted adapter only after legal review |
| MCP media/search presets (`mcp-image`, `MiniMax-MCP`, curated GitHub MCPs) | Per-server subprocess; on-demand and idle-reaped | Language-agnostic stdio/HTTP | Already curated in this tree | MIT (presets); policy-gated at runtime | Search/image/video/social tools per server | Allowlisted credential refs, redaction, approval gates | High: existing MCP registry is the supported path |
| Local voice/media stack (sherpa-onnx, whisper.cpp, FFmpeg, OTIO) | Local CPU/GPU; FFmpeg for render, no cloud | Native/FFI already in tree | Pinned and shipped in voice/media slices | Apache-2.0 / MIT / LGPL-2.1+ or GPL-2.0+ / Apache-2.0 | Local ASR/TTS, media editing/render | Local only; no provider credentials | High: already integrated; keep, no new engine dependency here |

### 2.4 Requirement-to-reuse map

| Need | Reusable component | Decision |
| --- | --- | --- |
| Provider discovery/registration | ZeroClaw `list_model_providers`/`canonical_model_provider_slots`, `catalog.rs`, OpenClaw provider manifest/hook docs | Model as C4/C1 catalog read model; port only pure ranking/alias logic with attribution |
| Protocol adapters/streaming | Hutch `provider/{request,parse,responses,deepseek,execute}`; ZeroClaw `anthropic/openai/compatible/gemini/reliable/stream_guard`; OpenClaw `packages/ai/src/providers` | Keep Hutch router single; port/quote tested wire rules and fixtures only |
| OAuth/subscription/account state | Hutch `subscription/*`; ZeroClaw `auth/{profiles,oauth_common,openai_oauth,xai_oauth,gemini_oauth,dpop}`; OpenClaw auth-profiles | Reuse state-machine patterns; own client IDs, keychain storage, terms classification |
| Native CLI/ACP | Hutch OpenCode lane; ZeroClaw master `acp_cli.rs`, `antigravity_cli.rs`, `grok_cli.rs`; OpenClaw `src/acp`, `extensions/acpx` | Keep OpenCode; add runtimes only behind explicit policy + supervisor boundary |
| Model catalog/capability | Hutch `metadata/*`, `registry*`; ZeroClaw `catalog.rs`, `models_dev.rs`, `openrouter_catalog.rs`; models.dev | Extend C4 metadata/aliases/capabilities; keep live fetch and refusal rules |
| Gateway/OpenAI-compatible | Hutch channel + provider router; OpenClaw gateway docs | No second gateway/router; document wire compatibility only |
| Image/video/audio/music/search | Existing MCP presets + `websearch`; ZeroClaw master `tts.rs`, `transcription.rs`, `qwen_video.rs`, web-search tool modules; OpenClaw media plugins | Ship via MCP/policy first; port native TTS/STT/search adapters only behind HttpTransport |
| Local model servers | Hutch Ollama/LM Studio; llama.cpp/vLLM/SGLang | Add generic loopback OpenAI-compatible local profile; reuse `/models` detection |

## 3. Provider capability matrix

Statuses: **supported** (works in this working tree), **partial** (some route/capability
works with a named gap), **unsupported** (no adapter/route), **unknown** (not verified),
**restricted** (terms/eligibility block or need written approval), **deprecated**.
In §3.2 a "candidate" is only a shortlist marker; its verification state is the paired
**unknown** or **restricted** token.

**Execution runtime, model and authentication are separate axes.** Model = which LLM;
authentication = which credential/account/plan pays for it; execution runtime = what
executes the turn (Hutch direct HTTP router, ZeroClaw ACP proxy, OpenCode ACP, native
CLI/ACP runtime). A provider row can support a model over one runtime and fail closed on
another (Anthropic is the current example: direct router works, ACP proxy fails closed).

### 3.1 Hutch current providers and routes

| ID / display | Protocol and endpoints | Auth and billing | Runtime / discovery | Chat, reasoning, tools | Search / image / video / music / audio | Status, limitations and Hutch work |
| --- | --- | --- | --- | --- | --- | --- |
| `openrouter` OpenRouter | Chat completions; `/models`, `/models/{id}/endpoints` | API key; pay-as-you-go; per-bot keys | Direct router + ACP proxy; live models API + endpoint prices | Supported; tools/reasoning/vision per model; caching per endpoint | Search `openrouter:web_search` (Exa) partial; no image/video/music/audio generation | Supported. Keep endpoint-price comparison; ZDR inference only, excludes plugins/search |
| `anthropic` Anthropic | Messages `/messages` | API key; pay-as-you-go; Claude plan sign-in prohibited | Direct router; ACP proxy fails closed; rate sheet | Supported direct; thinking budgets, tools, vision, cache read/write | Search/image/video/music/audio unsupported | Partial: ACP agent runs need Messages translation; never add Claude.ai sign-in |
| `openai` OpenAI | Chat completions + Responses `/responses` | API key supported; ChatGPT OAuth partial; eligible ChatGPT plans restricted | Direct router + Persistent proxy; rate sheet | Supported; tools/vision/reasoning; implicit caching | No search/image/video/music/audio in Hutch adapter | Partial: ChatGPT plan cannot run tasks; add plan-cost rule and Responses/plan routing later |
| `google` Google Gemini | OpenAI-compatible `/v1beta/openai` | API key; OAuth not in Hutch | Direct router; rate sheet | Supported per live metadata; tools/vision/reasoning per model | No search/image/video/music/audio in Hutch | Partial; Gemini `models/<id>` normalization; OAuth/grounding/media not wired |
| `xai` xAI (Grok) | Chat completions configured at `api.x.ai/v1`; docs now `api.grok.com/v1` Responses/legacy chat | API key; OAuth not in Hutch; docs.grok.com lists “SpaceXSI”/“SpaceXAI” aliases | Direct router; rate sheet; live metadata | Supported per live metadata; tools/reasoning/vision per model | No xAI web/X search/image/video/audio in Hutch | Partial; canonical id stays `xai` (no `SpaceXAI`/`SpaceXSI` duplicate); verify endpoint and Responses route before enabling more |
| `mistral` Mistral | OpenAI-compatible `/v1` | API key; pay-as-you-go | Direct router; rate sheet | Supported per live metadata | No media/search adapter | Partial; audio/TTS/STT not wired |
| `deepseek` DeepSeek | OpenAI-compatible `/v1` | API key; pay-as-you-go | Direct router; rate sheet; direct effort 1–100, 300k compaction cap, 4-bit exclusion | Supported; tools/vision/reasoning per live | No media/search adapter | Partial; canonical `deepseek-v4.1-flash` aliases already in registry |
| `groq` Groq | OpenAI-compatible `/openai/v1` | API key | Direct router; rate sheet | Supported per live metadata | No Groq Whisper/audio wired | Partial; cloud transcription candidate |
| `together` Together AI | OpenAI-compatible `/v1` | API key | Direct router; rate sheet | Supported per live metadata | No media/search adapter | Partial |
| `fireworks` Fireworks AI | OpenAI-compatible `/inference/v1` | API key | Direct router; rate sheet | Supported per live metadata | No media/search adapter | Partial |
| `cerebras` Cerebras | OpenAI-compatible `/v1` | API key | Direct router; rate sheet | Supported per live metadata | No media/search adapter | Partial |
| `moonshot` Moonshot AI (Kimi) | OpenAI-compatible `/v1` | API key; Kimi Coding plan not in Hutch | Direct router; rate sheet | Supported per live metadata | No search/media adapter | Partial; Kimi Coding/plan terms need review |
| `opencode-go` OpenCode Go | Chat `/openai/v1/chat/completions`; models `/v1/models`; usage `/v1/usage` | Plan key; Go/Go Plus/Go Teams | Direct router; live models API; `x-opencode-session` | Supported per live metadata | No media/search adapter | Supported (plan key); plan caps need a reset/upgrade path in the UI |
| `commandcode` Command Code | Provider API `/chat/completions`; models `/models` | Plan key; GOAT/Pro/Max/Team; Go refused | Direct router; vendor rate sheet + `CommandCode-Session-Id` | Supported for chat; Claude models refused (only `/messages`) | No media/search adapter | Supported (plan key, non-Claude models); live connect proof still owed per BUILD-PLAN |
| `ollama` Ollama | Local `/v1` + `/api/tags` | No key; zero-cost pinned | Local profile; live tags | Tools/vision only when tags declare them | Local model may accept images; no provider media services | Supported (local inference); not a cloud provider |
| `lmstudio` LM Studio | Local `/v1`, `/api/v0/models` | No key; zero-cost pinned | Local profile; live models | Chat partial; tools/vision not declared by metadata | No provider media services | Partial; capability detection needs improvement |
| `chatgpt` ChatGPT plan | OAuth PKCE; Responses only for plan checks | OAuth; eligible OpenAI plans; tokens at `keychain:hutch/chatgpt` | Sign-in/check runtime only | Model list + test call only; no tasks | No media/search | Partial; cannot run tasks; OpenAI eligibility/private-app approval |
| `claude` Claude plan | None | Prohibited | — | — | — | Restricted: use Anthropic API key; do not add Claude.ai OAuth |
| `opencode-go`/`commandcode` plan routes | As above | Plan keys only, no OAuth | Verify key against plan + test call | Supported plan keys | No media/search | Supported (plan keys); no silent metered fallback; at cap park and show reset/upgrade |

Official provider documentation checked 2026-12-29: OpenRouter
<https://openrouter.ai/docs/api-reference/overview>; Anthropic
<https://docs.anthropic.com/en/api/messages>; OpenAI
<https://platform.openai.com/docs/api-reference/chat>; Google Gemini
<https://ai.google.dev/gemini-api/docs/openai>; xAI/Grok <https://docs.x.ai/>
(docs.grok.com); Mistral <https://docs.mistral.ai/>; DeepSeek
<https://api-docs.deepseek.com/>; Groq <https://console.groq.com/docs/overview>;
Together <https://docs.together.ai/docs/introduction>; Fireworks
<https://docs.fireworks.ai/>; Cerebras <https://docs.cerebras.ai/>; Moonshot
<https://platform.moonshot.ai/docs>; OpenCode Go <https://opencode.ai/docs/go/>;
Command Code <https://docs.commandcode.ai/>; Ollama <https://docs.ollama.com/api>;
LM Studio <https://lmstudio.ai/docs/developer/openai-compat>; ChatGPT plan
<https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan>;
Claude plan
<https://support.anthropic.com/en/articles/11145838-using-claude-code-with-your-pro-or-max-plan>.

Regional and eligibility restrictions are provider-specific and must be re-checked per
release: ChatGPT plan usage depends on OpenAI eligibility/private-app approval; Gemini
and Vertex are region-gated and the OAuth/Code Assist route is a pilot; Azure OpenAI and
Bedrock are deployment/region-specific; MiniMax, Qwen/DashScope, Moonshot, Z.AI and
Xiaomi publish separate global/China endpoints or plans; xAI OAuth eligibility is decided
by xAI. No region is assumed enabled.

### 3.2 Upstream candidates and variants (verify before adoption)

| Candidate / variant | Source and protocol | Auth / billing | Capability notes | Status for Hutch |
| --- | --- | --- | --- | --- |
| OpenAI Codex subscription | ZeroClaw `openai_codex.rs` `chatgpt.com/backend-api/codex/responses`; OpenClaw `openai` OAuth | Codex OAuth / `~/.codex/auth.json`; ChatGPT plan plus flexible credits past allowance | Responses, tools, encrypted reasoning, live Codex catalog/usage | Unknown/restricted: own client ID/terms; no ambient credential copy |
| GitHub Copilot | ZeroClaw `copilot.rs`; OpenClaw `github-copilot` | Copilot OAuth/token | Chat/tools; subscription terms | Unknown/restricted: terms and security review required |
| Azure OpenAI / Bedrock / Vertex | ZeroClaw `azure_openai.rs` (+ identity), `bedrock.rs`; OpenClaw providers | Azure API key/Entra; AWS SigV4; GCP ADC | Chat/Responses/embeddings; deployment/region-specific | Unsupported in Hutch; add only with signing and deployment config |
| Anthropic setup-token / Claude CLI | ZeroClaw `auth/anthropic_token.rs`; OpenClaw Claude CLI reuse | Subscription CLI credentials | Messages tools/thinking | Restricted: Anthropic plan terms; keep API key route |
| Gemini OAuth / Qwen OAuth / xAI OAuth | ZeroClaw `auth/{gemini_oauth,qwen_oauth,xai_oauth}`; OpenClaw google/xai/minimax/qwen OAuth | Google AI Ultra pilot/Code Assist, Qwen file cache, SuperGrok/X Premium | OAuth plus DPoP/eligibility checks in upstream | Unknown/restricted: own clients, terms; never copy client IDs/files |
| MiniMax / MiniMax Portal | ZeroClaw `minimax`; OpenClaw `minimax`/`minimax-portal` | API key or OAuth; global/CN endpoints | Chat, image, speech, music, search | Candidate; media/voice high value, region + terms review |
| Qwen / DashScope | ZeroClaw `qwen`; OpenClaw `qwen` | API key/OAuth | Chat, video input (master), image/video generation upstream | Candidate; respect plan rules |
| Z.AI / GLM | ZeroClaw `zai`/`glm`; OpenClaw `zai` | API key/coding plan | Chat, coding, Anthropic-compatible endpoint, video gen upstream | Plan restricted to named tools; only OpenCode ACP for GLM plan |
| Kimi Coding / Moonshot plan | OpenClaw `kimi-coding` | Plan key | Anthropic-compatible coding route | Kimi Code counts third-party use; terms review before direct profile |
| Xiaomi MiMo Token Plan | OpenClaw `xiaomi`/`xiaomi-token-plan` | Plan key | Chat/coding | Restricted: OpenCode ACP only per token-plan rule |
| OpenCode Zen (`opencode`) | OpenClaw `opencode`; ZeroClaw `opencode` | API key | OpenAI-compatible chat | Candidate; distinct from Go plan; verify client rules |
| Kilo / KiloCLI / Kilo Gateway; Vercel AI Gateway; Cloudflare AI Gateway; LiteLLM; Requesty; ClawRouter | ZeroClaw/OpenClaw gateways and CLI shims | API key/CLI login | Chat/tools; gateway-specific billing | Unknown; candidates for long-tail OpenAI-compatible rows only |
| Local servers: llama.cpp, vLLM, SGLang, Osaurus, Hailo-Ollama, LocalAI, GitHub Models | ZeroClaw families; OpenClaw plugins | None/API key | OpenAI-compatible; tool/vision varies | Candidate generic loopback local profile; no bespoke adapters first |
| CLI runtimes: grok_cli, antigravity_cli, kilocli; gemini_cli | ZeroClaw `grok_cli.rs`, master `acp_cli.rs`, `antigravity_cli.rs`, `kilocli.rs` | CLI login/cache or API key | ACP/CLI, sandboxed; Antigravity personal OAuth refused | Grok/Antigravity/Kilo unknown; gemini_cli deprecated/retired upstream |
| ZeroClaw family inventory | 79 families in pin 0.9.0; 97 on HEAD | Mostly API key; OAuth/CLI subsets | Includes OpenAI/Anthropic/OpenRouter/Google/Azure/Bedrock/Ollama/Hailo/Gemini/OpenCode/Z.AI/GLM/MiniMax/Moonshot/Qwen/Groq/Mistral/xAI/DeepSeek/Together/Fireworks/Cerebras/Cohere/Perplexity/NVIDIA/HF/DeepInfra/gateways/Chinese/cloud families | Treat as catalog candidates, not auto-onboarded; HEAD adds 19 gateway/CLI slots and retires `gemini_cli` |

### 3.3 Canonical identities, aliases and duplicate resolution

- **`xai` (display "xAI (Grok)") is the one canonical row** for xAI / Grok / SpaceXSI /
  SpaceXAI. `docs.x.ai` redirects to `docs.grok.com`, whose schema names the publisher
  "SpaceX Super Intelligence" (`spacexsi.com`) and lists `"SpaceXAI Docs"` and
  `"SpaceXSI Docs"` as alternate names; its documented base URL is
  `https://api.grok.com/v1` with `/responses`. Hutch currently configures
  `https://api.x.ai/v1`; keep the single `xai` id, verify the endpoint/Responses route
  with a test slice before changing base URLs, and never create a duplicate `SpaceXAI`
  or `SpaceXSI` provider. `grok_cli` / "Grok Build CLI" is a separate execution runtime
  id, not a provider.
- **`google` = Google Gemini.** No `gemini`/`google-ai` duplicate; `gemini_cli` is
  retired upstream in favour of `antigravity_cli` (separate runtime, personal OAuth
  refused by upstream).
- **`moonshot` = Moonshot AI (Kimi).** `kimi-coding` is a plan variant under terms review,
  not a new provider id. **`zai` = Z.AI / GLM** (coding plan restricted to named tools,
  OpenCode ACP only); **`xiaomi`/MiMo Token Plan** likewise stays ACP-only.
- **`opencode-go` (plan) is not `opencode` (Zen, pay-as-you-go).** Distinct billing and
  labels; do not collapse them into one row. **`minimax` and `minimax-portal`** are one
  provider family (portal/regional endpoint or account surface, not two providers).
- **`qwen`/DashScope** is one family; plan/OAuth and API key are auth variants.
  **`openai-codex`, `github-copilot`, `azure`, `bedrock`, `vertex`** are separate
  identities only when signing/auth differs, never folded into `openai`/`anthropic`.
- **Gateways** (`vercel`, `cloudflare`, `kilo`, `litellm`, `requesty`, `clawrouter`)
  become OpenAI-compatible catalog rows with their own billing/policy metadata; they
  never become a second router or gateway. **`claude` plan sign-in is prohibited**; use
  the `anthropic` API-key provider. Obsolete/ambient auth flows (Qwen local credential
  files, Anthropic setup-token/Claude CLI, Codex `~/.codex/auth.json`, Gemini
  Code Assist) are reference-only and must not be copied.

### 3.4 Media, search and service matrix

| Capability | Hutch working tree | Upstream references | Status / recommendation |
| --- | --- | --- | --- |
| Web search | OpenRouter `openrouter:web_search` (Exa), skill-gated, per-result cost, ZDR notice | OpenClaw Brave/Exa/Tavily/Perplexity/SearXNG/DuckDuckGo/xAI/Kimi/MiniMax; ZeroClaw master web-search modules | Partial; add provider-agnostic search adapter only after policy/cost contract; avoid AGPL embedding |
| Image input/vision | Native OpenAI/Anthropic/Responses + validated artifacts; model route fails closed without vision | OpenClaw media understanding; ZeroClaw multimodal | Supported (input); keep validation and artifact path |
| Image generation | Not in core; optional `mcp-image`/`minimax-mcp` presets | OpenClaw OpenAI/Google/fal/MiniMax/ComfyUI/DeepInfra/OpenRouter/LiteLLM/xAI/Vydra | Unsupported core / partial via MCP; no new native wrapper without Pay policy |
| Video editing/render | Local `hutch-media` FFmpeg/OTIO; no generation | OpenClaw Alibaba/BytePlus/ComfyUI/DeepInfra/fal/Google/kie/MiniMax/PixVerse/Runway/xAI/Qwen/Z.AI; ZeroClaw master `qwen_video` (input) | Local editing supported; generation unsupported/partial via MCP |
| Music | None | OpenClaw ComfyUI/fal/Google Lyria/MiniMax/OpenRouter | Unsupported; defer |
| Audio/voice | Local voice host supported; cloud unavailable | ZeroClaw master TTS (OpenAI/ElevenLabs/Google/Edge/Piper), transcription (Groq/OpenAI/Deepgram/AssemblyAI/Google/local Whisper); OpenClaw speech providers | Local supported; cloud unsupported; port later behind HttpTransport |
| Artifacts | `<app-data>/media/` artifact store, hash ids, MIME/size caps, EXIF strip | OpenClaw/ZeroClaw media blocks | Supported; keep raw bytes out of transcripts |

## 4. Figma design references and reviews

- File: `Hutch — Design Foundation`, key `lqUxHTLyVIWyqEMw2Fwo1G`; page `02 Desktop app`
  (`1:130`); section **`AM · Providers`** (`1127:65820`), section label
  `1127:65821`; saved agent version `2438253212994518325` (prior
  `2438253200266778246`); `00 Start here` index entry `1130:68948` ("AM · Providers")
  in card `409:24472`. Direct link:
  <https://www.figma.com/design/lqUxHTLyVIWyqEMw2Fwo1G/Hutch-%E2%80%94-Design-Foundation?node-id=1127-65820>.
- **Design coverage:** AM01 directory/category/search/capability filters; AM02 provider
  detail and connection methods; AM03 API-key connect dialog; AM04 OAuth/plan/prohibited
  sign-in routes; AM05 accounts/credential slots; AM06 model selection and live metadata;
  AM07 independent execution runtime; AM08 default model/per-assistant routing; AM09
  connection test/diagnostics; AM10 usage/billing/privacy; AM11 loading, empty, offline,
  disconnected, expired, unsupported, quota and failed states; L-AM01 light duplicate.
- Screens (dark unless noted) and spec strips:
  - `Desktop / AM01 Providers — directory, category navigation, search and capability filters` `1127:65825`; spec `1127:66187`.
  - `Desktop / AM02 Provider detail — OpenAI connection methods, models, capabilities and limits` `1127:66197`; spec `1127:66494`.
  - `Desktop / AM03 Connect with an API key — paste, test through the router, save to the keychain` `1127:66593`; dialog `1127:66776`; spec `1127:66796`.
  - `Desktop / AM04 Sign-in and plan connections — ChatGPT OAuth, plan keys and prohibited routes` `1128:66422`; spec `1128:66683`.
  - `Desktop / AM05 Accounts and credentials — one slot per provider and per-assistant keys` `1128:66693`; spec `1128:66960`.
  - `Desktop / AM06 Models — choose a model and read its live capabilities, metadata and pricing` `1129:66791`; spec `1129:67066`.
  - `Desktop / AM07 Execution runtime — choose what runs the work separately from model and authentication` `1129:67076`; spec `1129:67360`.
  - `Desktop / AM08 Routing — default model, per-assistant pins, role routes and visible fallbacks` `1129:67370`; spec `1129:67649`.
  - `Desktop / AM09 Connection test and diagnostics — one real call, plain failure causes and recovery` `1129:67659`; spec `1129:67922`.
  - `Desktop / AM10 Usage, billing and privacy — real spend, plan limits, ZDR limit and current capabilities` `1130:67759`; spec `1130:68060`.
  - `Desktop / AM11 Provider states — loading, empty, offline, disconnected, expired, unsupported, quota and failed` `1130:68070`; spec `1130:68344`.
  - `Desktop / L-AM01 Providers — directory, light` `1130:69518`; spec `1130:69657`.
- **Scripted review (2026-12-29):** 25 top-level frames (section label + 12 screens + 12
  spec strips), 0 findings after fixing the section label body text auto-resize
  `NONE → HEIGHT` (`1127:65824`): no `NONE` text in any screen/spec frame, 100% of own
  fills and strokes bound to variables, 100% of screen/spec text styles assigned, no
  child overflow, no sibling text overlap, radii on scale (`8, 10, 16, 999`); card rows,
  column alignment and section spacing were confirmed in the full-size visual pass. The 12 unstyled wordmark text nodes are
  component-owned inside the existing `Sidebar v2` instance; vector icon fills inside
  components are also component-owned.
- **Visual review:** every dark screen, the light duplicate and the spec strip were
  inspected at full size from `.agent/research/figma-shots/` (`am01`–`am11`, `light01`,
  `spec01`); card rows, wrap, status shape + word, header actions, dialog inset/footer
  and section layout read correctly. The file uses existing `Sidebar v2`, `Button`,
  `Status/Inline`, `Status/Pill`, color/spacing/radius variables and `type/*` styles. No
  unrelated application surface was redesigned and no frontend code changed.

## 5. Proposed architecture and data flows

**Single source of truth stays the existing router.** Add a read model and adapters around
it; do not add a second provider router or a Node/OpenClaw runtime.

```mermaid
flowchart LR
  subgraph Clients
    D[Desktop C1 UI]
    T[TUI C1 client]
    P[Phone / relay]
  end
  subgraph Daemon
    C1[Loopback channel + C1 routes]
    CAT[Provider catalog read model\ndirectory + subscriptions + runtimes + media]
    CRED[Credential / account store\nkeychain refs only]
    SET[Setup + OAuth + plan-key flows]
    ROUTER[Single provider router\nC4 records · routing · budget · ZDR]
    META[Live metadata fetcher\nmodels API + rate sheet + endpoint rates]
    EXEC[Execution adapters\ndirect HTTP · Responses proxy · ZeroClaw ACP · OpenCode ACP]
    POL[Policy + tools + artifacts]
    STORE[(Transcript store\nspend · receipts · routing records)]
  end
  subgraph Providers
    API[Hosted APIs / gateways]
    LOCAL[Ollama / LM Studio / loopback servers]
    CLI[OpenCode ACP / CLI runtimes]
    MCP[MCP media/search presets]
  end
  D --> C1
  T --> C1
  P --> C1
  C1 --> CAT
  C1 --> SET
  C1 --> ROUTER
  SET --> CRED
  CAT --> META
  ROUTER --> META
  ROUTER --> EXEC
  ROUTER --> POL
  EXEC --> API
  EXEC --> LOCAL
  EXEC --> CLI
  POL --> MCP
  ROUTER --> STORE
  CRED --> EXEC
```

```mermaid
sequenceDiagram
  participant U as Desktop/TUI
  participant CH as C1 setup route
  participant CR as Credential store
  participant M as Live metadata
  participant R as Router
  participant S as Transcript store
  U->>CH: POST /v1/setup/provider/key or subscription sign-in/plan key
  CH->>CR: store keychain:<service>/<provider> reference
  CH->>M: fetch provider models + rate/endpoint prices
  M-->>CH: live metadata or explicit refusal
  CH->>R: write C4 provider record + router choice
  CH->>R: one real test call through the router
  R->>S: routing, cost tick and test run records
  R-->>U: connected + redacted outcome; or restore prior key
```

**Key boundaries:** C4/C1 carry provider/account/model/runtime capability data and
references only; `CredentialStore` remains the only secret path; `Router` remains the only
arbitration point for cost/capability/ZDR/fallback; `Store` remains the only source for
spend/status; runtime choice is independent of model and auth; media/search tools pass
through `PolicyGate`/`ToolHost` and artifacts store.

## 6. Incremental implementation plan (each slice has explicit done checks)

| Slice | Builds | Acceptance criteria |
| --- | --- | --- |
| P0 Freshness & contract | Clean rebase on current `origin/main`; C4 v1.3/C1 v1.9 amendment for catalog, account profiles, runtime, diagnostics, media/voice/search capability fields | Envelope cites real HEAD; schema meta-validation; old C4/C1 records remain valid; no product code |
| P1 Provider catalog read model | `GET /v1/providers` directory/detail/category/capability filter data from existing directory/subscription/catalog/runtime/media, with counts and honest statuses | Tests cover 14/2/4 counts, empty/offline/failed/unavailable states, no keys in payload, capability filters match C4/live metadata |
| P2 Accounts & credential slots | Named provider/account profiles with metadata only, scope/expiry, remove/test routes; preserve `keychain:hutch/<provider>` allowlist and per-bot OpenRouter keys | Keychain allowlist tests; replace rollback; no secret in DB/log/transcript; file fallback 0600; concurrent refresh single-flight |
| P3 OAuth/plan sign-in expansion | Own OAuth clients; ChatGPT existing hardening; add only terms-cleared routes (device-code/PKCE); plan-cap parking with reset/upgrade path; never auto-prefer metered keys | PKCE/state/nonce/cancel/expiry/reuse tests; 429/5xx refresh rules; Claude prohibited still 403; plan cap parks and records reason |
| P4 Model selection & metadata UI/API | Live model browse/filter, capability flags, pricing source/freshness, explicit unknown; model detail | Live fetch + test refusal for missing price/limit; unknown renders null; per-model capability routing fails closed before spend |
| P5 Runtime registry | Runtime catalog (Hutch/ZeroClaw, OpenCode ACP, direct router), independent per-assistant selection, pinned hashes surfaced | Runtime change does not alter provider key/model; private/coding/persistent restrictions tested; config render round-trip |
| P6 Routing & per-assistant defaults | Default model, sticky pins, role routes, fallback chain preview, ZDR/off-peak flags, transcript record links | Same task runs on two providers by config; fallback visible; role validation rejects non-vision `vision_qc`; no hardcoded provider/model |
| P7 Diagnostics | Test-call endpoint + mapped errors (`provider_auth_missing`, `provider_key_refused`, `provider_unavailable`, `plan_usage_limit`, `vision_not_supported`, `route_prohibited`), metadata freshness, key limits | Failure fixtures for 401/403/404/408/429/5xx/timeout/offline/quota; secret redaction test; recovery action matches state |
| P8 Usage/billing/privacy | Plan usage windows, provider-side limits, reconciliation settle window, spend-route alignment, privacy/ZDR copy from actual flags | Store-only aggregation; unknown cost stays unknown; private ticks included as documented; no contradictory privacy copy |
| P9 Media/search adapters | Policy-gated MCP media/search first; optional Rust TTS/STT/search ports behind `HttpTransport`; artifact-only bytes | MIME/size/path tests, private-run no-cloud/no-artifact tests, per-call cost ticks, no raw base64 in transcript |
| P10 Upstream tracking | Weekly diff of ZeroClaw pinned commit vs HEAD plus OpenClaw/OpenCode releases | Report only, no binary/config change; upgrade requires new pin/hash/migration/tests |

Every slice runs `./scripts/check.sh` (format, lint, typecheck, unit tests, file/function
limits, dependency manifest) plus the slice-specific tests named above; contract slices
run schema meta-validation and must keep existing C1/C4 records valid; no slice adds a
Cargo dependency without a `docs/dependencies.md` entry; P1–P10 start only after P0 has a
clean rebased branch. Each slice's PR names the exact test files/commands and the
evidence tail in the task result.

## 7. Risks, restrictions and unresolved dependencies

- **Stale/dirty branch:** local HEAD is 184 commits behind remote and the working tree
  contains uncommitted creator work; implementation must not start until rebased/cleaned.
- **Upstream drift:** ZeroClaw 0.9.0 pin vs 0.9.1/HEAD changes provider crate deps and
  retires/adds CLI/gateway families; never silently upgrade, change binary hash, or render
  incompatible config (schema version 4).
- **Terms and identity:** ChatGPT plan eligibility/private-app approval is unresolved;
  Claude.ai plan sign-in is prohibited; `docs.x.ai` redirects to `docs.grok.com`, whose
  schema names the publisher "SpaceX Super Intelligence" (`spacexsi.com`) and lists
  "SpaceXAI Docs", "SpaceXSI Docs" and "xAI Docs" as alternate names, with documented base
  URL `https://api.grok.com/v1`. Hutch still configures `https://api.x.ai/v1`; keep one
  canonical `xai` id, never create a duplicate `SpaceXAI`/`SpaceXSI` provider, and verify
  the endpoint and Responses route before switching. Google Gemini OAuth pilot/Code Assist, Qwen
  ambient file OAuth, GitHub Copilot and MiniMax/Z.AI/Qwen/Kimi/Xiaomi plans need written
  terms classification. MiMo and GLM plan keys stay OpenCode-ACP-only unless confirmed
  otherwise.
- **OAuth clients:** never reuse ZeroClaw/OpenClaw client IDs (HUTCH-REBOOT-PLAN §10.4);
  register Hutch's own clients, preserve PKCE/state/nonce, and keep scopes minimal.
- **Secret handling:** only keychain/env refs in records; allowlist prevents cross-family
  slot reads; no raw key in logs/transcripts/evidence; local file fallback only 0600/0700;
  any new account slot needs allowlist + redaction + tests.
- **C4/C1 gaps:** canonical aliases/effort/parallel/content/off-peak/runtime/media and
  account-profile shapes are not yet contracted; adding them is an amendment, not a
  screen-only change. Anthropic ACP proxy remains fail-closed until translation is built.
- **Provider reliability:** live metadata/rate-sheet outage must fail closed with unknown
  costs; OpenRouter usage is eventually consistent (S0.4); plan usage endpoints can
  change; provider lists can be region/gated.
- **Media/search risk:** current core lacks native image/video/audio/music generation;
  don't imply otherwise. MCP media is optional and policy-gated. ZeroClaw master media
  modules are Apache-2.0 but depend on reqwest/tokio; port only behind existing transport.
  FFmpeg GPL/LGPL, SearXNG AGPL-3.0 and model weights/models.dev data need license
  notices and legal review.
- **Dependency/footprint rule:** adding `reqwest`, `tokio`, `tokio-tungstenite` or other
  upstream crates to `hutch-daemon` would break the current zero-extra-dependency daemon
  posture; keep the hand-written transport or approve a dependency slice separately.

## Sources inspected

Workspace: `AGENTS.md`, `BUILD-PLAN.md`, `HUTCH-REBOOT-PLAN.md`,
`AUTONOMOUS_CREATOR_ADR.md`, `docs/dependencies.md`, `contracts/c1-client-api.*`,
`contracts/c4-provider-capability.*`, `contracts/c5-design-tokens.*`,
`daemon/src/provider/**`, `daemon/src/subscription/**`, `daemon/src/setup/**`,
`daemon/src/channel/{setup,setup_keys,provider,subscription}.rs`,
`daemon/src/voice/**`, `daemon/src/media/**`, `daemon/src/websearch/**`,
`daemon/src/mcp/**`, `daemon/src/supervisor/pin.rs`,
`clients/desktop/src-tauri/src/{provider_catalog,provider_setup,settings_providers,local_models}.rs`,
`clients/tui/src/{ui,app,work,api*.rs}`, `docs/providers/README.md`,
`docs/subscriptions/README.md`.
Upstream: `zeroclaw-labs/zeroclaw` pin `6c78ba5` + HEAD `63a01b2` (trees, provider crate,
docs); `openclaw/openclaw` snapshot `3ac1c54` (+ re-check HEAD `48c9e68`,
`v2026.12.24-beta.3`; provider/media/auth docs and source trees); OpenCode, ACP,
models.dev, LiteLLM, local servers and licenses checked via GitHub raw licenses/metadata;
official provider documentation URLs listed in §3.1 verified HTTP 200 on 2026-12-29;
`docs.x.ai` → `docs.grok.com` alias, schema alternate names and `api.grok.com/v1`
verified directly. Figma: existing file `lqUxHTLyVIWyqEMw2Fwo1G`, page `02 Desktop app`,
section `AM · Providers` (`1127:65820`) and Start here index (`1130:68948`) inspected and
scripted-reviewed through Figma MCP; saved version `2438253212994518325`.
