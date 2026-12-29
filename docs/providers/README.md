# API key providers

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

Claude plan sign-in stays prohibited (see `docs/subscriptions/README.md`); an
Anthropic Console API key is the allowed way to use Claude.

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

## Not covered

- Amazon Bedrock and Azure OpenAI: different signing and per-deployment URLs.
- ZeroClaw's ACP proxy still only forwards chat completions, so agent runs on
  the Anthropic route fail closed as before (direct router runs work).
- None of these are hidden from a client: the TUI first-run picker lists all
  fourteen, and the desktop onboarding and Settings lists read the same list
  live from `GET /v1/setup/options` (the CLI `setup options` prints it for
  scripts).
- Local `providers/*.json` records and the shared onboarding marker show
  openrouter/opencode-go/commandcode connects on 2026-12-17; a full live
  connect of every provider has not been re-run since. Phase 3's GUI proof
  exercised a local provider connect against a scripted local server.
