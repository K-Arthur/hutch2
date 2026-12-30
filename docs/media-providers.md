# Media, speech and search providers

This document is the operator and contributor contract for the media provider
registry, asynchronous generation jobs, speech/audio routes, provider-selectable
web search and the Desktop/TUI provider experience. The model-provider matrix
remains in [provider-integration-matrix.md](provider-integration-matrix.md).

Live verification status in this environment is explicit at the bottom; no
provider is reported connected without a real check.

## 1. Media provider registry

Registered in `daemon/src/media/providers/` (static capability catalog, auth
routes, independent role selection, verification records). Capability states
are explicit and never promoted silently:

- `supported`: a wired adapter implements the operation.
- `conditional`: the provider delegates the operation to a user-selected model
  (fal model path) or ComfyUI workflow; Hutch cannot verify it without that
  model/workflow.
- `unverified`: upstream documents the capability, but this build does not wire
  or verify it. Generation for an unverified capability is refused.
- `unsupported`: not offered by this provider; controls that rely on it are
  refused with `control_not_supported`.

| Canonical id | Display | Categories | Wired capabilities | Auth / verification |
| --- | --- | --- | --- | --- |
| `openai-media` | OpenAI media | image, video, speech | image generation/edit/variations/understanding, image reference inputs; video text/image-to-video, duration/resolution/aspect controls; speech synthesis with voice, transcription with language | Platform API key `keychain:<service>/openai-media/<account>`; read check `GET /v1/models` |
| `google-media` | Google media | image, video, speech | Gemini image generation/edit/understanding with reference images; inline-video understanding; Veo text/image-to-video with duration/resolution/aspect controls; TTS with voice; audio transcription/speech recognition with language | Gemini API key; read check `GET /v1beta/models` |
| `xai-media` | xAI media | image, video | image generation, chat image understanding, reference inputs; Grok Imagine video text/image-to-video, extension/editing, duration/resolution/aspect controls | xAI API key; read check `GET /v1/models` |
| `minimax-media` | MiniMax media | image, video, speech, music | image generation with subject reference; Hailuo video text/image-to-video with duration/resolution/aspect; `t2a_v2` speech with voice; `music_generation` | API key; **no verified read-only check** — billable smoke required before generation |
| `fal` | fal | image, video, speech | conditional on the selected fal model path: image generate/edit/variations/reference, video text/image-to-video, extension/editing and controls, TTS, transcription | API key (`Key <key>`); **no verified read-only check** — billable smoke required |
| `comfyui` | ComfyUI | image, video | conditional on operator-supplied API-format workflow: image/video generation, edit, variation, controls, speech, transcription, music | Local endpoint; optional bearer token at `keychain:<service>/comfyui`; probe `GET /system_stats` + `GET /object_info` |
| `runway` | Runway | image, video, speech | Gen-4 text-to-image with reference images, image-to-video, video-to-video editing, text-to-speech with voice, duration/resolution/aspect controls | API key + `X-Runway-Version`; **no verified read-only check** — billable smoke required |
| `pixverse` | PixVerse | video | text-to-video, image-to-video, duration/resolution/aspect controls (extension/editing are `unverified`) | API key (`API-KEY` + `Ai-trace-id`); **no verified read-only check** — billable smoke required |
| `deepgram` | Deepgram | speech | pre-recorded listen recognition/transcription with diarization/language, Aura TTS with voice selection; live streaming/realtime are `unverified` | API key (`Token <key>`); read check `GET /v1/projects` |
| `elevenlabs` | ElevenLabs | speech, music | streaming TTS with voice/language, Scribe transcription/diarization, Music generation with duration and instrumental controls; realtime WebSocket and style/vocal controls are `unverified` | API key (`xi-api-key`); read check `GET /v1/user` |

Model IDs are never invented. The request must name the exact model (or fal
model path); ComfyUI uses a workflow instead. Model-specific capabilities
remain the operator's responsibility for fal/ComfyUI and are marked
`conditional`. `image_understanding` uses each provider's chat/vision route;
`video_understanding` is wired only for Google inline video (15 MiB inline cap;
Files API upload is not wired).

### Accounts and credentials

