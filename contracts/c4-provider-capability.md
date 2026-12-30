# C4: Provider capability contract (v1.4)

Status: v1.4, additive amendment of the v1 capability pack. Machine shape: [c4-provider-capability.json](./c4-provider-capability.json).
Owner: Lane A. Consumers: provider router (S1.7), budget and spend display
(S2.6), onboarding (S2.7), test clients.

## What this contract is

C4 is how a provider declares what it can do: its models, where their metadata
and prices come from, whether caching is supported, which tool formats it
accepts, how a request may be routed, and which fallbacks and keys belong to a
bot. Routing and cost display read this declaration; neither hardcodes a
provider, a model name, a context window or a price.

One file describes one provider account. A bot's fallback list and provisioning
key are attached to that provider record, so the same bot can be moved between
providers by configuration change only.

## Why JSON Schema

C4 is a data shape consumed by the router and the clients, not a transport.
JSON Schema 2020-12 gives one validator for the Rust router and the TypeScript
settings screens, and it keeps the provider-kind, sort, variant and ZDR enums
closed. Prose carries the rules that are not expressible as a shape.

## Provider record

A provider has an id, a kind (`anthropic`, `openai`, `openrouter`, `ollama`,
`lmstudio`, `local`, `other`), a display name, an API base, and an auth method.
The credential is a reference (`keychain:...` or `env:...`), never a raw key in
the file, a log, a transcript or a PR. Credentials live only in the OS keychain
or the process environment.

## Live model metadata

Each model declares:

- `context_length` and `max_output_tokens`.
- Optional per-model context limits resolved at call time: `hard_limit_tokens`
  (hard context limit), `compaction_trigger_tokens` (compaction trigger) and
  `output_cap_tokens` (per-request output cap); absent on v1.0.0 records and
  left nullable until the router consumes them.
- `tier`: `frontier`, `balanced`, `cheap` or `local`, so difficulty routing can
  pick a cost class without knowing the provider.
- Pricing: prompt, completion, cache-read and (v1.1, optional nullable)
  `cache_write_per_token` price per token, the currency, the source and the
  fetch time. A model with no cache-write rate keeps writes unknown-cost rather
  than pricing them at the prompt rate.
- Supported parameters (`tools`, `structured_outputs`, `reasoning`,
  `temperature`, `top_p`, `seed`, `logprobs`, `vision`, `audio`, `streaming`).
- Caching support and mode (implicit or explicit), and whether cache reads have
  their own price.
- Tool formats (`openai_functions`, `anthropic_tools`, `openrouter_tools`, `mcp`,
  `none`).

Hosted providers must use `metadata_source: live` with a `fetched_at` time from
the provider's models API. Hand-set values are not a capability declaration.
This retires the S0.1 friction where `context_window` was hand-set and could
drift from the provider. A local or offline model may use `pinned` values; its
pinned note lives in the router configuration (`pinned_notes` in `router.json`),
not as a C4 model field, and pinned metadata never supplies a price for a hosted
model.

Pricing has a source. Provider model-level prices, provider rate-sheet prices and
pinned local prices are different claims, and the record says which one it is.
OpenRouter exposes both a model-level price and endpoint-level rate sheets; the
serving endpoint can differ from the model default (S0.4). The Pricing object
carries `endpoint`, `model_level`, `currency`, `source`, `fetched_at` and the
prompt, completion and nullable cache-read per-token prices. A cost display must
use the endpoint price when the endpoint is known, and must show the difference
when only the model-level price is available. A model with no usable price is
unknown-cost under C2/C3, never zero-cost.

Provider usage is eventually consistent. A single early read undercounted a real
run by about a third (S0.4), so reconciliation waits for a stable window or uses
exact generation records where available. C4 declares where the figure came
from; it does not pretend the first read is final.

## Caching

A model declares whether caching is supported and whether it is implicit or
explicit. If cache reads are priced separately, the price is part of the
declaration. The router may send a stable prefix only when the model declares
support; the transcript records cache-read tokens in the budget tick (C3), and
S1.8 measures the hit rate. A provider that does not declare caching is not sent
cache-only parameters.

## Tool formats

A model declares every tool format it accepts. Routing with `require_parameters:
true` means a run never lands on an endpoint missing a feature it needs (tools,
structured outputs). If no declared model supports the required format and
parameters, the router fails closed rather than silently dropping the tool or
the structured output.

## Routing

`routing` is the per-request default object:

- `order`, `only`, `ignore`: provider or endpoint preference and exclusion.
- `sort`: `price`, `throughput` or `latency`.
- `max_price`: per-request ceilings for prompt, completion and the request as a
  whole. Hutch's own cap is always the outer bound; `max_price` can only narrow
  it.
- `data_collection: deny`: a request may not be routed to an endpoint that
  collects data.
- `require_parameters: true`: an endpoint must support the run's needed features.
- `allow_fallbacks`: whether the provider may choose another endpoint. Hutch's
  own fallback list is separate and visible.

A request is never routed to a provider that is not declared, and a model is
never addressed by a name the declaration does not contain.

