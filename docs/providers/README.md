# API key providers

The full integration matrix — canonical ids, protocol/compatibility, auth
routes and statuses, billing, regional endpoints, capabilities and research-only
entries — lives in [provider-integration-matrix.md](../provider-integration-matrix.md).
Every provider row is registered through `daemon/src/provider/matrix/` and is
read by the same catalog, setup, metadata and router paths.

Hutch connects these hosted providers with an API key through the existing
first-run route, `POST /v1/setup/provider/key` with `{"provider": "<id>",
"key": "...", "model": "..."}` (`model` optional). The key goes to the OS
keychain at `keychain:<service>/<id>` (`hutch` by default; `HUTCH_KEYCHAIN_SERVICE`
isolates it); the provider file keeps only that reference.
Connecting runs one real test request through the router, as before. On a
host without a Secret Service (or with `HUTCH_CREDENTIAL_STORE=file`), the key
is stored encrypted in the Vault at `<app-data>/vault/store.json` (0600) under
the configured Vault master key; the provider file still keeps only the
reference. Vault-backed references (`vault:user/<id>`) work the same way and
add a tamper-evident audit entry on every resolution. Stored keys can
be revalidated with `POST /v1/setup/provider/check` (optional `{"test": true}`
runs a chat probe) and removed with `DELETE /v1/setup/provider/key` or
`hutch-daemon setup {check-key,remove-key}`.

Prerequisites: build `hutch-daemon` (`cargo build -p hutch-daemon`) or run the
CLI with `cargo run -p hutch-daemon -- ...`; the desktop onboarding and
Settings use the live daemon `GET /v1/setup/options` catalog (the CLI
`setup options` prints the same catalog for scripts). On Linux, keys need
`secret-tool` and a running, unlocked Secret Service; on Windows they go to
Credential Manager. Or set `HUTCH_CREDENTIAL_STORE=file`. `curl` and `openssl` must be on `PATH` for live
provider calls. Connect a key from the CLI by piping it on standard input
(never `--key`):

```sh
printf '%s\n' "$OPENROUTER_API_KEY" | cargo run -p hutch-daemon -- setup connect-key --provider openrouter
cargo run -p hutch-daemon -- setup check-key --provider openrouter --test
cargo run -p hutch-daemon -- setup remove-key --provider openrouter
```

| Id | Provider | Requests | Prices and limits from |
| --- | --- | --- | --- |
| `openrouter` | OpenRouter | Chat completions | OpenRouter's models API (unchanged) |
| `anthropic` | Anthropic (Claude API key) | Anthropic Messages | Rate sheet, `anthropic` |
| `openai` | OpenAI | Chat completions | Rate sheet, `openai` |
| `google` | Google Gemini | Gemini's OpenAI-compatible chat completions | Rate sheet, `google` |
| `xai` | xAI | Chat completions | Rate sheet, `xai` |
| `mistral` | Mistral | Chat completions | Rate sheet, `mistral` |
| `deepseek` | DeepSeek | Chat completions | Rate sheet, `deepseek` |
| `groq` | Groq | Chat completions | Rate sheet, `groq` |
| `together` | Together AI | Chat completions | Rate sheet, `togetherai` |
| `fireworks` | Fireworks AI | Chat completions | Rate sheet, `fireworks-ai` |
| `cerebras` | Cerebras | Chat completions | Rate sheet, `cerebras` |
| `moonshot` | Moonshot AI (Kimi) | Chat completions | Rate sheet, `moonshotai` |
| `opencode-go` | OpenCode Go plan | Go's chat completions route | Go's own models list (`/inference/go/v1/models`) |
| `commandcode` | Command Code plan | Provider API chat completions | Rate sheet: `commandcode`, then the model's vendor |
| `opencode` | OpenCode Zen | Chat completions (`/zen/v1`) | Rate sheet `opencode` |
| `minimax` | MiniMax | Chat completions (`/v1`) | Rate sheet `minimax` |
| `kimi` | Kimi Coding | Chat completions (`/coding/v1`) | Rate sheet `moonshotai` |
| `qwen` | Qwen Cloud | Chat completions (DashScope compatible) | Rate sheet `alibaba` |
| `alibaba` | Alibaba Model Studio | Chat completions (DashScope compatible) | Rate sheet `alibaba` |
| `zai` | Z.AI / GLM | Chat completions (`/api/paas/v4`) | Rate sheet `zai`, `zhipuai` |
| `xiaomi` | Xiaomi MiMo | Chat completions (`/v1`) | Rate sheet `xiaomi` |
| `stepfun`, `volcengine`, `tencent`, `qianfan` | StepFun, Doubao, Tencent Cloud, Qianfan | OpenAI-compatible regional hosts | Rate sheet provider keys |
| `cohere`, `synthetic`, `venice`, `arcee`, `gmi` | Cohere, Synthetic, Venice, Arcee, GMI Cloud | OpenAI-compatible or Anthropic-compatible (Synthetic) | Rate sheet or provider catalog |
| `vercel`, `bedrock-mantle`, `litellm`, `nvidia`, `huggingface`, `deepinfra`, `chutes`, `novita`, `kilocode` | Gateways / hosted inference | OpenAI- or Anthropic-compatible shared adapters | Rate sheet or provider catalog |
| `byteplus`, `ollama-cloud` | BytePlus, Ollama Cloud | OpenAI-compatible hosts | Provider catalog / rate sheet (unknown price fails closed) |