- API keys are stored by reference under
  `keychain:<keychain-service>/<provider-id>/<account-id>` (`hutch` by default)
  through the existing allowlisted `provider_key` credential operations. The
  key value is never returned by any route or UI.
- Multiple accounts per provider are supported: `POST
  /v1/media/providers/{id}/key` accepts `account_id` and `label`, and accounts
  can be listed, selected or removed without touching other providers.
- Key replacement for providers with a read check is verified before the new
  account becomes usable; a failed check restores the previous key or removes
  the new one. Providers with `billable_smoke_required` store the key and stay
  `unverified` (`verified: false`, `verification_required: true`) until an
  explicit smoke verification is performed.
- Expired account profiles fail closed; credentials are resolved only through
  `CredentialStore`.

### Connection verification

- `POST /v1/media/providers/{id}/check` runs the adapter's read check (OpenAI,
  Google, xAI, Deepgram, ElevenLabs) or local probe (ComfyUI) and records a
  timestamped verification entry in `<app-data>/media/providers/verification.json`.
  Failures clear the verification entry and return the normalized provider
  error. Billable-smoke providers return `verification_required` — they are
  never auto-verified or charged implicitly.
- Generation refuses any provider without a matching verification entry
  (`provider_not_verified`).

### Local endpoint configuration

`PUT /v1/media/providers/comfyui/endpoint` with `{"base_url": "..."}` validates
the endpoint through the shared SSRF guard: loopback `http://` or public
`https://` only, no userinfo/query/fragment; private/link-local/metadata/CGNAT
addresses are rejected and every resolved address is checked. Saving an
endpoint clears the local verification so the server must be probed again.
The default is `http://127.0.0.1:8188`; no ComfyUI installation is assumed, and
`/object_info` must report an installed output node class (SaveImage,
PreviewImage, SaveAudio, SaveVideo, VHS_VideoCombine or similar).

ComfyUI workflows are validated before submission: JSON object, <= 300 nodes,
<= 256 KiB, every node has a valid id, `class_type`, and `inputs` object, at
least one output node, and `Load*` node string inputs may not contain traversal,
absolute paths, URL schemes or `file:`. Node errors returned by `/prompt` fail
the job explicitly. Outputs are retrieved only from `/view` for filenames in
the history result (no traversal), with the optional local bearer token.

### Independent selection

`GET /v1/media/providers` returns the directory with category/capability/search
filters, account metadata, verification state, `connection_state`
(`connected`, `unverified`, `disconnected`, `ambiguous`), `configured_endpoint`
and `effective_endpoint`. `POST /v1/media/selection` stores independent roles
`image`, `video`, `speech`, `transcription`, `music` in
`<app-data>/media/providers/selection.json`; a provider can only be selected
for a role when it supports the corresponding capability.

## 2. Asynchronous generation jobs

Routes (bearer-gated loopback channel):

| Route | Behavior |
| --- | --- |
| `POST /v1/media/generation` (alias `/v1/media/generate`) | Validate, disk-check, authorize and enqueue; `202` returns a job snapshot. Supports `Idempotency-Key` header or `idempotency_key` body field (<=128 chars). |
| `GET /v1/media/generation/jobs` | Recent jobs newest first with running/in-flight counts. |
| `GET /v1/media/generation/jobs/{job_id}` | Durable job snapshot (state, progress, request, remote handle, output, usage, error, provenance). |
| `POST /v1/media/generation/jobs/{job_id}/cancel` | `202` sets `cancelling`; the worker calls the provider cancel route where supported and records cancel warnings when a provider has no cancellation endpoint. Terminal jobs return `409 job_terminal`. |
| `GET /v1/media/events` | Existing global media SSE stream also carries `media.generation` events. |

States: `queued → submitting → pending/running → downloading → completed`, or
`failed`/`cancelled`/`cancelling`. A job becomes `completed` only after the
payload passes validation and is stored as an artifact.

### Limits and controls

- Inputs are workspace-relative (or under `<app-data>/media`) files only; no
  provider URLs are accepted as inputs. Images: PNG/JPEG/WebP up to 8 MiB, at
  most 4 reference images. Audio: WAV/MP3/OGG/FLAC/M4A/WebM up to 25 MiB.
  Video: MP4/WebM/AVI up to 200 MiB. Sniffed MIME must match the requested kind.