## Fallbacks, visible

Each bot may declare an ordered fallback list per provider, with the triggers
(`outage`, `rate_limit`, `context_error`). A fallback is a different model
answering, so it is visible in the transcript: `run.started.routing` carries the
chain and index, and `budget.tick` carries the model and serving endpoint that
actually answered. A fallback never hides behind the primary model's name.

## Variant shorthands

The router accepts four OpenRouter-style shorthands, declared in the file so a
provider that does not support them can reject them:

- `:floor`: cheapest viable endpoint, for watcher and checker work.
- `:nitro`: throughput first, where speed matters.
- `:exacto`: tool-calling-heavy runs, restricted to endpoints with strong tool
  support.
- `:free`: only where its rate limits cannot stall a real task. It is never the
  default for a user-visible run, and a free route is labelled as free.

A shorthand is routing sugar, not a model id. The resolved model and endpoint
are recorded in the transcript, so a later reader can see what actually ran.

## Zero Data Retention

ZDR is a per-request or per-bot flag with a stated limit: it covers inference
routing only, never plug-ins or web search. A request with ZDR on is not routed
to an endpoint that cannot honour it, and the UI states the limit in plain words
where the user turns it on. `scope` is fixed to `inference_routing_only` and
`excludes` is fixed to `plugins` and `web_search`; a provider that cannot honour
the flag is not offered as a ZDR route.

## Provisioning keys

One provisioning key per bot, referenced by `key_ref` (keychain or environment),
with its own provider-side spend limit. The provider limit is a backstop under
Hutch's own caps, not a replacement for them: Hutch enforces its computed spend
first, and the provider limit catches a bug or a run that escaped the local
ledger. The key reference and the limit are visible in settings; the key itself
is not.

## v1.1 amendment (December 18, 2026)

C4 moves to `1.1.0` additively. `Pricing` gains optional nullable
`cache_write_per_token`; `Model` gains optional nullable `hard_limit_tokens`,
`compaction_trigger_tokens` and `output_cap_tokens` as per-model context limits
resolved at call time. `contract_version` accepts `1.0.0` and `1.1.0`; existing
v1.0.0 records remain valid. Router consumption of the per-model fields is a
follow-up and is not a reader obligation of this amendment.

## v1.2 amendment (December 23, 2026)

C4 moves to `1.2.0` additively. `Model` gains optional `execution_modes`
(`standard` or `persistent`, default `["standard"]`) and optional `responses_api`
(`protocol`, `supported`, `state_chaining`, `continuation_loop`, `store_allowed`,
`streaming`, `tools`, `verified_at`). A model may declare `persistent` only when
the provider kind has a Responses API route, `responses_api.supported`,
`streaming` and `tools` are true, a state-chaining mode is declared, and a live
`verified_at` timestamp is present. Providers without a verified Responses API
route keep Persistent hidden. `contract_version` accepts `1.0.0`, `1.1.0` and
`1.2.0`; existing records remain valid.

## v1.3 amendment (December 28, 2026)

C4 moves to `1.3.0` additively for the foundational model-provider
architecture. `Provider` gains optional `protocol` (the API protocol adapter),
`region` (a regional or deployment identifier; absence assumes no region), and
`runtimes` (execution runtime ids supported by the provider, independent of
model and authentication). `Model` gains optional `canonical_id`, `aliases`
and `route_capabilities` (`[{runtime, capabilities}]`). Capability names are a
closed list covering text/streaming, reasoning and effort controls, tools,
structured output, parallel calls, image/video/audio input and output,
transcription, speech synthesis, real-time voice, music generation, web
search, embeddings, reranking and persistent execution. Only `true` advertises
support; absent or false is never presented as supported. Records written
before v1.3 remain valid and keep their old shape; readers derive an implicit
direct route from the provider protocol when `route_capabilities` is absent.

## v1.4 amendment (December 29, 2026)

C4 moves to `1.4.0` additively for the provider integration matrix.
`ProviderProtocol` gains explicit compatibility and native protocol ids:
`anthropic_compatible` (an Anthropic Messages-compatible endpoint, not official
Anthropic), `gemini_native`, `bedrock_converse`, `bedrock_mantle`,
`vertex_anthropic` and `azure_openai`. `Provider` gains optional
`organization`, `project` and `api_version` fields for provider-scoped request
headers and identifiers. Existing v1.0.0–v1.3.0 records remain valid and migrate
on load.

## Change rules

C4 is versioned `1.4.0`. After Phase 1 starts, a change needs a PR note, a
version bump and the board told. Adding a provider kind, a tool format, a sort
value or a variant is additive; changing the meaning of `live` metadata, the ZDR
scope or the per-bot key rule is a major change. A provider declaration that
cannot be fetched live is not silently replaced with hand-set values. The v1.3
amendment reconciled prose with the existing Pricing fields (`endpoint`,
`model_level`) without moving the version or changing a machine value. The v1.1
(December 18, 2026) amendment adds the optional cache-write and per-model
context-limit fields and moves the machine `contract_version` to `1.1.0`.