Google Gemini now uses the native Gemini API (`gemini_native`,
`x-goog-api-key`), not the OpenAI-compatible shim; its model list is parsed from
the native `models` array and `models/<id>` names are normalized for requests
while ids stay exact. Synthetic and Vercel AI Gateway explicitly use
`anthropic_compatible` rather than being presented as official Anthropic.
`amazon-bedrock`, `anthropic-vertex`, `google-vertex` and `microsoft-foundry`
are registered with honest restricted/unavailable auth statuses until their
cloud signing/ADC adapters are wired; no API-key substitute is offered.

Claude plan sign-in stays prohibited (see `docs/subscriptions/README.md`); an
Anthropic Console API key is the allowed way to use Claude. Claude CLI, Codex
CLI and OpenCode CLI own their login sessions and never receive copied tokens;
`claude-max-proxy` is a separate restricted third-party proxy row, not an
official Anthropic API route. OpenCode Zen and OpenCode Go remain separate
catalogs and billing routes, Moonshot and Kimi Coding keep separate keys and
endpoints, and Qwen Cloud/Coding Plan/Portal token routes are distinct auth
routes with their own billing semantics.

## How prices stay live

The router refuses hand-set metadata, and most providers' models lists carry
no prices or context sizes. For those, Hutch reads the public rate sheet at
`https://models.dev/api.json` at connect time, with no credential attached,
and stores the price with `pricing.source` `provider_rate_sheet`, the value C4
already allows. The provider's own models list is still called with the key,
so a bad key or an unserved model fails the connect. A model the rate sheet
does not price is refused with a message; Hutch never guesses a price.

OpenCode Go's models list carries its own prices and limits, so it is stored as
`provider_models_api`. Go's allowance pays list price, so the computed cost is
the allowance a run used. Command Code bills "at the underlying API rates, no
markup", so its price is the vendor's list price: Hutch looks under the
`commandcode` catalog first, then the vendors in `provider::directory::VENDORS`
order, and uses the first exact model id match.

## Choosing a model

With no `model`, Hutch uses the directory's suggested model where it has one
(OpenRouter, Anthropic, OpenAI keep the defaults they had). For the others it
picks, from the models the key can use, the newest by the rate sheet's release
date that has a live price, calls tools and answers in text. Name a model to
choose another.

## Provider rules Hutch follows

- Every request to a directory provider identifies itself as `Hutch/<version>`,
  including the live models list fetch at connect time.
- OpenCode Go requires a stable session id; Hutch sends `x-opencode-session:
  ses_hutch_<run id>` on direct runs and on ZeroClaw's proxied calls, and a
  setup session on the models list.
- Command Code serves Claude models only on `/messages`; Hutch speaks chat
  completions to it, so those models are refused with a message.
- Gemini's compatible models list names models `models/<id>`; Hutch matches
  both and sends `<id>`.

## Plans and subscription sign-in