- Prompt <= 8000 chars, no NUL. Video duration <= 30 s, music <= 300 s.
  Aspect ratios and resolutions are allowlisted.
- Controls are validated against the provider's capability matrix (for example
  `duration_s` on MiniMax music requires `music_duration_control`, which is not
  wired; `style`/`vocal` are refused until a provider supports them).
- Paid providers require `confirm_billable: true`. If policy caps for pay are
  configured and provider pricing is not verified, submission fails closed with
  `spend_cap_unknown` rather than pre-authorizing an unknown cost. Local
  ComfyUI jobs are not billable.
- Concurrency: at most 2 jobs running globally and 2 per provider; queue
  capacity 16 (`429 generation_queue_full`). Workers wait on a condition
  variable and release slots on every terminal transition.

### Retries, timeouts and recovery

- Submission is never retried after an ambiguous transport/timeout error; the
  job fails with `generation_submit_ambiguous` explaining that resubmission was
  prevented to avoid duplicate billing. Idempotency keys return the existing
  job instead of submitting again.
- Polling uses exponential backoff (400 ms → 15 s cap), honors `Retry-After`
  from 429/5xx responses, and stops at the job deadline (15 minutes) with
  `generation_timeout`, attempting the provider cancel route first.
- Durable records live under `<app-data>/media/generation/jobs/` with an
  idempotency map in `idempotency.json`. On daemon start: jobs that hold a
  remote handle resume polling without resubmitting; jobs interrupted before a
  remote handle fail with `generation_interrupted` and are not resubmitted.
  Abandoned temp files older than 24 hours are swept.

### Output validation and artifacts

- Downloads use `HttpTransport::fetch_bytes` after URL policy validation
  (https public or loopback for ComfyUI; query strings allowed for provider
  paths such as `/view?filename=...`; redirects are never followed). Size caps:
  images 64 MiB download / 8 MiB validated, video 512 MiB, audio 128 MiB.
- Images are re-inspected with the shared image codec (PNG/JPEG/WebP header,
  dimensions <= 8192, EXIF stripped). Video/audio are staged to a 0600 temp file
  and probed by the real `hutch-media` host (duration required, video <= 120 s,
  audio <= 600 s). HTML/JSON error bodies disguised as media fail with
  `output_unsupported_media`/`output_invalid_image` and never become completed
  artifacts.
- Validated bytes are content-addressed as `<app-data>/media/artifacts/<sha>.<ext>`
  and mirrored to `<workspace>/.hutch/artifacts/media/<sha>.<ext>` with a
  `<sha>.meta.json` sidecar. The job snapshot output carries `mime`,
  `extension`, `bytes`, `width`, `height`, `duration_s`, `sha256`,
  `path`, and `workspace_path`; provenance records provider, operation, model,
  request digest, provider job id, seed, usage and timestamps. A terminal record
  is appended to the transcript store under `hutch:media.generation`.
- Cancellation and failure remove temporary files; partial outputs are never
  published as completed artifacts.

## 3. Speech and music

Speech/audio operations use the same job engine and artifact validation:
`speech_recognize`, `transcribe`, `speak`, `music_generate` (plus image/video
operations listed above). Deepgram listen and Aura TTS and ElevenLabs streaming
TTS/Scribe/Music return inline or downloaded audio through the same MIME and
duration validation. Streaming uses `HttpTransport::send_stream` with a hard
byte cap. Real-time WebSocket speech (OpenAI Realtime, Deepgram live, ElevenLabs
realtime) is explicitly `unverified`; there is no parallel audio engine in the
daemon — local voice continues to use `voice/` and cloud calls use the provider
adapter layer.

## 4. Provider-selectable web search

Search remains the `web_search` Hutch tool: skill opt-in, first-use gate, C2
policy/approvals, spend caps and provenance are unchanged. The provider is
configured by the operator, not chosen by the model.

