# Hutch provider integration matrix

Audit date: 2026-12-29 (UTC). This is the implementation matrix for the
provider integrations registered in `daemon/src/provider/matrix/` and exposed
through `GET /v1/providers`, `GET /v1/setup/options` and the shared router.

Sources checked before registration:

- ZeroClaw research snapshot (`.agent/research/zc-master`, Apache-2.0 elected),
  especially `factory.rs`, `catalog.rs`, `openai_codex.rs`, `copilot.rs`,
  `bedrock.rs`, `gemini.rs`, `anthropic.rs`, `compatible.rs` and auth modules.
- OpenClaw docs at `openclaw/openclaw` `3ac1c54a0c5dee8584acdfd225df3fc69490db64`
  (`docs/providers/*.md` and plugin references), used as protocol/auth reference
  only; no Node runtime or client ids are copied.
- First-party documentation linked from the provider entries in that snapshot;
  fetch dates are recorded in provider notes.

Statuses: **supported** (shared adapter wired), **partial** (works with a named
gap), **restricted** (terms/eligibility or a policy rule blocks the route),
**unverified** (documented upstream but not verified/enabled here),
**unsupported** (adapter not wired), **deprecated**.

## Shared architecture rules

- One `ProviderIntegration` record per canonical id in
  `daemon/src/provider/matrix/`; entries are split across
  `first_party/{western,coding,chinese}.rs`, `enterprise.rs`, `gateways.rs`,
  `local.rs` and `subscriptions.rs`. No directory enum or single file holds all
  provider logic.
- Authentication is an explicit list of `AuthRoute`s (kind, status, billing,
  note, supported alternative). Restricted, prohibited and unverified routes
  are never advertised as connectable; unverified/prohibited flows expose a
  supported alternative.
- Protocols distinguish native APIs from compatibility shims:
  `openai_chat_completions`, `openai_compatible`, `anthropic_messages`,
  `anthropic_compatible`, `gemini_native`, `bedrock_converse`,
  `bedrock_mantle`, `vertex_anthropic`, `azure_openai`, local native and
  runtime protocols. `compatible_of` names the first-party API a shim follows.
- Model ids are discovered live from the provider's models API (or native
  Gemini/Ollama shapes) and preserved exactly; missing live prices fail closed
  and are never guessed. Provider catalogs that publish no model list are not
  filled with invented ids.
- Accounts are profile-scoped (`<app-data>/accounts/profiles.json`): multiple
  accounts per provider, separate API-key, plan-key, OAuth, CLI-session and
  cloud-identity profiles, expiry checks and a single-flight refresh gate.
- Billing is explicit per provider and route: pay-as-you-go, subscription,
  plan allowance, cloud metered, gateway, local or third-party. A subscription
  or plan allowance is never treated as unlimited usage.
- Endpoint safety: built-in local profiles accept only loopback HTTP; custom
  endpoints accept loopback HTTP or public HTTPS; remote HTTPS validates every
  resolved address (blocking loopback, private, link-local/metadata, CGNAT,
  reserved, multicast and mapped addresses), pins curl's resolved address and
  never follows redirects. `http://` is refused for non-loopback hosts.
- Reliability: normalized errors cover 400/401/403/404/408/409/413/422/429/5xx,
  billing/quota, model deprecation/rename and vision/modality refusal;
  `Retry-After` is parsed (seconds or HTTP date) and billable generation is not
  blindly retried after ambiguous timeouts/5xx/stream interruptions.
- Coding runtimes own their login sessions. Claude CLI, Codex CLI and OpenCode
  CLI definitions never read, copy, refresh or forward their private tokens;
  prompts travel on stdin under the bounded CLI allowlist.

## A. First-party model providers and coding runtimes