OpenCode Go and Command Code have no OAuth flow for third-party apps; their
plan keys are the documented route. `POST /v1/setup/subscriptions/{id}/key`
verifies the key against the plan, then runs the same provider connect (live
metadata, router choice, real test call) as the provider key route. The TUI
plan-key shortcut and the `hutch-daemon setup connect-key` CLI used by the
desktop route plan ids through the same check and subscription record.

## Headless / environment credentials

On a headless Linux host without an unlocked Secret Service, set
`HUTCH_CREDENTIAL_STORE=file` and a Vault master key
(`hutch-daemon vault init --key-file /secure/vault-key.json` and
`HUTCH_VAULT_KEY_FILE=/secure/vault-key.json`), then connect normally; keys are
encrypted in `<app-data>/vault/store.json` and the daemon and desktop share the
same fallback. Provider records may also reference an existing process
environment variable directly with `credential_ref: "env:NAME"` when a key is
supplied by the launcher instead of stored.

### Local and self-hosted profiles

`POST /v1/setup/provider/local` probes actual running services before anything
is recorded and accepts `ollama`, `lmstudio`, `vllm`, `sglang`, `ds4` and
`custom` (`openai-compatible` alias). Their default bases are loopback HTTP;
built-in profiles accept only `127.0.0.1`, `localhost` or `::1`. Custom
endpoints may be loopback HTTP or public HTTPS, reject user info/query/fragment,
resolve DNS through the SSRF guard (blocking private, link-local/metadata,
CGNAT, reserved, multicast and mapped addresses), pin the resolved address and
never follow redirects. `inferrs` is retained in the research matrix only because
no official identity/protocol could be verified; `ds4` was verified as
`antirez/ds4` (OpenAI-compatible local DeepSeek V4 Flash server).

### Reliability and restrictions

- Errors normalize HTTP 400/401/403/404/408/409/413/422/429/5xx, quota/balance,
  model deprecation/rename and vision refusal; `Retry-After` (seconds or HTTP
  date) is honored and billable generation is only auto-retried for explicit
  non-billing rate limits, never after ambiguous timeouts/5xx/partial streams.
- Unavailable/unverified/prohibited auth methods stay labelled with a supported
  alternative: Claude.ai plan sign-in prohibited, Google consumer OAuth and
  Gemini CLI retired/unverified, xAI OAuth/GitHub Copilot/Ollama portal OAuth/
  Kimi Coding terms review unverified or restricted, Cloudflare/Vercel/Mantle
  path/region configuration explicit, Bedrock/Vertex/Foundry cloud identity
  unavailable until signed adapters are wired.
- `GET /v1/providers` carries `group`, `integration_status`, `auth_routes`,
  `billing`, `compatible_of`, `endpoints`, `declared_capabilities` and
  `not_wired`; `?group=` filters the matrix groups. Setup options include the
  hosted API/plan-key list, six local profiles, plan subscriptions and coding
  runtime definitions.

## Not covered

- Amazon Bedrock Converse SigV4 signing, Anthropic/Google Vertex ADC token
  exchange and Microsoft Foundry resource/Entra discovery are registered but not
  wired; their statuses are unsupported/restricted, not placeholders that claim
  to work.
- ZeroClaw's ACP proxy still only forwards chat-completions-compatible wires, so
  agent runs on Anthropic/Gemini-native routes fail closed (direct router runs
  work).
- Native media/search adapters beyond the existing OpenRouter web search are not
  wired; xAI/Minimax/Alibaba/Vydra/BytePlus media capabilities are listed as
  `not_wired` and never advertised as supported.
- Local `providers/*.json` records and the shared onboarding marker show
  openrouter/opencode-go/commandcode connects on 2026-12-17; a full live
  connect of every provider has not been re-run since. Phase 3's GUI proof
  exercised a local provider connect against a scripted local server.

## Foundational architecture (PROVIDER_ARCH)

Hutch separates four concerns around the single existing router:

1. **Model** — provider-independent identity (`canonical_id`, aliases), live
   metadata, context/output limits, pricing, modalities and a conservative
   model-and-route capability matrix (`daemon/src/provider/model.rs`,
   `capability_matrix.rs`). Capabilities cover text/streaming, reasoning and
   effort controls, tools, structured output, parallel calls, image/video/audio
   input and output, transcription, speech synthesis, real-time voice, music,
   web search, embeddings, reranking and persistent execution. Unknown or
   unimplemented capabilities are never advertised as supported.