- Config file: `<app-data>/websearch/config.json` (`schema_version` `1.0.0`),
  managed via `GET /v1/websearch`, `GET /v1/websearch/providers`,
  `PUT/POST /v1/websearch/config`, `POST/DELETE /v1/websearch/providers/{id}/key`.
  Fields: `provider`, optional `credential_ref` (must be the provider's dedicated `keychain:<service>/<id>` search slot), `max_results`,
  `freshness` (`pd|pw|pm|py`), `depth` (`fast|balanced|deep`). Missing config
  defaults to `openrouter` so existing installations behave identically.
- Providers:
  - `openrouter` — existing hosted `openrouter:web_search` (Exa engine), uses
    the configured OpenRouter provider account; no freshness/depth controls.
  - `brave` — `GET https://api.search.brave.com/res/v1/web/search`,
    `X-Subscription-Token`, count <= 20, freshness, `page_age` publication
    timestamps; no depth control; cost unknown (provider-billed).
  - `exa` — `POST https://api.exa.ai/search`, `x-api-key`; depth maps
    fast→keyword, balanced→auto, deep→neural; freshness→`startPublishedDate`;
    highlights, timestamps, score, `costDollars.total` when returned.
  - `tavily` — `POST https://api.tavily.com/search`, bearer auth; depth
    fast/balanced→basic, deep→advanced; freshness→days; `published_date`,
    score, credits in usage (USD cost unknown).
- Results normalize to `title`, `url` (http/https only), `snippet`,
  `published_at`, `source`, `author`, `score`, `language`; output lines include
  citations, publication timestamps and source. Raw transcript records include
  provider, host, freshness/depth, result count, per-result/search cost,
  pricing availability, credits and the privacy notice.
- Missing keys, 401/403, 429 with `Retry-After`, 5xx and malformed responses
  fail closed with normalized codes (`search_key_missing`, `search_auth_failed`,
  `search_rate_limited`, `search_provider_unavailable`, `search_invalid_response`);
  keys are redacted from messages. There is no silent fallback to another
  provider. All providers are third parties outside Zero Data Retention
  routing and the tool receipt/disclosure says so.

## 5. Desktop and TUI

- Desktop Settings > Connections now renders the live provider directory
  (model, media, search) from the daemon through Tauri commands in
  `clients/desktop/src-tauri/src/commands_providers.rs`: category navigation,
  search and capability filters, connection/verification badges, account
  select/remove, key connect/add-account forms, ComfyUI endpoint form, check
  button, media role selection, search provider/key/defaults, runtime default,
  and recent generation job states with errors. Existing model key and
  subscription sign-in panels remain below. The frontend never calls a provider
  API or handles credentials directly; keys are posted once to the daemon and
  never returned.
- TUI Providers displays the same daemon catalog sections (`/v1/providers`,
  `/v1/media/providers`, `/v1/websearch`) alongside the key records and models;
  unavailable routes render an explicit unavailable line.
- Loading, offline/daemon-unreachable, disconnected, unverified, key missing,
  expired credential, quota/spend refusal, unsupported capability and failed
  generation states are rendered from real daemon state. No connected status,
  model catalog, subscription eligibility or capability is synthesized.
- Visual reference: existing design file `lqUxHTLyVIWyqEMw2Fwo1G`, page
  `02 Desktop app`, section `AM · Providers` (directory, detail, sign-in/plan,
  accounts/models/runtimes/routing/diagnostics/states). No new design system was
  introduced.

## 6. Real verification status (2026-12-29)

Completed with real execution:

- Daemon/media/search/desktop/TUI builds and unit tests (see `CHANGELOG.md`).
- End-to-end generation jobs through the real daemon channel, policy/store,
  media service, loopback HTTP transport and artifact workflow using a local
  loopback ComfyUI-protocol test server: completion, idempotency (no duplicate
  prompt submission), invalid-payload rejection, and cancellation/interrupt.
- Isolated search backend tests exercise normalization, cost attribution,
  Retry-After/auth error mapping and control validation with an injected HTTP
  transport (unit level, not live provider proof).
- Shared network guard tests (query-bearing provider request URLs allowed;
  base endpoints still reject queries/fragments; SSRF address checks unchanged).

BLOCKED / UNVERIFIED in this environment (kept disconnected or unverified; no
fake service substituted):

- No API keys/sessions exist in the keychain or environment for OpenAI,
  Google, xAI, MiniMax, fal, Runway, PixVerse, Deepgram or ElevenLabs; no live
  media/speech/music request was made and no billing occurred.
- MiniMax, fal, Runway and PixVerse also lack a verified read-only check
  endpoint; they remain `unverified` with a billable-smoke requirement.
- ComfyUI is not installed/running on `127.0.0.1:8188` and no real ComfyUI
  server or custom nodes were available; the adapter's probe/workflow/output
  path is tested only against a local protocol test server.
- No Brave, Exa or Tavily search key is configured, and no OpenRouter key is
  present; live web search verification is untested. The existing OpenRouter
  hosted search path remains wired and its policy tests pass.

## 7. Troubleshooting

| Symptom | Meaning / recovery |
| --- | --- |
| `provider_not_verified` | Run `POST /v1/media/providers/{id}/check`; for MiniMax/fal/Runway/PixVerse a billable smoke must be explicitly performed before enabling. A failed check leaves the account unverified. |
| `provider_not_connected` / `provider_key_missing` | Add a key in Desktop Settings > Connections or `POST /v1/media/providers/{id}/key`; verify the OS keychain is available (`HUTCH_CREDENTIAL_STORE=file` uses the 0600 file fallback). |
| `verification_required` | Provider has no read-only check endpoint; Hutch refuses to invent one. |
| `confirmation_required` | Paid generation requires `confirm_billable: true`; the UI/API caller must show which account/provider will be billed. |
| `spend_cap_unknown` | Pay caps are configured but provider pricing is not verified; lower/remove caps or wait for a verified price source. |
| `capability_not_supported` / `control_not_supported` | The provider does not support that operation/control in this build; check the capability matrix in `GET /v1/media/providers/{id}`. |
| `comfyui_no_nodes` / `comfyui_missing_output_nodes` | ComfyUI answered but has no installed nodes/output class. Provision ComfyUI and custom nodes, then re-check the endpoint. |
| `comfyui_workflow_invalid` | Workflow failed structure/path/output validation or `/prompt` returned node errors; fix the workflow. |
| `generation_submit_ambiguous` | Transport failed during submission; Hutch did not retry to avoid duplicate billing. Check the provider dashboard before explicitly resubmitting. |
| `generation_timeout` | Deadline elapsed; remote cancel was attempted when supported. Resume/retry is an explicit new job. |
| `output_unsupported_media` / `output_invalid_image` / `output_probe_failed` | Provider returned an HTML/JSON error or corrupt/oversized media; job failed and no artifact was published. |
| `search_key_missing` / `search_auth_failed` / `search_rate_limited` | Configure or replace the search key, or wait for the reported Retry-After. Missing key never falls back to another provider. |
| `media_host_missing` | Build `hutch-media` beside the daemon; video/audio artifact validation requires the real host probe. |

## 8. Routes summary

- Media providers: `GET /v1/media/providers?category=&capability=&search=`,
  `GET /v1/media/providers/{id}`, `GET /v1/media/providers/{id}/accounts`,
  `POST /v1/media/providers/{id}/key`, `POST /v1/media/providers/{id}/check`,
  `PUT /v1/media/providers/{id}/endpoint`,
  `POST /v1/media/providers/{id}/accounts/select`,
  `DELETE /v1/media/providers/{id}/accounts/{account_id}`,
  `POST/PUT /v1/media/selection`.
- Generation: `POST /v1/media/generation`, `GET /v1/media/generation/jobs`,
  `GET /v1/media/generation/jobs/{job_id}`,
  `POST /v1/media/generation/jobs/{job_id}/cancel`, `GET /v1/media/events`.
- Search: `GET /v1/websearch`, `GET /v1/websearch/providers`,
  `POST/PUT /v1/websearch/config`, `POST/DELETE /v1/websearch/providers/{id}/key`.
- Runtime selection: `GET /v1/runtimes`, `POST /v1/runtimes/selection` (existing).
- Model providers remain on `GET /v1/providers`, `/v1/providers/{id}` etc.
