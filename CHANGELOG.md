# CHANGELOG

- AUTO_PHASE2: Autonomous Agent Pivot Phase 2 — progressive-disclosure Skills runtime (workspace `./.hutch/skills/`, `~/.hutch/skills/`, app-data and built-in skill discovery; `SKILL.md` frontmatter `triggers`/`required_mcps`/`preferred_capabilities`/`autonomy_defaults`; loader-enforced draft caps, symlink/path rejection and on-demand file reads; compact 20-entry/4 KiB prompt catalog, `skill_use`/`skill_read` activation and reference budgets, persisted enable/disable and reload; `/v1/skills` lifecycle routes, CLI, Desktop Tauri commands and TUI `/skills`), lazy-supervised MCP registry (stdio + Streamable HTTP/SSE transports, on-demand spawn, schema cache, condvar idle reap, cancel/shutdown/Drop process-group teardown, allowlisted `mcp_credential` secret injection with log/result redaction, permission tiers mapping external publish to approval, image/audio/resource content blocks and workspace artifacts, `/v1/mcp/*` routes), curated GitHub MCP presets (ffmpeg-skill, MakeMyClip, video-analyzer, Yutu, ig-mcp, TikTok publisher, mcp-image, MiniMax) plus zero-auth `local-dry-run` `export_bundle`/`dry_run_publish` fallback server, and integration tests plus `docs/creator-skills-mcp.md`.
- AUTO_PHASE1: Autonomous Creator Pivot Phase 1 — explicit model capability registry (`supports_vision`, `supports_tool_image_results`, `supports_parallel_tool_calls`, `supports_responses_api`, `supports_persistent_mode`, `reasoning_effort_schema`, `context_window`, `supports_prompt_caching`, optional `off_peak_window`) exposed on `/v1/models`; first-class `deepseek-flash` / `deepseek-v4.1-flash-1214` presets and defaults across direct DeepSeek and OpenRouter; normalized effort aliases (`fast|balanced|deep|max` plus 1–100 slider) translated to DeepSeek integer `reasoning_effort`, OpenAI discrete tiers, OpenRouter `reasoning.effort` and Anthropic thinking budgets with fail-before-spend validation; multimodal tool/MCP image results (`ContentBlock`, MCP `image`/`resource` parsing, local media artifact loading under `<app-data>/media`, JPEG EXIF stripping, MIME/dimension/byte/count caps, data-URI native formatting for OpenAI/Anthropic/Responses/DeepSeek/OpenRouter) plus history preservation/collapse markers; parallel tool-call capability policy, serialized-call normalization and one-shot proxy retry with visible `tool.parallel_degraded`; per-role router overrides (`default_agent`, `vision_qc`, `voice_fast`, `background_routine`), `vision_not_supported` fail-closed routing/automatic vision role routing; optional `prefer_off_peak` off-peak policy with DST-safe timezone windows and spend-cap bounded routing; new unit and mock-HTTP integration tests (`multi_model` suite) and README/PLAN docs.
- CREATOR_PHASE4: Creator & Video Mode Phase 4 — measured real release-binaries video benchmarks (probe, silence-cut, lossless trim, caption burn-in, 1080p/vertical CPU vs NVENC) and `/healthz` under active render, Desktop warm boot/idle RAM and TUI first-frame/idle 0 req/s regression receipts; hardened corrupt/unsupported media (422 `unsupported_media`), packet-level VFR detection with CFR/audio resync, configurable `scratch_dir`/`HUTCH_MEDIA_SCRATCH_DIR` with disk-full `disk_full` 507 handling without retries, bounded sync/verify subprocesses and cancellation, pre-publish OAuth token refresh with transient failure kept retryable, `Retry-After` header backoff for 429/5xx publisher responses, and DST-safe daily workflow slots plus local-midnight auto-publish caps; audited security (argv-only media, workspace-confined paths, token scrubbing, approval gate) and licenses (19 direct crates plus media/voice/protocol notices), removed scratch `CREATOR_STUDIO_ADR.md`, and synced READMEs for Video Editing, Content Planning/Social Scheduling setup and keybindings.
- CREATOR_PHASE2: Creator & Video Mode Track B Phase 2 — local-first content plans, campaigns and scheduled posts under `<app-data>/studio/plans/` with multi-platform variant derivation from one source asset, per-platform constraint validation (YouTube long/Short, Instagram Reels/Carousel, TikTok Video/Carousel, X/LinkedIn/Bluesky), Hutch-native `SocialPublisher` trait with direct-REST YouTube Data API v3 (resumable upload, 308 recovery, publishAt), Instagram Graph Content Publishing (container polling) and TikTok Content Posting API v2 (creator_info preflight, Inbox default, chunked upload, atomic refresh rotation), plus built-in DryRun and Export Bundle adapters; strict hash-bound approval gate (explicit approval or user-configured auto-publish rule), persistent idempotency ledger with exponential backoff, `SlotFamily::PlatformTokens` + `SecretKind::Platform` secret storage/scrubbing, Routines condvar-scheduled dispatch with configurable missed-schedule prompt/grace handling, 25 structured `studio_*` agent tools with four built-in creator workflow presets, component-first Figma design (`M · Creator studio`) reviewed and implemented as Desktop Routines > Content calendar, and unit/integration/live smoke proof (`scripts/creator_phase2_smoke.py`).

- FEAT_PHASE5: End-to-end QA, code review and merge-readiness handoff — live
  Desktop HTML-preview webview proof and Screen-reader Auto/On/Off proof,
  cross-feature Persistent-to-Markdown/JSON export integration test with
  secret-scrub checks, cancellation hardening (Persistent registry cleanup,
  cancelled error-path mapping, non-blocking verification pipe drain), Desktop
  preview in-flight token cleanup, README sync for all four features and
  removal of the temporary feature spec.
## 2026-12-24

- FEAT_PHASE1: Persistent mode on Responses API models — capability registry
  (`execution_modes`, verified `responses_api`) and live OpenAI Responses probe
  gating, Responses adapter with `previous_response_id`/stateless chaining and
  SSE translation, supervisor verification/continuation loop with step, spend
  and deadline guardrails plus cancellation, durable `persistent.step` /
  `verification.check` events, Desktop and TUI model/run surfacing, workspace
  confinement for verification commands, and a reviewed Figma components board
  with consistent design-system tag radius.
- VOICE_PHASE1: Core real-time local-first voice engine and daemon service —
  pinned `hutch-voice` crate behind Hutch-native engine/audio/AEC/VAD traits
  (`sherpa-onnx` 2.0.4, `earshot` 2.0.0, `cpal` 0.18.2, `rubato` 5.1.1,
  `decibri-aec` 0.2.0 with notices/license manifest), lazy daemon-supervised
  host lifecycle, full-duplex capture/playback with VAD barge-in and epoch
  cancellation, sentence-chunked streaming TTS, bearer-gated `/v1/voice/*`
  routes and SSE state/transcript/level/model events, explicit model install
  with SHA-256 verification, and live daemon smoke proof.
- VOICE_PHASE2: Desktop and TUI real-time Voice Mode UX on the daemon voice
  service — component-first Figma design (standardized radii/icons), SSE-driven
  live panel and Settings > Voice, composer quick dictation/hands-free entry,
  TUI keyboard controls and compact voice bar, and live daemon↔Desktop/TUI E2E
  proof covering mute, barge-in, device selection, push-to-talk and graceful
  no-model/no-microphone errors.