| Canonical id | Display | Protocol | Auth routes (status) | Billing | Runtime / discovery | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `opencode` | OpenCode Zen | OpenAI-compatible `/zen/v1` | API key (supported); browser OAuth (unverified, no own client); CLI session (supported) | Pay-as-you-go | Direct + OpenCode ACP; live `/models` | Separate from Go; Zen curated catalog |
| `opencode-go` | OpenCode Go | OpenAI-compatible `/inference/go/openai/v1` | Plan key (supported); browser sign-in (unverified) | Plan allowance | Direct; models `/inference/go/v1/models` + session header | Separate subscription/catalog; Zen key does not unlock Go |
| `anthropic` | Anthropic | Anthropic Messages native | API key (supported); Claude CLI session (partial, CLI owns login); Claude.ai plan OAuth (prohibited) | Pay-as-you-go / CLI subscription | Direct; rate sheet | Workspace header supported; ACP proxy still fails closed |
| `claude-cli` | Claude CLI | Native CLI runtime | CLI session (supported) | Subscription | Bounded CLI spec only; not router-enabled yet | Owns `~/.claude` login; no token extraction |
| `claude` | Claude plan | Anthropic Messages | Claude.ai plan OAuth (prohibited) | Subscription | None | Prohibited; use Anthropic API key or Claude CLI login |
| `claude-max-proxy` | Claude Max API proxy | OpenAI-compatible `127.0.0.1:3456/v1` | Community proxy (restricted) | Third-party | Direct (not connectable) | Third-party npm proxy, not official Anthropic; no cookie/token extraction or subscription bypass |
| `google` | Google Gemini | Gemini native `/v1beta` | Gemini API key (supported); Google AI Ultra consumer OAuth (unverified) | Pay-as-you-go | Direct; native `models` list via `x-goog-api-key` | Consumer CLI OAuth deliberately not implemented pending current Google terms |
| `gemini-cli` | Gemini CLI | Native CLI runtime | Consumer CLI OAuth (unavailable) | Subscription | Deprecated | `gemini_cli` retired upstream; use Gemini API key or Vertex ADC |
| `openai` | OpenAI | OpenAI chat completions; Responses verified per model | Platform API key (supported); Sign in with ChatGPT (partial); Codex CLI login (restricted) | Pay-as-you-go / separate plan | Direct + Codex runtime entry; org/project headers | ChatGPT/Codex plan billing stays separate from API key |
| `chatgpt` | ChatGPT | OpenAI Responses | Sign in with ChatGPT (partial); Codex CLI login (restricted) | Subscription | Direct + Codex runtime entry | Existing PKCE sign-in is check-only; cannot run tasks yet; never reads `~/.codex/auth.json` |
| `minimax` | MiniMax | OpenAI-compatible `/v1` | API key (supported); Coding Plan portal OAuth (unverified) | Pay-as-you-go / plan | Direct; intl + CN hosts | Anthropic-compatible `/anthropic` noted; shared OpenAI wire used |
| `moonshot` | Moonshot AI (Kimi) | OpenAI-compatible `/v1` | API key (supported) | Pay-as-you-go | Direct; intl + CN hosts | General models only |
| `kimi` | Kimi Coding | OpenAI-compatible `/coding/v1` | Membership key (supported) | Subscription allowance | Direct | Separate id/key/endpoint; terms review pending (partial) |
| `qwen` | Qwen Cloud | OpenAI-compatible compatible-mode | Cloud API key (supported); Coding Plan key (partial); Portal token OAuth (unverified) | Pay-as-you-go / plan / portal | Direct; intl, CN, coding-intl endpoints | Never reads `~/.qwen/oauth_creds.json`; routes stay separate |
| `alibaba` | Alibaba Model Studio | OpenAI-compatible compatible-mode | Model Studio key (supported) | Pay-as-you-go | Direct; intl + CN | Shared key format with Qwen; own provider row; Wan video not wired |
| `zai` | Z.AI | OpenAI-compatible `/api/paas/v4` | General API key (supported); Coding Plan key (partial) | Pay-as-you-go / plan | Direct; global + CN; general + coding endpoints | Canonical id `zai`; aliases `glm`, `zhipu`, `bigmodel`; GLM is the model family |
| `xiaomi` | Xiaomi MiMo | OpenAI-compatible `/v1` | Pay-as-you-go key (supported); Token Plan key (restricted) | Pay-as-you-go / token plan | Direct; payg + CN/SGP/AMS token-plan endpoints | Token Plan stays restricted to OpenCode ACP under Hutch's token-plan rule |
| `stepfun` | StepFun | OpenAI-compatible `/v1` | API key (supported); Step Plan key (partial) | Pay-as-you-go / plan | Direct; CN + intl; standard + plan endpoints | Step Plan allowance tracked separately |
| `volcengine` | Volcengine (Doubao) | OpenAI-compatible `/api/v3` | ModelArk key (supported); coding plan (partial) | Pay-as-you-go / plan | Direct; general + coding endpoints | Static upstream catalog; Hutch accepts only live-listed model ids |
| `tencent` | Tencent Cloud | OpenAI-compatible | TokenHub key (supported); TokenPlan key (partial) | Pay-as-you-go / plan | Direct; TokenHub CN/global + TokenPlan | Hunyuan models; never fabricates ids |
| `qianfan` | Qianfan (Baidu) | OpenAI-compatible `/v2` | API key (supported) | Pay-as-you-go | Direct; rate sheet | Pricing fails closed if absent |
| `cohere` | Cohere | OpenAI-compatible `/compatibility/v1` | API key (supported) | Pay-as-you-go | Direct | Rerank/embeddings not wired |
| `synthetic` | Synthetic | Anthropic-compatible `/anthropic/v1` | API key (supported) | Pay-as-you-go | Direct; Anthropic wire | Explicit compatible-of `anthropic`, not official Anthropic |
| `venice` | Venice AI | OpenAI-compatible `/api/v1` | API key (supported) | Pay-as-you-go | Direct | Native tools not guaranteed |
| `arcee` | Arcee AI | OpenAI-compatible `/api/v1` | API key (supported) | Pay-as-you-go | Direct | Partial while pricing maps live |
| `vydra` | Vydra | OpenAI-compatible `/api/v1` | API key (restricted) | Third-party | Media-generation only; no chat/media adapter wired | Unsupported in core; capabilities are never advertised |
| `gmi` | GMI Cloud | OpenAI-compatible `/v1` | API key (supported) | Pay-as-you-go | Direct | Aliases `gmi-cloud`, `gmicloud`; partial pricing |
| `github-copilot` | GitHub Copilot | OpenAI chat completions | GitHub device OAuth (restricted) | Subscription | Not connectable | Token exchange/editor headers not wired; terms/security review |
| `xai` | xAI (Grok) | OpenAI chat completions `api.x.ai/v1` | API key (supported); SuperGrok/X Premium OAuth (unverified) | Pay-as-you-go / subscription | Direct | Search, code, image, video and speech capabilities are recognised but not wired; never advertises them |
| `mistral` | Mistral | OpenAI-compatible `/v1` | API key (supported) | Pay-as-you-go | Direct | Audio/TTS/STT not wired |
| `deepseek` | DeepSeek | OpenAI-compatible `/v1` | API key (supported) | Pay-as-you-go | Direct; 1–100 effort dialect | Media/search not wired |
| `commandcode` | Command Code | OpenAI-compatible `/provider/v1` | Plan key (supported) | Plan allowance | Direct; session header | Claude models refused (served only on `/messages`) |

