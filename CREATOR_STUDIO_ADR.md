# Hutch Creator & Video Mode — Architecture Decision Record (Phase 0: YouTube, Instagram, TikTok)

Status: **Phase 0 approved (2026-12-24) — ready for Phase 1 implementation**  
Date: **2026-12-24**  
Target platforms: **YouTube (Long-Form 16:9 + Shorts 9:16)**, **Instagram (Reels 9:16 + Carousels)**, **TikTok (9:16 Video + Photo Carousels)**  
Scope: Read-only audit of Hutch's existing codebase, two-track GitHub research (video engine + publishing adapters), unified architecture, risk register, and phased roadmap. **No application source code was modified, no packages were installed, and nothing was committed.**

Upstream metadata (stars, SPDX licenses, archive status, last push) was queried via the GitHub REST API (`gh api`) on **2026-12-24 UTC** alongside platform API documentation checks. Re-verify tags, hashes, and platform API rules before pinning or implementing.

---

## 0. Executive Summary

Hutch already contains a substantial working video foundation in `media/` (`hutch-media`, 27 `.rs` files, ~5,060 LOC) and `daemon/src/media/` (16 `.rs` files, ~5,075 LOC) plus `/v1/media/*` HTTP/SSE routes (`daemon/src/channel/media.rs`, 375 LOC). Rather than starting from scratch or adopting heavy Docker/Postgres/Redis monoliths, Creator & Video Mode should harden and extend those existing foundations for **video editing (primary)**, **content creation**, **planning**, and **social scheduling** across **YouTube, Instagram, and TikTok**:

- **Primary Track A (Video Editing Engine & Dual-Format Pipeline):** Keep and expand **`hutch-media`** driving a pinned **`FFmpeg n9.1`** binary via argv-only `std::process::Command` subprocesses, **`OpenTimelineIO v0.18.0`** JSON interchange subset, **`whisper.cpp v1.9.6`** word-level timestamps (with optional future model sharing with `hutch-voice`'s `sherpa-onnx`), **`libass 0.17.5`** animated word-highlight ASS captions with platform UI safe zones, native silence/dead-air cutting modeled on **`WyattBlue/auto-editor`** (`Unlicense`), GOP-boundary smart-cut modeled on **`skeskinen/smartcut`** (`MIT`), LGPL/patent-cleared CPU encoders (**`libsvtav1`**, **`librav1e`**, **`libvpx-vp9`**) paired with HW accel + deterministic CPU fallback, and Phase 2 ONNX YuNet (`opencv/opencv_zoo`) + `pykeio/ort` smart 16:9 → 9:16 active-speaker reframing.
- **Primary Track B (YouTube, Instagram & TikTok Publishing Adapters):** Build first-party, stateless Rust **`hutch-publish`** adapters behind a single `PlatformAdapter` trait running natively on Hutch's daemon, **`Routines` scheduler** (`daemon/src/scheduler/runner.rs`), **`ActionClass::Send` policy gate** (`policy/src/targets.rs:166-181`), **`CredentialStore` + `SecretScrubber`**, and **`daemon/src/subscription/oauth.rs` + `flow.rs` loopback PKCE pattern**. Reject AGPL/heavy server stacks (`Postiz`, `Mixpost`), unofficial scrapers (`instagrapi`, `tiktok-uploader`), and SaaS wrappers (`Upload-Post`, `simplified-cli`). Add a zero-cloud **`Export Bundle`** fallback for offline/manual/unaudited posting and optional BYO R2/S3 presigned ephemeral staging for Instagram and TikTok photo-carousel `PULL_FROM_URL` fetches.
- **Immediate Pre-requisite (Slice 1A):** Remediate the verified `scripts/check_limits.py` debt inside `daemon/src/media/` and `media/tests/render.rs` (**6 files > 400 lines, 22 functions > 60 lines**), upgrade `daemon/src/media/host.rs` from one-shot process spawning to a lazy persistent idle-timeout stdio worker with cached capability probes, and add VFR detection + CFR normalization.

---

## 1. Audit of Hutch's Existing Capabilities

All findings below were verified directly against the working tree on `2026-12-24`.

### 1.1 Daemon Core, Media Engine, SSE & Background Jobs

| Component | Verified Evidence in Tree | Current Capabilities | Gaps / Debt for Creator Mode |
|---|---|---|---|
| **Lean Safe-Rust Daemon** | `Cargo.toml:24` (`unsafe_code = "forbid"`), `daemon/Cargo.toml`, `daemon/src/json/` | Zero-async-runtime std daemon, hand-written JSON, single active chat run slot (`daemon/src/channel/run.rs`) isolated from background jobs. | Keep FFmpeg/media/model/social machinery out of the daemon binary; keep `hutch-media` as a supervised child process. |
| **HTTP + SSE Bus** | `daemon/src/channel/routes.rs:82`, `daemon/src/channel/media.rs` (375 LOC) | Bearer-gated loopback `/v1/media/{status,capabilities,tools,probe,analyze,verify,thumbnail,otio/import,projects,projects/{id}/{otio,ops,undo,render},jobs,jobs/{id}/{cancel,verify,events},events}`. | No `/v1/studio/*` routes yet for Content Plans, Brand Kits, Connected Social Accounts, or `Export Bundle`. |
| **`daemon/src/media/` Service** | 16 `.rs` files, ~5,075 LOC (`config.rs`, `events.rs`, `host.rs`, `jobs.rs`, `jobs/submit.rs`, `mod.rs`, `ops.rs`, `ops/cut.rs`, `ops/words.rs`, `project.rs`, `runner.rs`, `service.rs`, `service/projects.rs`, `tools.rs`, `util.rs`, `validate.rs`) | `MediaService` with `MediaConfig` (`max_jobs=1`, `queue_limit=16`, `timeout_ms=600_000`, `no_progress_timeout_ms=120_000`, `hw=auto`, `stream_copy=auto`); bounded in-memory `EventLog` (`HISTORY_LIMIT=256`, replay via `after` / `Last-Event-ID`, 15 s keep-alive); `HostControl` cancel (`750ms` grace → `kill_now`) + `Watchdog`; **12 typed agent tools** (`media_probe`, `media_analyze`, `media_project_create`, `media_project_get`, `media_timeline_apply`, `media_timeline_undo`, `media_render_preview`, `media_render_final`, `media_job_status`, `media_job_cancel`, `media_verify`, `media_thumbnail`); **10 non-destructive timeline ops** (`trim_clip`, `split_clip`, `delete_clip`, `insert_clip`, `reorder_clips`, `set_reframe`, `set_audio`, `set_captions`, `set_canvas`, `remove_silence`). | `host.rs` uses **one-shot process spawn per RPC** (no persistent idle-timeout worker or cached capability probe). Exceeds `scripts/check_limits.py` (see §1.4). |
| **`hutch-media` Engine (`media/`)** | 27 `.rs` files, ~5,060 LOC, `media/Cargo.toml`, `media/upstream.lock.json`, `media/THIRD_PARTY_NOTICES.md`, `media/licenses/` | Zero extra crates beyond workspace `serde`, `serde_json`, `sha2`. Pinned `FFmpeg n9.1`, `OpenTimelineIO v0.18.0`, `whisper.cpp v1.9.6`, `auto-editor 31.13.0`, `libass 0.17.5`. `Project` v1.0.0 schema with integer microsecond timing (`media/src/project.rs`). `asset_supports_audio` **already accepts standalone `audio` assets** (`media/src/project/validate/tracks.rs:143-148`). OTIO round-trip, `probe`/`analyze`/`verify`/`thumbnail`/`render`, single-clip stream-copy, overlay + `sidechaincompress` ducking, single-pass `loudnorm`, `whisper.cpp` CLI parsing, `libass` burn-in, HW accel (`nvenc`/`qsv`/`vaapi`/`videotoolbox`) + CPU fallback. | `speed != "1/1"` and `reframe.mode != "center"` rejected (`tracks.rs:178-215`). Single-clip-only stream-copy; single-pass `loudnorm` (needs two-pass linear `-14 LUFS`); static-only ASS captions (no `\kf` word highlighting or 9:16 safe zones); no VFR detection/CFR normalization; no platform presets (`youtube_long`, `youtube_short`, `instagram_reel`, `tiktok`). |

### 1.2 Scheduler, Local Storage, Policy & Secret / OAuth Handling

| Capability | Verified Evidence in Tree | Reuse Plan for Creator Mode |
|---|---|---|
| **`Routines` Scheduler** | `daemon/src/scheduler/runner.rs` (`TICK_INTERVAL = 1s`, `MAX_MISSED = 10_000`, `timezone.rs`, `pause_gate.rs`, `records.rs`) | Add a deterministic studio publish-due check and daily proactive token-refresh check (Instagram 60-day refresh, TikTok 24h access refresh) inside the existing 1 s tick — **zero new idle timers or poll loops**. |
| **Append-Only Transcript Store** | `daemon/src/store/mod.rs`, `daemon/src/versions.rs` (C3 `1.5.0`, C4 `1.2.0`) | Store media/plan/publish lifecycle events in C3 store (`hutch:media` / `hutch:studio`); derive every UI count/status from the store, never cached separately. |
| **Policy Gate** | `policy/src/targets.rs:166-181` (`send_outcome`) | Unconditionally parks every new `ActionClass::Send` without an existing `Thread` — standing rules cannot auto-approve publishing. Bind each publish approval to `(post_id, content_hash, account_id, scheduled_for)`. |
| **Secret Storage & Scrubbing** | `daemon/src/provider/credentials/allowlist.rs` (13 named ops across 5 `SlotFamily` variants: `ProviderKey`, `PlanKey`, `ChatGptTokens`, `FcmCredential`, `ChannelCredential`); `daemon/src/scrub/saved.rs` (5 `SecretKind` variants) | Add `SlotFamily::PlatformTokens` (`platform_tokens.{resolve,store,remove,present}`) and `SecretKind::Platform` so YouTube/Instagram/TikTok OAuth tokens live in OS keychain (or 0600 file fallback) and are fail-closed scrubbed from logs, transcripts, and errors. |
| **Loopback PKCE OAuth2** | `daemon/src/subscription/oauth.rs` + `flow.rs` (`TERMINAL_REFRESH` classification, never echoing provider `error_description`) | Reuse the exact pure-Rust loopback PKCE + single-attempt + `reauth_required` state machine for Google/YouTube, Meta/Instagram, and TikTok OAuth2. |

### 1.3 Files Workspace, Desktop & TUI Surfaces

- **Desktop (`clients/desktop`):** `clients/desktop/web/src/shell/layout.js` defines the 5 primary nav items (`Feed`, `Activity`, `Assistants`, `Routines`, `Files`) plus `Settings`. `clients/desktop/web/src/shell/views/files.js` displays workspace deliverables.
- **Sandboxed Loopback Preview (`clients/desktop/src-tauri/src/preview/`):** Already provides a 128-bit random token loopback server with strict path/symlink confinement and `media-src 'self' data: blob:` CSP (`mime.rs:39`). **Gap:** `mime.rs` lacks video/audio/VTT MIME entries (`.mp4`, `.mov`, `.webm`, `.m4a`, `.mp3`, `.wav`, `.vtt`) and HTTP `Range` (`206 Partial Content`) chunked disk streaming for timeline scrubbing.
- **TUI (`clients/tui/src/ui/mod.rs`):** Screens exist for `Feed`, `Activity`, `Assistants`, `Routines`, `Files`, `Settings`, `RunDetail`, etc., ready to mirror read-only project/schedule/job/approval state.

### 1.4 `scripts/check_limits.py` Audit (Verified Violations to Fix in Slice 1A)

`scripts/check_limits.py` enforces **400 lines/file**, **60 lines/function** (Rust), and no unfinished markers. The following existing violations must be remediated before adding new Creator features:

- **6 files exceeding 400 lines:**
  1. `media/tests/render.rs` — 441 lines
  2. `daemon/src/media/jobs.rs` — 633 lines
  3. `daemon/src/media/ops.rs` — 549 lines
  4. `daemon/src/media/runner.rs` — 444 lines
  5. `daemon/src/media/service.rs` — 440 lines
  6. `daemon/src/media/validate.rs` — 580 lines
- **22 functions exceeding 60 lines:**
  - `media/tests/render.rs`: L27 (78), L107 (111), L220 (93), L332 (91)
  - `daemon/src/media/config.rs`: `load` L50 (97)
  - `daemon/src/media/host.rs`: `one_shot` L65 (86)
  - `daemon/src/media/jobs/submit.rs`: `submit_render` L20 (174), `build_options` L234 (84)
  - `daemon/src/media/jobs.rs`: `finish_job` L397 (111)
  - `daemon/src/media/mod.rs`: `shutdown` L108 (71)
  - `daemon/src/media/ops/cut.rs`: `ripple_remove_range` L9 (66)
  - `daemon/src/media/ops.rs`: `op_insert_clip` L138 (68)
  - `daemon/src/media/runner.rs`: `run_render_job` L182 (134)
  - `daemon/src/media/service/projects.rs`: `create_project` L22 (87), `detect_timeline_silences` L134 (76), `build_asset` L248 (61)
  - `daemon/src/media/service.rs`: `status` L68 (75), `verify_path` L211 (78)
  - `daemon/src/media/tools.rs`: `list` L10 (186), `call` L197 (69)
  - `daemon/src/media/util.rs`: `safe_relative_file` L177 (64)
  - `daemon/src/media/validate.rs`: `validate_tracks` L213 (79)

*(Note: `media/src/` itself already passes `check_limits.py` — all 400+/60+ items in `media/` are confined to `media/tests/render.rs`.)*

---

## 2. Track A — Video Editing Engine & Dual-Format Pipeline (16:9 + 9:16)

Scores are **1–5** (5 = best). GitHub snapshots verified via `gh api` on **2026-12-24 UTC**.

### 2.1 A1 — Core Non-Destructive Timeline & Rendering Engines

| Candidate | GitHub URL | Stars / Last Push | SPDX License & Flags | Perf / Footprint | Agent Ergonomics | Hutch Fit | License Safety | Verdict |
|---|---|---|---|---:|---:|---:|---:|---|
| **FFmpeg** (`n9.1` pinned) | https://github.com/FFmpeg/FFmpeg | 70,313★ / `2026-12-24` | `LGPL-2.1-or-later` core (**FLAG:** `GPL-2.0-or-later` if `--enable-gpl` / `libx264`/`libx265`) | 5 | 5 (via typed JSON→argv) | 5 | 4 (LGPL dist) | **PRIMARY (already integrated).** Keep pure `Command` argv subprocess; ship LGPL build for distribution. |
| **OpenTimelineIO** (`v0.18.0` pinned) | https://github.com/AcademySoftwareFoundation/OpenTimelineIO | 2,185★ / `2026-12-18` | `Apache-2.0` | 5 | 5 | 5 | 5 | **PRIMARY timeline interchange schema** (already mapped in `media/src/otio.rs`). |
| **MLT Framework** (`melt`) | https://github.com/mltframework/mlt | 1,905★ / `2026-12-23` | `LGPL-2.1` core (**FLAG:** mixed plugin module licenses) | 4 | 3 (XML profiles) | 3 | 4 | **Runner-up** only if FFmpeg `filter_complex` hits multi-track compositing limits. |
| **Rust FFmpeg bindings** (`rsmpeg`, `ez-ffmpeg`, `ffmpeg-next`) | https://github.com/larksuite/rsmpeg · https://github.com/YeautyYE/ez-ffmpeg · https://github.com/zmwangx/rust-ffmpeg | 882★ (`2026-12-11`) · 374★ (`2026-12-21`) · 2,048★ (`2026-12-10`) | `MIT` · `Apache-2.0` (`MIT OR Apache-2.0 OR MPL-2.0` crate) · **FLAG: `WTFPL`** (maintenance mode) | 5 | 3 (internal API only) | 2 (`unsafe_code = "forbid"`, ABI pinning) | 3–5 | **Defer to Phase 2+ optional.** Subprocess `hutch-media` isolates crashes and avoids cross-OS `libav*` ABI packaging. |
| **GStreamer** (`ges-launch`) | https://github.com/GStreamer/gstreamer | 3,400★ / `2026-12-24` | `LGPL-2.1-or-later` core (**FLAG:** `gst-plugins-ugly`/`bad` GPL/patent mix) | 3 | 2 | 2 | 3 | **Reject** for local file NLE (heavy GLib/plugin graph; suited to live pipelines). |
| **Remotion** | https://github.com/remotion-dev/remotion | 81,267★ / `2026-12-24` | **FLAG: Custom non-OSI Remotion License** (company license required if >3 employees) | 2 (Chromium RAM/cold start) | 4 (React) | 1 | 1 | **Reject.** Non-OSI license trap + heavy Node/Chromium footprint. |
| **Revideo** | https://github.com/midrender/revideo | 4,310★ / `2026-07-15` | `MIT` | 2 (headless browser) | 4 (TS animation) | 2 | 5 | **Optional Phase 3+ title-card / motion-graphics plugin only** (never primary footage engine). |

### 2.2 A2 — Short-Form & Creator Automation Tools

| Candidate | GitHub URL | Stars / Last Push | SPDX License & Flags | Perf / Footprint | Agent Ergonomics | Hutch Fit | License Safety | Verdict |
|---|---|---|---|---:|---:|---:|---:|---|
| **auto-editor** (`31.13.0` pinned) | https://github.com/WyattBlue/auto-editor | 6,587★ / `2026-12-23` | `Unlicense` | 5 | 5 | 5 | 5 | **PRIMARY heuristic reference** for silence/dead-air & motion cutting (`propose_cuts` natively in `hutch-media`, zero Nim runtime). |
| **whisper.cpp** (`v1.9.6` pinned) vs `whisper-rs` vs `sherpa-onnx` | https://github.com/ggml-org/whisper.cpp · https://github.com/tazz4843/whisper-rs · https://github.com/k2-fsa/sherpa-onnx | 56,418★ (`2026-12-11`) · 941★ (**archived** `2025-07-30`) · 16,852★ (`2026-12-23`) | `MIT` · `Unlicense` (**FLAG: GitHub archived**, moved to Codeberg) · `Apache-2.0` | 4 | 5 (word-level JSON) | 5 | 5 | **PRIMARY word-timestamp engine: `whisper.cpp` CLI** (already wired in `media/src/analyze/whisper.rs`). Avoid archived `whisper-rs` GitHub repo; evaluate sharing `hutch-voice`'s `sherpa-onnx` models to prevent duplicate 500 MB+ downloads. |
| **smartcut** vs **lossless-cut** | https://github.com/skeskinen/smartcut · https://github.com/mifi/lossless-cut | 286★ (`2026-02-17`) · 47,512★ (`2026-12-16`) | `MIT` · **FLAG: `GPL-2.0`** | 5 (edge-GOP re-encode only) | 4 | 5 | 5 (smartcut) / 1 (lossless-cut) | **Adopt `skeskinen/smartcut` GOP-boundary algorithm natively in Rust/FFmpeg.** Reject `lossless-cut` code reuse. |
| **PySceneDetect** | https://github.com/Breakthrough/PySceneDetect | 5,882★ / `2026-12-23` | `BSD-3-Clause` | 3 (Python/OpenCV) | 4 | 2 | 5 | **Reference only.** Native FFmpeg `select='gt(scene,...)'` / `scdet` is already wired in `media/src/analyze.rs` with zero Python. |
| **Smart 16:9→9:16 Reframing** (`opencv_zoo` YuNet + `pykeio/ort` vs `mediapipe` vs `pyautoflip` / `auto-vertical-reframe` / `Autocrop-vertical`) | https://github.com/opencv/opencv_zoo · https://github.com/pykeio/ort · https://github.com/google-ai-edge/mediapipe · https://github.com/AhmedHisham1/pyautoflip · https://github.com/KazKozDev/auto-vertical-reframe · https://github.com/kamilstanuch/Autocrop-vertical | 1,197★ (`2026-10-20`) · 2,666★ (`2026-12-24`) · 38,313★ (`2026-12-24`) · 24★ (`2026-11-15`) · 33★ (`2026-10-04`) · 485★ (`2026-02-15`) | `Apache-2.0` · `Apache-2.0` · `Apache-2.0` · `MIT` · `MIT` · **FLAG: `NONE` (all rights reserved)** | 4 (ONNX Rust) / 2 (Python) | 4 | 5 (`ort` zero-Python) | 5 / **1 (Autocrop-vertical)** | **PRIMARY Phase 2 reframing:** `opencv_zoo` YuNet ONNX + `pykeio/ort` + lip/audio energy active-speaker score → smooth keyframed `Reframe` track. Reject `Autocrop-vertical` code reuse. `pyautoflip`/`auto-vertical-reframe` are algorithm references only. |
| **libass** (`0.17.5` pinned) | https://github.com/libass/libass | 1,231★ / `2026-12-20` | `ISC` | 5 | 5 (ASS v4.00+ `\kf`) | 5 | 5 | **PRIMARY animated caption renderer** inside FFmpeg `subtitles` filter. Expand `media/src/captions.rs` with word-highlight/karaoke styles & safe zones. |
| **Loudness & Thumbnails** | Built-in FFmpeg (`loudnorm`, `ebur128`, `thumbnail`) | Bundled with `n9.1` | `LGPL-2.1-or-later` | 5 | 5 | 5 | 5 | **PRIMARY.** Upgrade single-pass `loudnorm` to two-pass linear (`-14 LUFS`, `-1.0 dBTP`, `LRA=11`) and keep `ebur128` verification. |
| **LGPL CPU Encoders & Builds** (`SVT-AV1`, `rav1e`, `FFmpeg-Builds`) | https://github.com/AOMediaCodec/SVT-AV1 · https://github.com/xiph/rav1e · https://github.com/FFmpeg-Builds/FFmpeg-Builds | 159★ (`2026-12-18`) · 4,179★ (`2026-12-18`) · 12,203★ (`2026-12-23`) | `BSD-3-Clause-Clear` + AOM Patent 1.0 · `BSD-2-Clause` + AOM Patent 1.0 · `MIT` | 4 | 5 | 5 | 5 | **PRIMARY distributed LGPL build stack** (`--disable-gpl`, pairing HW accel with `libsvtav1`/`librav1e`/`libvpx-vp9`). |

### 2.3 Hardware Acceleration & Deterministic CPU Fallback

| Backend | OS | Encoders | Requirements | Fallback Behavior |
|---|---|---|---|---|
| **NVENC** | Linux / Windows | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` | NVIDIA GPU + driver | On probe failure or failed `ffprobe` output check, retry deterministically on CPU with recorded `fallback_reason`. |
| **VAAPI** | Linux | `h264_vaapi`, `hevc_vaapi` | `/dev/dri/renderD128` + Mesa/Intel/AMD VA driver | Auto-inserts `format=nv12,hwupload`; falls back to CPU on missing device or driver error. |
| **QuickSync (QSV)** | Linux / Windows | `h264_qsv`, `hevc_qsv` | Intel iGPU/Arc + Media SDK / oneVPL | Deterministic CPU fallback. |
| **VideoToolbox** | macOS | `h264_videotoolbox`, `hevc_videotoolbox` | Apple Silicon / Intel Mac | Deterministic CPU fallback. |
| **AMF** | Windows | `h264_amf`, `hevc_amf` | AMD GPU + AMF runtime | Deterministic CPU fallback. |
| **CPU Fallback** | All | **LGPL dist:** `libsvtav1`, `libvpx-vp9`, `libopenh264` · **Operator GPL build only:** `libx264` | None (zero GPU needed) | Final guaranteed tier; never bundles GPL `libx264`/`libx265`. |

Capability probing runs **once per `(ffmpeg_path, mtime, size, sha256)`** inside the persistent `hutch-media` worker (eliminating repeated `-version`/`-encoders`/`-hwaccels` spawns). Idle RAM/CPU is **zero** once the worker exits after its idle timeout.

---

## 3. Track B — YouTube, Instagram & TikTok Publishing Adapters (No Heavy Server Stacks)

**Hard constraint satisfied:** Zero Docker, PostgreSQL, Redis, Temporal, PHP, or Node server stacks. All adapters are stateless Rust HTTP modules executed natively inside Hutch's daemon on the existing `Routines` tick and `ActionClass::Send` approval gate.

### 3.1 Candidate Comparison Matrix

| Candidate | GitHub URL | Stars / Last Push | SPDX License & Flags | Perf / Footprint | Agent Ergonomics | Hutch Fit | License Safety | Verdict |
|---|---|---|---|---:|---:|---:|---:|---|
| **`porjo/youtubeuploader`** | https://github.com/porjo/youtubeuploader | 903★ / `2026-12-15` | `Apache-2.0` (Go) | 5 | 4 | 4 | 5 | **PRIMARY YouTube protocol reference** (resumable chunked upload, `308` recovery, `publishAt`, thumbnail, rate limiting). Port pattern to stateless Rust. |
| **`Byron/google-apis-rs`** (`google-youtube3`) | https://github.com/Byron/google-apis-rs | 1,139★ / `2026-10-17` | `MIT` (Rust, repo `NOASSERTION` due to dual license file) | 3 (large generated crate graph) | 4 | 3 | 5 | **Secondary / Optional.** Thin direct REST avoids bloating Hutch's dependency tree (`docs/dependencies.md`). |
| **`tokland/youtube-upload`** | https://github.com/tokland/youtube-upload | 2,191★ / `2024-04-25` | **FLAG: `NONE` on GitHub (legacy `GPL-3.0`)** | 3 (Python) | 3 | 1 | 1 | **Reject** (stale + copyleft/missing license). |
| **`googleapis/google-api-python-client`** & **`googleworkspace/cli`** | https://github.com/googleapis/google-api-python-client · https://github.com/googleworkspace/cli | 9,001★ (`2026-12-22`) · 32,909★ (`2026-12-15`) | `Apache-2.0` (both) | 3 | 4 | 2 (runtime) | 5 | **Schema / OAuth references only.** |
| **`mcpware/instagram-mcp`** & **`mikusnuz/meta-mcp`** | https://github.com/mcpware/instagram-mcp · https://github.com/mikusnuz/meta-mcp | 112★ (`2026-12-24`) · 43★ (`2026-10-19`) | `MIT` (both, TS) | 3 | 5 (tool shapes) | 3 | 5 | **PRIMARY Instagram Graph API reference** (Reels, image, carousel child→parent container polling). Implement directly in Rust. |
| **`bk-rs/instagram-apis-rs`** | https://github.com/bk-rs/instagram-apis-rs | 4★ / `2023-05-24` | `Apache-2.0` (Rust) | 4 | 3 | 3 | 5 | **Stale (2023); reference only.** Direct REST covers modern `graph.instagram.com` / `v26.0` endpoints cleanly. |
| **`meta/facebook-nodejs-business-sdk`** | https://github.com/meta/facebook-nodejs-business-sdk | 630★ / `2026-12-18` | **FLAG: Custom Meta License** (`NOASSERTION`) | 2 | 3 | 1 | 2 | **Reject** (Node + non-OSI vendor license). |
| **`ramosbugs/oauth2-rs`** | https://github.com/ramosbugs/oauth2-rs | 1,214★ / `2026-12-06` | `MIT OR Apache-2.0` (Rust) | 5 | 4 | 4 | 5 | **Optional** in isolated `hutch-publish`, **OR** extend Hutch's existing zero-dep `daemon/src/subscription/oauth.rs` + `flow.rs` (recommended). |
| **`gitroomhq/postiz-app`** | https://github.com/gitroomhq/postiz-app | 44,436★ / `2026-12-23` | **FLAG: `AGPL-3.0`** | 1 (Next/Nest + **Postgres + Redis + Temporal + Docker**) | 4 | 1 | 1 | **Reject runtime/code.** Clean-room `PlatformAdapter` trait pattern reference only. |
| **`inovector/mixpost`** | https://github.com/inovector/mixpost | 4,073★ / `2026-12-18` | **FLAG: `AGPL-3.0`** | 1 (PHP/Laravel + **Redis + DB**) | 3 | 1 | 1 | **Reject.** |
| **`subzeroid/instagrapi`** | https://github.com/subzeroid/instagrapi | 7,302★ / `2026-12-24` | **FLAG: Unofficial private IG API** (`NOASSERTION`) | 3 (Python) | 3 | 1 | 1 (ToS/ban risk) | **Reject** — violates Meta ToS, high account-ban risk. |
| **`wkaisertexas/tiktok-uploader`** | https://github.com/wkaisertexas/tiktok-uploader | 792★ / `2026-02-12` | `MIT` (**FLAG: Selenium browser bot / ToS risk**) | 1 (headless browser) | 2 | 1 | 2 (ToS/ban risk) | **Reject** — official Content Posting API v2 only. |
| **`Upload-Post/upload-post-npm`** & **`celeryhq/simplified-cli`** | https://github.com/Upload-Post/upload-post-npm · https://github.com/celeryhq/simplified-cli | 8★ (`2026-12-24`) · 9★ (`2026-11-12`) | `MIT` (both) | 4 | 4 | 2 (hosted SaaS) | 5 | **Reject** — wraps paid third-party SaaS rather than local-first publishing. |

### 3.2 Platform API Constraints & Exact Adapter Specifications

#### 1. YouTube Data API v3 (`youtube_long` & `youtube_short`)
- **Upload protocol:** Resumable upload (`POST https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status`) → chunked `PUT` with `Content-Range` (e.g., 8 MB chunks) → handle `308 Resume Incomplete` (`Range` header offset recovery) on transient failures.
- **Shorts classification:** Same `videos.insert` endpoint; vertical `9:16` aspect ratio within Shorts duration limit. Custom thumbnail supported via `thumbnails.set` (`POST .../upload/youtube/v3/thumbnails/set?videoId=<id>`).
- **Metadata & Chapters:** `snippet.{title,description,tags,categoryId,defaultLanguage}`. Generate YouTube chapters automatically from `Project.markers` (formatted `00:00 Intro`, enforcing the `00:00` first-entry requirement).
- **Scheduled Publish:** Set `status.privacyStatus = "private"` and `status.publishAt = <RFC3339 UTC>` (no extra quota cost).
- **Quotas & Audit:** Under Google's updated quota bucket model, `videos.insert` costs **1 unit** in a dedicated **100 uploads/day** bucket (note: legacy guides cite 1,600 units), while `thumbnails.set` costs **50 units** from the **10,000 units/day** general pool. Unverified Google Cloud OAuth projects have API uploads locked to **`private`** until passing YouTube API audit.

#### 2. Instagram Graph / Content Publishing API (`instagram_reel` & `instagram_carousel`)
- **Account prerequisite:** Instagram **Professional (Business or Creator)** account; scopes `instagram_business_content_publish` (Instagram Login on `graph.instagram.com`) or `instagram_content_publish` (Facebook Login on `graph.facebook.com`).
- **3-step async container lifecycle:**
  1. `POST /{ig-user-id}/media` with publicly fetchable HTTPS `video_url` or `image_url` (`media_type=REELS` with optional `cover_url` or `thumb_offset` in ms — `cover_url` takes precedence; or `is_carousel_item=true` for carousel children).
  2. Poll `GET /{container-id}?fields=status_code` until `FINISHED` (abort on `ERROR`/`EXPIRED`). For **carousels** (2–10 items recommended; API allows up to 10–20), wait for **every child** container to hit `FINISHED`, then create the parent `media_type=CAROUSEL` container with comma-separated `children` and poll parent to `FINISHED`.
  3. `POST /{ig-user-id}/media_publish` with `creation_id={container-id}`.
- **Rate limit:** Rolling **100 API-published posts / 24 hours** per account.
- **Public-URL Staging (local-first constraint):** Meta's servers must fetch media over public HTTPS — `localhost` and private IPs always fail. Hutch supports 3 user-selectable tiers (§4.5).

#### 3. TikTok Content Posting API v2 (`tiktok_video` & `tiktok_carousel`)
- **Mandatory pre-flight:** Always call `POST https://open.tiktokapis.com/v2/post/publish/creator_info/query/` before initializing a post to read allowed privacy levels and interaction flags.
- **Inbox / Draft Mode (Recommended Default for Personal / Unverified Apps):** `POST /v2/post/publish/inbox/video/init/` (scope `video.upload`). Uploads the rendered MP4 straight to the creator's TikTok app inbox as a draft (`drafted_in_app`). Works cleanly without passing the strict Direct Post public audit and lets the creator add native trending audio or edits.
- **Direct Post Mode (Post-Audit):** `POST /v2/post/publish/video/init/` (scope `video.publish`). **Audit gate:** unaudited apps are forced to `SELF_ONLY` privacy and capped at **5 unique users / 24h**. **Audit UX rules:** never pre-select public privacy or pre-enable comment/duet/stitch toggles — require explicit user choice.
- **Transfer rules:**
  - **Videos:** Chunked `FILE_UPLOAD` (`PUT` to presigned `upload_url` with `Content-Range`, 5–64 MB chunks — no public hosting needed!).
  - **Photo Carousels (1–35 slides):** `POST /v2/post/publish/content/init/` with `media_type: "PHOTO"`. **`FILE_UPLOAD` is NOT supported** — requires `PULL_FROM_URL` on a **domain-verified HTTPS URL** registered in the TikTok Developer Portal. **JPEG and WEBP only** (PNG is rejected).
- **Async polling & scheduling:** Poll `POST /v2/post/publish/status/fetch/` with `publish_id` until `PUBLISH_COMPLETE` or `FAILED`. TikTok has **no native scheduling parameter** — Hutch's `Routines` tick triggers `/init/` at the scheduled timestamp.
- **Rate limits:** ~6 init requests/min, 20 `creator_info`/min, 30 status/min per user token; ~15 direct posts/creator/day.

---

## 4. Unified Architecture

### 4.1 Component Architecture & Zero-Idle Lifecycle

```text
Desktop (Tauri) / TUI
  │  Bearer HTTP/JSON + SSE (/v1/media/*, /v1/studio/*)     │  Extended preview/ server (128-bit token,
  ▼                                                         │  HTTP Range 206, video/audio/VTT MIME)
hutch-daemon                                                ▼
  ├─ MediaService (existing daemon/src/media/, modularized)  clients/desktop/src-tauri/src/preview/
  ├─ StudioService: content plans, brand kits, Export Bundle
  ├─ PolicyGate: publish = ActionClass::Send (always parks)
  ├─ Transcript Store: hutch:media / hutch:studio (C3)
  ├─ CredentialStore: platform_tokens.* + SecretScrubber
  ├─ Routines Scheduler: existing 1 s tick (due posts + token refresh)
  └─ lazy private stdio JSONL (idle-timeout persistent worker)
        ▼
hutch-media host (existing media/ crate, expanded)
  ├─ Cached capabilities (path + mtime + size + sha256)
  ├─ FFmpeg n9.1 argv-only children (VFR->CFR, smart-cut, 2-pass loudnorm, libass)
  ├─ whisper.cpp CLI (word-level timestamps) + native auto-editor propose_cuts
  └─ Per-job tmp staging + atomic rename + ffprobe/ebur128 verification

hutch-publish (stateless Rust adapters; zero idle process)
  ├─ PlatformAdapter trait (validate_variant, publish, poll_status, refresh_auth, revoke)
  ├─ Loopback PKCE OAuth2 (subscription/flow.rs + oauth.rs pattern)
  ├─ YouTube Data API v3 · Instagram Graph API · TikTok Content Posting API v2
  └─ Ephemeral Media Stager (BYO R2/S3 presigned URL | optional tunnel | Export Bundle)
```

**Zero-idle invariant:** When no render job is queued and no post is due, `hutch-media` exits after its idle timeout, zero FFmpeg/Whisper children exist, and zero background platform polling occurs (only the existing 1 s scheduler tick checks local state).

### 4.2 Non-Destructive Edit Project / Timeline Schema (`v1.0.0 → v1.1.0`) & Platform Presets

Extend `media/src/project.rs` additively (keeping `1.0.0` documents readable; migrating on write to `1.1.0` with `expected_revision` optimistic concurrency):

- `Asset.is_vfr: Option<bool>`, `Asset.avg_fps: Option<String>`, `Asset.vfr_policy: Option<"auto_cfr" | "error">` (populated by `media_probe`).
- `Clip.speed`: unlock rational speeds (e.g., `"1/2"`, `"3/2"`, `"2/1"`) via `setpts` + chained `atempo`.
- `Clip.transitions`: optional `{ in?: TransitionSpec, out?: TransitionSpec }` (`fade`, `xfade`, `acrossfade`, integer `us`).
- `Clip.audio_fade_in_us` / `Clip.audio_fade_out_us`: smooth `afade` ramps.
- `Reframe.keyframes`: ordered `[{ at_us, focus_x, focus_y, zoom }]` supporting static center, manual keyframes, agent-proposed framing, and Phase 2 ONNX YuNet active-speaker tracking.
- `Track.caption_style`: `{ preset: "static" | "word_highlight" | "karaoke_kf", safe_zone: "none" | "youtube_short" | "instagram_reel" | "tiktok" | "vertical_universal", font, size, primary_color, active_color, outline_px }`.
- `OutputPreset`: add `platform_preset`, `container` (`mp4 | mov | webm | m4a | mp3 | wav`), `video_codec` (`auto | h264 | hevc | av1 | vp9`), `loudnorm_lufs` (default `-14.0`), `two_pass_loudnorm: bool`, `true_peak_db: f64` (`-1.0`), `cfr_fps: Option<String>`, `chapters_from_markers: bool`.

#### Platform Presets & UI Safe Zones (for Captions & Overlays)

| Preset | Resolution / Aspect | FPS & Audio | Safe Zone Margins (px: Top / Bottom / Left / Right) | Platform-Specific Notes |
|---|---|---|---|---|
| **`youtube_long`** | `1920x1080` or `3840x2160` (16:9) | CFR 30/60 · `-14 LUFS` / `-1.0 dBTP` | 5% title-safe (`54 / 54 / 96 / 96` at 1080p) | H.264/AV1 MP4, AAC 192k, chapter markers from `00:00`, `1280x720` JPEG thumbnail. |
| **`youtube_short`** | `1080x1920` (9:16) | CFR 30/60 · `-14 LUFS` / `-1.0 dBTP` | **`288 / 672 / 48 / 192`** | Bottom-left title/channel overlay; right vertical action rail. |
| **`instagram_reel`** | `1080x1920` (9:16) | CFR 30 · `-14 LUFS` / `-1.0 dBTP` | **`269 / 672 / 65 / 192`** | Keep cover text centered inside **`3:4` (`1080x1440`) & `1:1` (`1080x1080`)** profile-grid crops. |
| **`tiktok`** | `1080x1920` (9:16) | CFR 30/60 · `-14 LUFS` / `-1.0 dBTP` | **`240 / 660 / 120 / 205`** | Heavy bottom handle/sound UI and right action rail (`~180x420` block). |
| **`vertical_universal`** | `1080x1920` (9:16) | CFR 30 · `-14 LUFS` / `-1.0 dBTP` | **`288 / 672 / 120 / 205`** | Intersection box (**`755×960 px`** centered) safe across Shorts, Reels, and TikTok simultaneously. |

### 4.3 Background Render Queue, SSE Progress, Cancellation & Scratch-Dir Cleanup

- **Worker upgrade:** Replace one-shot `daemon/src/media/host.rs` calls with a lazy persistent stdio JSONL worker that caches FFmpeg capability probes by `(path, mtime, size, sha256)` and exits cleanly after an idle timeout.
- **State machine:** `queued → running → completed | failed | cancelled` persisted as C3 `hutch:media` records; live progress ticks streamed via existing `EventLog` SSE (`/v1/media/jobs/{id}/events?after=N` and `/v1/media/events?after=N` with `Last-Event-ID`).
- **Cancellation & timeouts:** Existing `HostControl` (`202 cancelling` → stdio `{"cmd":"cancel"}` → `750ms` grace → `kill_now` & reap) plus `Watchdog` (`timeout_ms` and `no_progress_timeout_ms`).
- **Scratch-dir & disk guardrails:** Preflight free-space check (`bitrate × duration + safety_reserve`, failing early with `insufficient_space`); per-job `<app-data>/media/tmp/<job-id>/` staging; atomic rename on success (never overwrite source assets); delete tmp dir on success/fail/cancel **and** sweep orphaned tmp dirs during daemon startup crash reconciliation. LRU eviction for `<app-data>/media/cache/` (thumbnails, waveform peaks JSON, proxies).

### 4.4 Content Plan / Campaign & Schedule Schema + `Export Bundle` Fallback

Plans live at `<app-data>/studio/plans/<plan-id>.json`; brand kits (fonts, caption preset, logo watermark, loudness target, default safe zone) live at `<app-data>/studio/brand-kits/<id>.json`.

```json
{
  "schema_version": "1.0.0",
  "plan_id": "plan_01...",
  "campaign": { "name": "Product Launch", "brand_kit_id": "bk_default", "brief": "..." },
  "items": [{
    "item_id": "item_01...",
    "state": "draft",
    "source_project_id": "prj_...",
    "platform": "youtube_short",
    "account_id": "acct_yt_1",
    "publish_mode": "direct",
    "media": { "output_id": "out_short", "path": "renders/launch-short.mp4", "sha256": "...", "cover_path": "renders/cover.jpg" },
    "copy": { "title": "...", "description": "...", "hashtags": [], "chapters": [], "privacy": "private" },
    "scheduled_for": "2026-12-28T17:00:00Z",
    "content_hash": "sha256:...",
    "approval": { "approval_id": null, "bound_hash": null, "decided_by": null },
    "provider": { "publish_id": null, "post_url": null, "idempotency_key": "..." }
  }]
}
```

**State machine:**
```text
idea ──► draft ──► review ──► scheduled ──► publishing ──► published
                                  │               ├──► drafted_in_app  (TikTok Inbox / draft handoff)
                                  │               └──► failed          (retryable 429/5xx or reauth_required)
                                  └──► (past slot unapproved = missed; any edit reverts to draft)
```

- **`idea` → `draft` → `review`:** Zero external side effects. `draft → review` requires valid rendered media + passing platform spec checks (aspect, duration, codec, size, JPEG/WEBP for TikTok carousels).
- **`review → scheduled`:** Computes immutable `content_hash` over `(item_id, media.sha256, copy, account_id, scheduled_for, publish_mode)`. For YouTube native scheduling, `ActionClass::Send` approval gates uploading as `private` + `publishAt`; for Instagram/TikTok, Hutch's `Routines` tick parks an `ActionClass::Send` approval at the due window. Any edit invalidates approval and reverts to `draft`.
- **`publishing → published | drafted_in_app | failed`:** Executes idempotently once approved. TikTok Inbox mode (`video.upload`) lands cleanly in `drafted_in_app` with a mobile handoff notice.

**`Export Bundle` Fallback (Zero-API / Offline / Unaudited Posting):**
One-click export writes `<export-dir>/<slug>-<platform>/`:
- `video.mp4` (or `slide-01.jpg` … `slide-N.jpg` for carousels)
- `cover.jpg` / `thumbnail.jpg`
- `captions.srt`
- `copy.txt` (title, caption, hashtags, formatted YouTube `00:00` chapters)
- `metadata.json` (specs, safe-zone preset, duration, LUFS)
- `manifest.sha256` & `checklist.md` (manual upload steps, e.g., trending audio reminder for TikTok/Reels)

### 4.5 Exact OAuth, Token-Refresh & Media-Staging Design

Extend `daemon/src/provider/credentials/allowlist.rs` with `SlotFamily::PlatformTokens` (`platform_tokens.{resolve,store,remove,present}`) and `daemon/src/scrub/saved.rs` with `SecretKind::Platform`. All flows reuse `daemon/src/subscription/flow.rs` + `oauth.rs` (ephemeral loopback listener `127.0.0.1:<port>`, single live attempt, PKCE `S256`, terminal error mapping without echoing provider `error_description`).

| Platform | Auth & Scopes | Token Lifetimes | Refresh & Rotation Strategy |
|---|---|---|---|
| **YouTube** | Google OAuth2 loopback PKCE (`youtube.upload`, `youtube.readonly`), `access_type=offline`, `prompt=consent` | Access: **1 h** · Refresh: long-lived | Single-flight refresh before expiry/on 401; `invalid_grant` → mark `reauth_required`. |
| **Instagram** | Instagram Login (`instagram_business_content_publish`, `instagram_business_basic`) or Facebook Login (`instagram_content_publish`) | Short-lived: **1 h** → Long-lived: **60 days** (`ig_exchange_token`) | Daily `Routines` tick calls `ig_refresh_token` when token age ≥ 24 h and remaining TTL < 14 days (resets 60-day clock). |
| **TikTok** | OAuth2 v2 + PKCE `S256` (`user.info.basic`, `video.upload` for Inbox; `video.publish` only after Direct Post audit) | Access: **24 h** (`86400s`) · Refresh: **365 days** (`31536000s`) | **Strict atomic refresh-token rotation:** single-flight per-account mutex; **immediately overwrite** stored `refresh_token` with the newly returned one before releasing the lock. Rotation mismatch or expiry → `reauth_required`. |

**Public-URL Media Staging (for Instagram Reels/Images/Carousels & TikTok Photo Carousels):**

| Tier | Mechanism | Security / Cleanup | When Used |
|---|---|---|---|
| **Tier 1 (Recommended for API)** | **BYO Cloudflare R2 / S3-compatible bucket** (credentials stored in `CredentialStore`) | Upload object with random UUID key; generate **15-min TTL presigned HTTPS GET** URL; send to Meta/TikTok; **DELETE immediately** after container reaches `FINISHED` / `PUBLISH_COMPLETE` (or on failure). Verify domain in TikTok Portal for photo carousels. | Automated Instagram Reels/Carousels & TikTok Photo Carousels. |
| **Tier 2 (Optional Zero-Bucket)** | **Ephemeral HTTPS tunnel** (e.g., user-installed `cloudflared`) exposing a single file via 128-bit random token route on Hutch's loopback server | Route expires automatically after fetch or 15 min; tunnel process torn down immediately on completion (**0 idle**). Not suitable for TikTok domain-verified photo carousels unless using a named domain. | Solo creators without R2/S3 who still want automated Instagram publishing. |
| **Tier 3 (Zero-Cloud Default)** | **`Export Bundle`** (§4.4) | Strictly local; zero outbound upload. | Offline workflows, unaudited apps, or users declining cloud staging. |

### 4.6 Desktop & TUI Surface Integration

| Surface | Desktop (`clients/desktop`) | TUI (`clients/tui`) |
|---|---|---|
| **Files** | Video/audio deliverables + Edit Projects; extend `src-tauri/src/preview/` with HTTP `Range` (`206`) + video/audio/VTT MIME for `<video>`/`<audio>` scrubbing; safe-zone overlay preview toggle; Export Bundle button. | Read-only project summary (tracks, clips, duration, preset) & export trigger. |
| **Routines** | Content calendar alongside existing routines: slots by platform (`YT`, `IG`, `TT`), state badges (`idea`→`published`/`drafted_in_app`/`failed`/`missed`), pause/resume, jump to approval. | Scheduled item list, next slot, pause/resume toggle. |
| **Activity** | Live SSE render progress bar, Cancel button, HW encoder/fallback badge, verification report; publish approval cards (thumbnail, copy, chapters, privacy/duet/stitch explicit choices) with Approve/Deny. | Media/publish job list with progress/cancel; approval summary & decision keys. |
| **Assistants** | Starter presets: **Editor** (`media_*`), **Producer** (plans, copy, safe-zone checks), **Publisher** (status/approval prep — cannot self-approve). | Roster entries and tool allowlist toggles. |
| **Feed** | Daily creator brief linking pending approvals, missed slots, failed renders, and expiring tokens. | Studio notices in Feed screen. |
| **Settings** | Connected accounts (YouTube, Instagram, TikTok OAuth loopback connect/reconnect/disconnect; never displays tokens); Media Staging tier (R2/S3 / Tunnel / Export Bundle); HW accel (`auto|cpu|nvenc|vaapi|qsv|videotoolbox`), cache usage & Clear. | Account status/disconnect, staging mode view, HW preference. |

---

## 5. Risk Register

| Risk | Severity | Failure Mode | Concrete Mitigation |
|---|---|---|---|
| **API Quotas & Unverified-App Locks** | High | YouTube unverified OAuth projects forced to `private`; 100 uploads/day bucket & 10k general pool exhaustion; IG 100 posts/24h; TikTok 6 init/min & 15 posts/day. | Track per-account local quota counters derived from C3 store; warn before hitting caps; surface `private`/audit lock clearly in UI; fall back to `Export Bundle`. |
| **Instagram & TikTok Carousel Public-URL Staging** | High | Meta/TikTok servers reject `localhost`/private IPs; TikTok `PULL_FROM_URL` requires domain-verified HTTPS and rejects PNG; leaked presigned URLs. | Random UUID object keys, 15-min presigned TTL, immediate DELETE after `FINISHED`/`PUBLISH_COMPLETE`; auto-convert PNG slides to JPEG in `hutch-media`; always offer zero-cloud `Export Bundle`. |
| **TikTok Direct Post Audit Limits** | High | Unaudited apps locked to `SELF_ONLY` & 5 users/24h; audit rejection if UI pre-selects privacy or interaction flags. | Default TikTok to **Inbox/Draft (`video.upload` → `drafted_in_app`)**. Gate Direct Post behind explicit app-audit toggle; enforce live `creator_info/query` and unchecked/explicit user selection for privacy, comment, duet, and stitch. |
| **VFR (Variable Frame Rate) Footage Desync** | High | iPhone/Android/screen-recording VFR footage causes cumulative audio drift when cut or stream-copied. | Detect `r_frame_rate != avg_frame_rate` in `media_probe`; **forbid stream-copy on VFR**; auto-normalize (or prompt) with `-fps_mode cfr -r <target> -af aresample=async=1000:first_pts=0` (never legacy `-vsync`). |
| **License Compliance & Codec Patents** | High | GPL (`x264`/`x265`, `lossless-cut`, `tokland/youtube-upload`), AGPL (`Postiz`, `Mixpost`), non-OSI (`Remotion`, Meta SDK), NO-LICENSE (`Autocrop-vertical`), `WTFPL` (`ffmpeg-next`), archived `whisper-rs`, H.264/HEVC/AAC patents. | Strict MIT/Apache-2.0/BSD/ISC/Unlicense allowlist; ship LGPL FFmpeg (`--disable-gpl`) with HW + `libsvtav1`/`librav1e`/`libvpx-vp9` (no bundled `x264`/`x265`); clean-room reference only for GPL/AGPL; keep `THIRD_PARTY_NOTICES.md` & `docs/dependencies.md` current; patent review prior to binary distribution. |
| **TikTok Refresh-Token Rotation Race** | Medium | Concurrent refresh overwrites or reuses rotated `refresh_token`, permanently invalidating 365-day grant. | Per-account single-flight mutex; persist newly issued `refresh_token` atomically to `CredentialStore` before releasing lock. |
| **Existing `check_limits.py` Debt** | Medium | 6 files > 400 lines and 22 fns > 60 lines in `daemon/src/media/` & `media/tests/render.rs` fail `./scripts/check.sh`. | Complete Slice 1A modularization first before adding Creator features. |
| **Disk Exhaustion, Preview Security & Secret Leaks** | Medium | 4K renders fill disk; malicious media triggers SSRF/traversal; `preview/` reads whole video into RAM; OAuth tokens leak into logs/transcripts. | Preflight free-space check + tmp dir sweep + LRU cache; argv-only `-protocol_whitelist file`; chunked disk reads for HTTP `Range` `206` in `preview/`; `SlotFamily::PlatformTokens` + fail-closed `SecretKind::Platform` scrubbing. |

---

## 6. Phased Roadmap

1. **Slice 1A — Remediate `check_limits.py` Debt, Persistent Worker & VFR Guard:** Split the 6 files > 400 lines and 22 functions > 60 lines in `daemon/src/media/` and `media/tests/render.rs`; upgrade `host.rs` to a lazy persistent idle-timeout stdio worker with cached capability probes; add VFR detection (`r_frame_rate` vs `avg_frame_rate`) + `-fps_mode cfr` + `aresample=async=1000:first_pts=0` normalization.
2. **Slice 1B — Creator Editing Upgrades in `hutch-media`:** Multi-clip concat stream-copy + MIT `skeskinen/smartcut` GOP-boundary smart-cut; two-pass linear `loudnorm` (`-14 LUFS`, `-1.0 dBTP`); animated word-highlight/karaoke ASS captions (`\kf`) + platform UI safe-zone presets; native `propose_cuts` silence trimming; rational `speed`, `afade`, `xfade`/`acrossfade`; `youtube_long`, `youtube_short`, `instagram_reel`, `tiktok`, `vertical_universal` presets; LGPL CPU encoders (`libsvtav1`, `librav1e`, `libvpx-vp9`).
3. **Slice 2 — Content Plans, `Export Bundle`, `SlotFamily::PlatformTokens` & `hutch-publish`:** Plan/Campaign/Brand-Kit store (`<app-data>/studio/`); `idea → draft → review → scheduled → publishing → published | drafted_in_app | failed` state machine wired to `Routines` tick + `ActionClass::Send`; `Export Bundle` packager; `SlotFamily::PlatformTokens` + `SecretKind::Platform`; loopback PKCE + stateless YouTube, Instagram, and TikTok adapters + optional BYO R2/S3 ephemeral stager.
4. **Slice 3 — Desktop HTTP `Range` Preview & Desktop/TUI Creator Views:** Extend `clients/desktop/src-tauri/src/preview/` with `206 Partial Content` chunked streaming and video/audio/VTT MIME types; wire `Files`, `Routines`, `Activity`, `Assistants`, `Feed`, `Settings` on Desktop and TUI parity; update contracts/docs.
5. **Slice 4 (Optional) — Smart Reframing & Motion Graphics:** `opencv_zoo` YuNet ONNX + `pykeio/ort` active-speaker 16:9 → 9:16 keyframed reframing; optional MIT `Revideo` title-card generator plugin; read-only post-publish metrics inside Producer briefs.

---

## 7. Approved Decisions (2026-12-24)

1. **FFmpeg Distribution Strategy — Approved:** Ship pinned LGPL FFmpeg (`--disable-gpl`) with HW accel + `libsvtav1`/`librav1e`/`libvpx-vp9`.
2. **Instagram & TikTok Carousel Media-Staging Default — Approved:** Default to zero-cloud `Export Bundle` + optional BYO Cloudflare R2/S3 15-min presigned stager.
3. **TikTok Default Publish Mode — Approved:** Default to **Inbox/Draft (`video.upload` → `drafted_in_app`)** until app audit approval.
4. **OAuth Client Credentials Model — Approved:** BYO user developer app keys.
5. **VFR Auto-Normalization Behavior — Approved:** Automatically normalize VFR sources to CFR (`-fps_mode cfr -af aresample=async=1000:first_pts=0`) before multi-clip cuts/renders.
6. **`hutch-publish` Dependency Footprint — Approved:** Zero-new-crate direct REST extending `daemon/src/subscription/oauth.rs`.
7. **Desktop Media Preview Streaming — Approved:** Extend existing `clients/desktop/src-tauri/src/preview/` with chunked HTTP `Range` (`206`) + media MIME allowlist.
8. **Slice 1A Prerequisite — Approved:** Remediate the 6 files > 400 lines / 22 functions > 60 lines in `daemon/src/media/` and `media/tests/render.rs` before adding new Creator features *(note: subsequently resolved in the working tree by a concurrent pass)*.


---

## 9. Track A Phase 1 implementation notes (2026-12-24)

Implemented as two pieces behind the existing daemon boundary; no `unsafe`, no
FFI, no new third-party crate dependency and no change to the daemon's static
dependency set beyond the first-party `hutch-media` workspace member.

### 9.1 Upstream pins, licences and attribution

`media/upstream.lock.json` pins exact upstream revisions and verified build
hashes; `media/THIRD_PARTY_NOTICES.md` and `media/licenses/` preserve licence
texts (FFmpeg LICENSE/LGPLv2.1/GPLv2, OTIO Apache-2.0, whisper.cpp MIT,
auto-editor Unlicense, libass ISC).

| Upstream | Pin | Role in Phase 1 |
|---|---|---|
| FFmpeg | `n9.1` tag, commit `74e4393595cf2b5857f0da925c4e0dd74ea306e5`; Linux x86_64 verified hashes `ffmpeg 1cce51fc...0dea9`, `ffprobe 2c24143c...33fd` | Probe/analyze/render/thumbnail/loudness engine invoked by argv array only |
| OpenTimelineIO | `v0.18.0`, commit `209d72343bec4487a3b518fea7d7955da5765af3` | OTIO subset mapping in `media/src/otio.rs`; no Python/C++ runtime |
| whisper.cpp | `v1.9.6`, commit `96ec4d9823e9d0211944172da35f9f29134af990` | Optional external CLI for word timestamps (not bundled) |
| auto-editor | `31.13.0`, commit `c2a1c6216f7b5863e14334d9d8e21ce7410e501a` | Silence-cut heuristic reference only (native Rust cut mapping) |
| libass | `0.17.5`, commit `4a05d8127f525943ebf45fdc6497c9e665947f0d` | ASS burn-in inside the pinned FFmpeg `subtitles` filter |

The engine reports `pin.pinned`/`pin.build_verified` in `GET /v1/media/status`
and `GET /v1/media/capabilities`; strict pinning rejects a wrong version or
unverified hash (`engine_unpinned`). The checked-in verified build is the
development host's operator-supplied GPL-enabled FFmpeg (not redistributed);
the distribution policy remains an LGPL build, and codec patent review stays a
separate item.

**Pin re-verification (2026-12-24, second pass).** Every tag was resolved with
`gh api repos/<repo>/commits/<tag>`. FFmpeg, OpenTimelineIO and auto-editor
matched. **whisper.cpp and libass had recorded the annotated tag *object* hash,
not the commit** (GitHub: "No commit found for SHA"); both were corrected to the
peeled commits (`96ec4d9823e9…`, `4a05d8127f52…`) and the old values kept as
`tag_object` in `media/upstream.lock.json`. A unit test now guards the lock's
shape (40-hex commit, tag, repo, licence, role; `tag_object != commit`), but it
cannot ask GitHub whether a hash is a commit, so re-run the `gh api` check when
bumping a pin.

### 9.2 Delivered architecture

- **`media/` crate (`hutch-media` lib + RPC binary):** strict project schema
  validation + OTIO import/export, probe/keyframe detection, silencedetect /
  scene detection / optional whisper.cpp transcription, caption cue grouping
  and SRT/ASS generation, filtergraph compiler (multi-clip splice, overlay,
  ducking sidechain, two-passable loudnorm target, reframe crop, captions,
  preview/proxy scaling), encoder capability inventory with deterministic
  hardware → CPU fallback, keyframe-aligned stream-copy planning with
  verification fallback, FFmpeg `-progress pipe:1` parsing, cancellation and
  timeout handling, output verification (streams, dimensions, duration, audio,
  loudness, frame grabs) and argv-only invocation (`-hide_banner -nostdin
  -y -loglevel error -nostats -progress pipe:1`, `-protocol_whitelist file`).
- **Daemon `src/media/` service:** project documents and revision snapshots
  under `<app-data>/studio/projects/<id>/`, atomic writes via
  `supervisor::paths::write_atomic`, optimistic `expected_revision` checks
  (`409 revision_conflict`), undo as a new revision, workspace-contained path
  resolution (symlink/traversal escapes rejected), timeline ops (`trim_clip`,
  `split_clip`, `delete_clip`/ripple across tracks, `insert_clip`,
  `reorder_clips`, `remove_silence` with optional host detection,
  `set_reframe`, `set_audio`, `set_captions` from words or cues, `set_canvas`),
  bounded priority queue (preview/proxy before final, configurable
  `max_jobs`/`queue_limit`), idempotency key dedupe, structured `media.job` SSE
  with replay/`after`/`Last-Event-ID`, host watchdog + host cancel/EOF
  handling, atomic temp-output rename, sidecar moves, temp-dir cleanup on
  terminal/cancel/timeout/shutdown, and unmapped `hutch:media` terminal
  transcript records.
- **Routes and agent tools:** `/v1/media/*` bearer-gated extension routes and
  typed `/v1/media/tools` catalog (`media_probe`, `media_analyze`,
  `media_project_create`, `media_project_get`, `media_timeline_apply`,
  `media_timeline_undo`, `media_render_preview`, `media_render_final`,
  `media_job_status`, `media_job_cancel`, `media_verify`, `media_thumbnail`),
  documented in `daemon/README.md`. Routes are additive extension routes
  outside C1 (contract-amendment candidates; C1/C3 files were not modified in
  this slice).
- **Verification hooks:** every finished render carries a verification report
  (video/audio streams, dimensions, duration tolerance, optional LUFS target,
  PNG frame grabs at keyframe times); it is exposed in the terminal job
  snapshot, `GET /v1/media/jobs/{id}/verify`, `POST /v1/media/verify` and the
  `media_verify` tool for Persistent-mode/agent checks.

### 9.3 Deviations and operating notes

- The lazy `hutch-media` host is spawned per operation (one JSON request line
  over stdio; render keeps stdin open for cancel/EOF) rather than kept as a
  long-lived idle sidecar. This gives an even stronger zero-idle guarantee: no
  host process exists between operations; each render gets its own host
  process with a daemon-side watchdog and a 750 ms host-kill grace after
  cancel. The cost of that model, four tool spawns per operation to inspect
  the engine, is removed by an on-disk inspection cache (§9.6).
- `ffmpeg-sidecar` was not added; argv-only `std::process::Command` plus
  `-progress pipe:1` parsing avoids a new crate and auto-download features.
- Project schema 1.0.0 stores captions as cues (with optional word timestamps)
  on subtitle tracks; times are integer microseconds. Render verification
  defaults on for all kinds.
- No changes were made to existing clients, contracts, or unrelated modules.

### 9.4 Phase 1 measurements (Linux x86_64, 2026-12-24)

Supersedes the first-pass smoke numbers (a debug build, 2 s / 320x180 clips, a
10 ms job-state poll loop, 7 and 12 `/healthz` samples, and an idle median that
came out *slower* than the loaded one, i.e. noise). Reproduce with
`scripts/media_bench.py` (helpers in `scripts/media_bench_lib.py`):

```text
CARGO_TARGET_DIR=<dir> cargo build --release -p hutch-daemon -p hutch-media
python3 scripts/media_bench.py --daemon <dir>/release/hutch-daemon --media <dir>/release/hutch-media \
    --baseline-daemon <old>/hutch-daemon --baseline-media <old>/hutch-media \
    --out .agent/results/media_bench.json --runs 4 --compare-rounds 6
```

Method: release binaries built into a separate target dir; pinned FFmpeg `n9.1`
(`pin.pinned=true`); a 20 s 1920x1080@30 H.264+AAC fixture with 1 s GOPs; job
completion awaited on the global SSE stream (`/v1/media/events`), never polled;
every comparison is interleaved rounds with rotating order across daemons that
are all alive at once. **The host (8 cores) is shared with other sessions: the
1-minute load average rose from 4.9 to 35.9 during the run** and each round's
load is recorded in the receipt, so absolute latencies are inflated and only the
interleaved comparisons and ratios are meaningful. Re-measure on an idle host
before quoting absolute numbers.

**Render latency**, median of 4 interleaved runs after a warm-up, submit to
terminal SSE event, output verification included (`media_bench.json`):

| Render | Median (min-max) | Encoder / mode | FFmpeg rate |
|---|---:|---|---|
| 8 s cut, stream copy (keyframe aligned) | 1,084 ms (797-1,547) | `copy` / `stream_copy` | 489x |
| 8 s cut, CPU transcode | 4,278 ms (3,848-4,850) | `libx264` / `transcode` | 62.8 fps, 2.09x |
| 8 s cut, hardware auto | 2,694 ms (2,336-3,529) | `h264_nvenc` / `transcode` | 147.8 fps, 4.93x |
| 9:16 reframe + burned captions, CPU | 4,153 ms (3,585-4,464) | `libx264` | 83.1 fps |
| 9:16 reframe + burned captions, hardware auto | 3,944 ms (2,456-5,171) | `h264_nvenc` | 86.6 fps |
| Proxy, 640 px wide, CPU | 1,247 ms (1,183-1,388) | `libx264` | 10.2x |

Transcode (CPU) over stream copy: **3.95x**. CPU over hardware: **1.59x** for the
plain cut, but only **1.05x** for the captioned 9:16 render, whose scale / crop /
subtitle filters stay on the CPU. Hardware candidates detected: `nvenc`, `qsv`,
`vaapi`; `auto` chose `h264_nvenc` with no fallback in these runs (the CPU
fallback is covered by `hardware_auto_falls_back_to_verified_cpu_output`; QSV,
VAAPI and VideoToolbox were not exercised on this host). The first render on a
fresh app-data took 1,102 ms. Every render streamed `queued`, `probing`,
`rendering` and `completed` with `percent`, `fps` and `eta_seconds` populated
on real FFmpeg output. A stream copy of 8 s takes FFmpeg about 16 ms; the rest
of its ~1.1 s is host start-up (~320 ms to `rendering`) and post-render
verification (inferred, not separately measured; `options.verify: false` skips it).

**Before / after the start-up and priority changes** (6 interleaved rounds, three
8 s stream copies per variant per round; `before` = the binaries built before the
inspection cache and `nice`, `after_nice0` = new code with `nice` disabled):

| Variant | Submit to `rendering` (median, n=18) | Rounds 1-2 (load ~12) | `/healthz` idle p50 / p99 | `/healthz` during CPU transcode p50 / p95 / p99 |
|---|---:|---|---|---|
| before | 1,170 ms | 511, 522 ms | 0.95 / 4.04 ms | 2.15 / 6.95 / 10.33 ms |
| after (nice 10) | **586 ms** | 250, 243 ms | 1.14 / 4.85 ms | 2.15 / 7.42 / 10.71 ms |
| after, nice 0 | 384 ms | 222, 232 ms | 0.85 / 3.39 ms | 2.50 / 10.45 / 15.18 ms |

(18,000 / 19,000 / 15,000 `/healthz` samples under render; fresh TCP connection
per sample from a Python `http.client`, which adds roughly 0.4 ms of client
overhead; measured 1.36 ms vs 0.93 ms p50 for `http.client` vs a raw socket.)

- **The inspection cache halves start-up.** Submit to `rendering` fell about 2x
  at matching load (511 / 522 ms to 250 / 243 ms in the two calmer rounds) and
  from 1,170 to 586 ms pooled. The mechanism is exact and tested: a cold
  inspection spawns four tools (~190-420 ms each under load) and a warm one
  spawns none.
- **`nice` costs a little start-up (11-28 ms in the calm rounds, more when the
  host is busy) because the host's children yield.** That is its purpose.
- **`/healthz` is *not* sub-millisecond during a saturating render on this
  host.** In the calmest rounds (load 11-12) it was 0.61-0.73 ms idle and
  1.23-1.45 ms during the transcode, p99 4.1-4.7 ms, identical across all three
  variants. At load above 17 every variant is slower. The earlier 0.84 ms figure
  came from a debug build at a quieter moment and should not be relied on.
- **The `nice` benefit for `/healthz` is within noise.** `before` and
  `after_nice0` are the same configuration yet differ by about 50% at p99, so
  that is this host's noise floor. `nice 10` was never worse than `nice 0` at p50
  in any round and was better in four of six, with the gap widening above load
  17 (round 6: p50 2.4 vs 8.1 ms, p99 9.3 vs 23.4 ms), which is consistent with
  how the scheduler works but is not proof. It stays the default because a
  background render has no reason to compete with the daemon.
- **Why it cannot be locked up by media work.** `/healthz` is answered on its own
  thread per connection (`channel/server.rs`) right after the request line is
  parsed, before authorisation and before any media-service state is touched:
  there is no shared lock and no worker pool for SSE streams to exhaust. The only
  coupling left is CPU scheduling.

**Lifecycle against real FFmpeg** (same receipt): cancel mid-render reaches
terminal in **80.5 ms**; daemon shutdown during a render completes in **219 ms**
with exit 0; after cancel, after shutdown **and after `kill -9` of the daemon** no
FFmpeg process referencing the app-data remains; scratch is removed in the first
two cases, and the scratch left by the `kill -9` is swept by the next render
after restart.

### 9.5 Verification gate (Phase 1, re-run 2026-12-24 at `b808b9f`)

Every command below was run fresh after the last code change; exact exit codes
and output tails are in `.agent/results/CREATOR_PHASE1.json` (the raw logs sit
beside it as `creator_phase1_*.log`).

| Command | Result |
|---|---|
| `./scripts/check.sh` | exit 0: format, lint, typecheck, unit tests, size limits, dependency manifest, contract versions, performance harness |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test --workspace --no-fail-fast` | exit 0: **1,445 passed, 0 failed** across 160 test binaries |
| `python3 scripts/check_limits.py` | OK, 1,642 files (400-line file and 60-line function limits) |
| `python3 scripts/check_deps.py` | OK, 19 declared third-party dependencies, **none added** |
| `python3 scripts/check_versions.py`, `python3 scripts/perf/check_harness.py` | OK |
| `python3 scripts/media_smoke.py --out .agent/results/media_smoke.json` | `passed`: pinned engine, probe, splice + caption burn-in + 9:16 reframe + verify, proxy, stream-copy and CPU transcode, hardware auto, silence trim, mid-render cancel with `/healthz` and temp cleanup, clean shutdown |
| `python3 scripts/media_bench.py ...` (§9.4) | `passed` |

Media-specific counts: `hutch-media` 32 tests (lib 6, engine 8, host 5, render
7, render_polish 6); daemon media 34 (13 unit, `media_jobs` 8, `media_projects`
6, `media_render_routes` 4, `media_routes` 3).

The coverage the task asked for maps to: probe (`engine`, smoke), silence trim
and multi-clip splice (`render_polish`, smoke), caption burn-in and aspect
reframe (`render_polish`, smoke), proxy and final render (`render`, smoke),
mid-render cancel and temp cleanup (`render`, `media_jobs`, smoke, and the
real-FFmpeg lifecycle checks in the benchmark).

Caveat on history: earlier in this pass `./scripts/check.sh`, `cargo fmt --all`
and workspace clippy were red. The failures were in `voice/` and
`daemon/src/voice/` files that another session was editing at the time (no media
file was involved); they cleared when that session finished and nothing in the
media slice was changed to make them pass.

### 9.6 Findings from the second verification pass (2026-12-24)

The first pass reported "done" with `./scripts/check.sh` red. This pass
re-verified the claims instead of trusting them, and fixed what it found. Each
item below was reproduced or measured first.

1. **FFmpeg orphaned by a forced host kill (fixed).** The daemon's forced-kill
   paths (`kill_now` after the 750 ms cancel grace, the 5 s shutdown deadline,
   one-shot timeouts, spawn failures) SIGKILLed only the `hutch-media` host,
   which runs no destructors. Reproduced with the real pinned FFmpeg: it kept
   encoding after its parent was killed. Fix: the host runs in its own process
   group and every forced kill signals the whole group
   (`daemon/src/media/host/group.rs`, safe `CommandExt::process_group` plus
   `kill -s KILL -- -<pgid>`, no `unsafe`). Tests: a unit test that fails
   without the fix, and the hung-host integration test now asserts the
   host's child dies (it went red first, then green). A hard daemon death was
   already covered: the host sees stdin EOF and cancels FFmpeg (confirmed live,
   below).
2. **Crash debris was never swept (fixed).** Cancel, timeout, shutdown and
   `Drop` clean up, but `kill -9` / OOM / power loss left
   `<app-data>/media/tmp/<job>/` and a hidden `.job-*.tmp.mp4` in the
   workspace forever. Each running job now journals its owner pid and temp
   output (`<temp_dir>/owner`); the first render after a restart removes scratch
   whose owner is gone (`daemon/src/media/sweep.rs`). It only ever deletes a
   file named exactly `.{job-id}.tmp.mp4`, never a symlink, and leaves
   unrecognised entries alone. Verified live: a `kill -9` mid-render left the
   scratch, and the next render after restart removed it.
3. **Two upstream pins were not commits (fixed).** See §9.1.
4. **Engine inspection repeated four process spawns per operation (fixed).**
   `ffmpeg -version`, `ffprobe -version`, `-encoders` and `-hwaccels` ran in
   every host process (~190-420 ms each under load). They are now cached on disk
   (`media/src/engine_cache.rs`) keyed on both binaries' path, size, mtime and
   SHA-256 (hashes are recomputed on every call), expiring after 24 h. A cache
   hit never skips the strict pin check; this is tested. Cold = 4 spawns, warm =
   0; start-up is about 2x faster (§9.4).
5. **Renders competed with the daemon at full priority (changed).** Children now
   run under `nice -n 10` (config `nice`, `0` disables, reported as
   `child_priority` in `/v1/media/capabilities`). `nice` execs in place, so the
   pid that cancel and kill target is FFmpeg's. The measured benefit for
   `/healthz` is within this host's noise (§9.4).
6. **The Phase 1 benchmark could not support its own conclusions (replaced).**
   See §9.4: debug binaries, 2 s clips, a polling harness, 7 vs 12 samples.
   `scripts/media_smoke.py` stays as the deterministic correctness smoke;
   `scripts/media_bench.py` is the benchmark.
7. **A racy test and a limit overage (fixed).** The shutdown test waited for the
   scratch dir and then asserted the host's partial output (it only passed by
   microseconds); it now waits for what it asserts. A new host helper pushed a
   function to 63 lines and was split.

### 9.7 Known limits and what Phase 1 deliberately does not do

- **Sub-millisecond `/healthz` during a saturating render was not demonstrated**
  on this shared host (§9.4). The design cannot block it on media state; CPU
  scheduling is the residual. Re-measure on an idle host.
- **`whisper.cpp` was never run against a real model.** None is installed here
  (`/usr/bin/whisper` is a different tool). Word timestamps are covered by a
  stub CLI in tests; transcription needs `whisper_bin` / `whisper_model` (or
  `HUTCH_WHISPER_*`) and there is no auto-discovery or reuse of `hutch-voice`
  models. Callers can instead pass `words` from any STT.
- **Per-source work still repeats per render:** `ffprobe` (~200 ms) and, for
  stream-copy planning, a keyframe scan (~450 ms for 20 s, scales with duration)
  under load. Reusing the probe stored in the project is a follow-up.
- **Stream-copy wall time is mostly not FFmpeg.** FFmpeg itself needs about 16 ms
  for 8 s at 489x; the ~1.1 s wall is host start-up, source probing and output
  verification. The split between those was not measured separately.
- **Out of Phase 1 per §6 (Slice 1A/1B/4):** smart (tracked) reframing (center /
  focus-point crop only); two-pass loudness (single-pass `loudnorm`); karaoke
  word-highlight captions and platform safe zones (static styled ASS/SRT);
  multi-clip stream-copy concatenation (stream copy needs exactly one clip, no
  captions, loudness or overlay, and a source matching the output size);
  automatic CFR normalisation of VFR sources (§7 item 5: the probe detects and
  reports `vfr`, but no render path applies `-fps_mode cfr` yet); a persistent
  idle-timeout host worker.
- **Unix only:** process-group isolation and `nice` are `cfg(unix)`; elsewhere a
  forced kill reaches the host only.
- **Packaging:** the checked-in verified FFmpeg build is the operator's
  GPL-enabled system binary; a distributed build must be the LGPL build approved
  in §7 item 1, and codec patent review remains a separate open item.

