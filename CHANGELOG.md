# CHANGELOG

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