## B. Enterprise clouds, hosted inference and gateways

| Canonical id | Protocol | Auth (status) | Runtime / discovery | Notes |
| --- | --- | --- | --- | --- |
| `amazon-bedrock` | Bedrock Converse | AWS SigV4 / credential chain (unavailable) | Enterprise runtime entry; regional hosts | Unsupported until SigV4 adapter is wired; no API-key substitute |
| `amazon-bedrock-mantle` | OpenAI-compatible Mantle | AWS bearer token (supported); IAM chain bearer (unverified) | Direct; regional hosts | Claude on Mantle requires Anthropic wire (not mapped yet); partial |
| `anthropic-vertex` | Vertex Anthropic | GCP ADC (unavailable) | Enterprise/managed runtime entries | Restricted; project/location rawPredict and ADC token exchange not wired |
| `google-vertex` | Gemini native | GCP ADC (unavailable) | Enterprise/managed runtime entries | Restricted; use Gemini API key route instead |
| `microsoft-foundry` | OpenAI chat completions | Foundry key (unverified); Entra via `az` (unavailable) | Enterprise/managed runtime entries | Restricted: resource/deployment-specific base URL required; MAI images not wired |
| `cloudflare-ai-gateway` | Anthropic-compatible | Cloudflare gateway provider key (unverified) | Gateway path template requires account/gateway ids | Unverified; `cf-aig-authorization` header and path configuration not wired |
| `vercel` (`vercel-ai-gateway`) | Anthropic-compatible `/v1` | API key (supported) | Direct; `/v1/models` | Official gateway adapter; one key routes upstream; compatible-of `anthropic` |
| `openrouter` | OpenAI-compatible | API key (supported) | Direct; `/models` + endpoint rates | Existing endpoint price/ZDR rules; web search wired; media not wired |
| `clawrouter` | OpenAI-compatible `/v1` | API key (supported) | Direct; `/v1/catalog` + `/v1/usage` | Credential-scoped catalog/quota mapping pending (partial) |
| `litellm` | OpenAI-compatible localhost | Virtual key (supported) | Direct; `/v1/models` | Self-hosted gateway; custom base URL supported; pricing proxy-dependent (partial) |
| `groq` | OpenAI-compatible `/openai/v1` | API key (supported) | Direct | Whisper transcription not wired |
| `cerebras` | OpenAI-compatible `/v1` | API key (supported) | Direct | |
| `together` | OpenAI-compatible `/v1` | API key (supported) | Direct | |
| `fireworks` | OpenAI-compatible `/inference/v1` | API key (supported) | Direct | |
| `nvidia` | OpenAI-compatible `/v1` | API key (supported) | Direct | |
| `huggingface` (`hf`) | OpenAI-compatible router `/v1` | Hub token (supported) | Direct | |
| `deepinfra` | OpenAI-compatible `/v1/openai` | API key (supported) | Direct | |
| `chutes` | OpenAI-compatible `/v1` | API key (supported); browser OAuth (unverified) | Direct; provider catalog prices | Partial; OAuth needs own client |
| `novita` | OpenAI-compatible `/openai/v1` | API key (supported) | Direct | Aliases `novita-ai`, `novitaai` |
| `kilocode` (`kilo`) | OpenAI-compatible `/api/gateway` | API key (supported) | Direct | `X-KILOCODE-FEATURE` not sent yet (partial) |
| `byteplus` | OpenAI-compatible `/api/v3` | ModelArk key (supported); coding plan (partial) | Direct; general + coding hosts | Seedance video not wired (partial) |
| `ollama-cloud` | OpenAI-compatible `/v1` | API key (supported) | Direct; `/api/tags` model list | Partial: no published per-token price fails closed; native `/api/chat` not wired |