2. **Provider** — definitions and registration (`provider/definition.rs`,
   `provider/matrix/*`) join the hosted directory, local profiles, coding
   runtimes and subscription surfaces into one protocol/endpoint/auth/runtime
   read model. Canonical ids stay single (`xai`, `google`, `moonshot`; no
   duplicate SpaceXAI/Gemini rows) while routes with distinct accounts,
   subscriptions or billing remain separate (`opencode`/`opencode-go`,
   `moonshot`/`kimi`).
3. **Authentication** — account-scoped credential profiles
   (`provider/auth/*`) store only references and non-secret metadata in
   `<app-data>/accounts/profiles.json` (versioned, migrated from legacy
   provider records without copying secrets). API keys, plan keys, OAuth token
   bundles, provider-owned CLI sessions, cloud identity, environment references
   and unauthenticated local endpoints are distinct kinds; CLI/OAuth/cloud auth
   is never silently treated as an API key. Multiple accounts per provider can
   be listed, selected and removed; removal deletes a keychain slot only when no
   other profile shares it. Expired profiles fail closed; refresh is serialized
   by a per-account gate. Secrets stay in the OS keychain or the permissioned
   fallback file and never enter profiles, logs, transcripts, process arguments
   or frontend payloads.
4. **Execution runtime** — independently selectable runtime definitions
   (`provider/runtime.rs`, `runtime_store.rs`) for the direct HTTP router,
   ZeroClaw ACP, OpenCode ACP, native CLI, Codex, local OpenAI-compatible
   endpoints, enterprise inference, unified gateways and managed cloud.
   Selection is stored in `<app-data>/runtimes.json` and never changes the
   model or credential. Unwired architecture entries are visible but rejected
   as unavailable. Native CLI execution uses a validated spec
   (`provider/runtime_cli.rs`): no inherited environment, explicit allowlist,
   bounded timeout/output, cancellation flag, secrets only on stdin and refused
   in arguments/environment.

### Read model and routes

- `GET /v1/providers?category=hosted|local|subscriptions&capability=<name>&group=<group>`
  — directory with counts (50 hosted-category definitions, 6 local, 4
  subscription; 42 API/plan-key connectable hosted entries), honest connection
  status, explicit auth-route/billing metadata and no secrets.
- `GET /v1/providers/{id}` and `GET /v1/providers/{id}/models` — provider
  detail with protocol, auth methods, runtimes, model identity, route
  capabilities and `metadata_freshness` (`live`, `stale`, `pinned`,
  `unverified`; only `live` is verified live metadata).
- `GET /v1/providers/{id}/accounts`,
  `POST /v1/providers/{id}/accounts/select`,
  `DELETE /v1/providers/{id}/accounts/{account_id}` — account profile metadata
  management. `POST /v1/setup/provider/key` and
  `POST /v1/setup/subscriptions/{id}/key` accept optional `account_id` and
  `label` to store a new account-scoped key slot.
- `GET /v1/runtimes`, `POST /v1/runtimes/selection` — runtime catalog and
  independent default/per-assistant selection.

C4 is `1.4.0` (additive explicit compatible/native protocol ids and
organization/project/api-version provider fields; older records remain valid
and migrate on load). C1 is `1.23.0` (additive provider catalog, account,
runtime and integration-matrix fields plus media, generation-job and search
routes). Provider errors normalize to stable classes with a bounded retry
policy (`provider/error.rs`); auth, route-prohibition and request errors fail
closed.

## Media, speech, music and search providers

Media generation, speech/transcription, music and provider-selectable web search
are documented in [../media-providers.md](../media-providers.md). They reuse the
existing credential-store allowlist, account-profile store, policy/spend gates,
media service and artifact workflow; they do not add a parallel media or audio
engine. The Desktop provider directory and TUI catalog read the daemon routes
`GET /v1/media/providers`, `GET /v1/websearch` and `GET /v1/providers`; keys are
stored by reference only and never returned to clients. Live cloud provider and
search verification is currently blocked without configured credentials, and
ComfyUI is not installed in this environment; see the verification status and
troubleshooting tables in `../media-providers.md`.