## C. Local and self-hosted inference

| Canonical id | Protocol | Auth | Endpoint / discovery | Notes |
| --- | --- | --- | --- | --- |
| `ollama` | Ollama native + `/v1` chat | None | `127.0.0.1:11434`, `/api/tags` | Loopback only; probe lists served models |
| `lmstudio` | LM Studio native + `/v1` chat | None | `127.0.0.1:1234`, `/api/v0/models` then `/v1/models` | Tools/vision from live metadata when declared |
| `vllm` | OpenAI-compatible | None | `127.0.0.1:8000/v1`, `/v1/models` | Optional server API key not collected yet |
| `sglang` | OpenAI-compatible | None | `127.0.0.1:30000/v1`, `/v1/models` | |
| `ds4` | OpenAI-compatible | None | `127.0.0.1:18000/v1`, `/v1/models` | Verified identity: `antirez/ds4` local DeepSeek V4 Flash server; model ids preserved exactly |
| `custom` (`openai-compatible`) | OpenAI-compatible | None (optional key partial) | Operator base URL, `/v1/models` | Loopback HTTP or public HTTPS with SSRF/DNS/redirect guards; live probe required |

### Research-only entries (not registered)

| Entry | Reason |
| --- | --- |
| `inferrs` | No official provider documentation, endpoint or protocol could be verified. Retained here as ambiguous; no fabricated catalog row or adapter exists. |

## Verification and slices

- Registration and dedupe tests: `daemon/src/provider/matrix/tests.rs` assert
  unique canonical ids/aliases, every matrix provider present, distinct billing
  routes (`opencode` vs `opencode-go`, `moonshot` vs `kimi`, `openai` vs
  `chatgpt`, Qwen/Z.AI routes), explicit prohibited/restricted/third-party
  labels, truthful protocol compatibility, no unwired capability claims and
  endpoint transport policy.
- Model discovery tests: native Gemini `models` parsing, Ollama tags parsing,
  exact id preservation, refusal of non-chat Gemini models and fail-closed
  missing pricing (`daemon/src/provider/metadata/directory_tests.rs`).
- Reliability tests: error class coverage (409/413/422/model deprecation),
  `Retry-After` parsing/delay and conservative generation retry
  (`daemon/src/provider/error_tests.rs`).
- Endpoint safety tests: loopback/custom/public policies, private/link-local/
  metadata/mapped IP blocking and local resolution refusal
  (`daemon/src/provider/network.rs`).
- CLI session tests: provider-owned session flags, stdin-only prompts and
  bounded spec validation (`daemon/src/provider/cli_runtime.rs`).
- Contract amendments: C4 1.4.0 and C1 1.20.0 with conformance evidence in
  `contracts/conformance/v1.14-c4.json` and `v1.20-c1.json`.
