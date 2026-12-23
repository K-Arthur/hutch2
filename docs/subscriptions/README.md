# Plan subscriptions

How Hutch connects a person's existing AI plan instead of a pay-per-token key.
Every route is classified before it ships, as `HUTCH-REBOOT-PLAN.md` requires,
and the classification was re-checked against each provider's own docs on
2026-12-16.

| Subscription | Route | Classification |
| --- | --- | --- |
| ChatGPT | "Sign in with ChatGPT", OpenAI's OAuth for apps | Validated: documented for open-source and selected private apps |
| OpenCode Go | The plan's Console API key | Validated harness pattern, with OpenCode's client rules below |
| Command Code | The plan's API key on the Provider API | Validated: documented for any client |
| Claude | None | Prohibited: Anthropic does not let third-party apps sign in with Claude.ai accounts or route requests through Free, Pro, Max or Ultra credentials |

Neither OpenCode nor Command Code publishes an OAuth flow for other apps.
OpenCode's browser sign-in is documented only for its own CLI and Console MCP
server, and OpenClaw's sign-in is not specified for others to adopt, so Hutch
does not imitate either. Both providers document the plan key as the way other
clients use the plan.

## Daemon routes

All routes sit on the token-gated loopback channel.

| Method and path | What it does |
| --- | --- |
| `GET /v1/setup/subscriptions` | The catalog: each entry's `method` (`oauth`, `plan_key`, `prohibited`), `available`, `plans`, `reason`, and `status` |
| `GET /v1/setup/subscriptions/{id}` | One entry; for ChatGPT also the open `sign_in` attempt |
| `POST /v1/setup/subscriptions/chatgpt/sign-in` | Starts a sign-in. Body `{"new_account": true}` registers afresh. Returns `authorize_url` to open in the browser, `redirect_uri` and `expires_at` |
| `DELETE /v1/setup/subscriptions/chatgpt/sign-in` | Cancels the open attempt |
| `POST /v1/setup/subscriptions/{opencode-go,commandcode}/key` | Body `{"key": "..."}`. Checks the key against the plan, connects the provider through the router with a real test call, then keeps the plan record |
| `POST /v1/setup/subscriptions/{id}/check` | Body `{"test": true, "model": "..."}`, both optional. Lists the plan's models, shows OpenCode Go's usage windows, and with `test` sends one short request on the plan |
| `DELETE /v1/setup/subscriptions/{id}` | Signs out (ChatGPT: revokes the refresh token, then forgets the tokens) or forgets the plan key |

Claude answers `403 route_prohibited` with the reason on every action.

## ChatGPT sign-in

- Authorization code with PKCE (S256), `state` and `nonce`, against
  `https://auth.openai.com`. Scopes: `openid profile email offline_access
  resource.invoke chatgpt.tokens.use.direct`; resource
  `https://api.openai.com/v1`.
- No client secret and no console registration. The first sign-in uses
  `client_id=dynamic_agent_client` with `agent_name_hint=Hutch` and a
  per-install `ext_agent_host_id` (`urn:uuid:` v4). OpenAI returns the issued
  `client_id` on the callback; Hutch saves it and reuses it for later
  sign-ins, refreshes and revocation.
- The callback listener binds `127.0.0.1:1455` (or a free port when that one
  is taken), answers only `/auth/callback`, ignores replies whose `state` does
  not match, and closes after ten minutes.
- The ID token is verified before anything is kept: RS256 against OpenAI's
  published JWKS, issuer, audience (the issued client ID), expiry, nonce, and
  the same `sub` when an existing account signs back in.
- Tokens are one secret in the OS keychain at `keychain:<service>/chatgpt`
  (`keychain:hutch/chatgpt` by default; `HUTCH_KEYCHAIN_SERVICE` isolates it).
  `<app_data>/subscriptions/chatgpt.json` holds only the issued client ID, host
  ID, verified identity, scopes and timestamps.
- Access tokens are refreshed five minutes before expiry, one refresh at a
  time, because refresh tokens rotate. A rejected refresh (`invalid_grant`,
  `refresh_token_reused` and the rest of OpenAI's terminal codes) clears the
  tokens and asks for a new sign-in; the client ID stays.
- Plan usage goes only to `POST /v1/responses` with `store: false` and
  `stream: true`; a call succeeds only on `response.completed`. OpenAI's
  `subscription_sharing_*` errors map to `plan_not_eligible`,
  `plan_usage_limit` (with the usage page), `plan_usage_unavailable`,
  `unsupported_request`, `route_not_supported` and `sign_in_required`.

## OpenCode Go and Command Code keys

- Keys live in the OS keychain at `keychain:<service>/opencode-go` and
  `keychain:<service>/commandcode` (`hutch` by default; `HUTCH_KEYCHAIN_SERVICE`
  isolates it). A key is stored only after the provider accepts it for the plan
  and the router proves it with one real test call; a refused key never replaces
  a working one.
- OpenCode Go: base `https://opencode.ai/inference/go`. The key is checked
  with `GET /v1/usage`, which answers 403 without an active Go subscription.
  OpenCode asks clients to send their own user agent (`Hutch/<version>`), a
  stable `x-opencode-session` per conversation, and coding-agent-shaped
  traffic.
- Command Code: base `https://api.commandcode.ai/provider/v1`. GOAT, Pro, Max
  and Team plans meter API use against plan credits; the Go plan has no API
  access (`403 upgrade_required`).
- Hutch cannot revoke these keys. Disconnecting forgets the key here; the
  person deletes it in the provider's console to revoke it.
- Both plan-key providers are reachable in the TUI first-run `b` shortcut and
  in desktop onboarding and Settings > Connections (Provider keys and the
  Subscriptions panel). Those client paths post to
  `/v1/setup/subscriptions/{id}/key`; the daemon's `setup connect-key` CLI
  routes plan ids through the same check and subscription record.

## Before this ships to anyone

- OpenAI offers ChatGPT plan usage to open-source apps and to selected private
  apps; paid or remotely hosted apps apply through OpenAI's interest form
  (https://openai.com/form/sign-in-with-chatgpt-interest/). This repository is
  private with no licence today, so either Hutch is published under an
  open-source licence or OpenAI accepts it as a private client before any real
  sign-in goes live.
- OpenAI's branding rules apply to the button ("Continue with ChatGPT" or
  "Sign in with ChatGPT"), and the app has to say which plans support ChatGPT
  plan usage.

## Clients and current limits

- Running Hutch's router and agent runs on ChatGPT is still not built. The
  router needs to speak the Responses API, and ChatGPT plan usage has no
  per-token price, so it also needs a plan-cost rule under policy. OpenCode Go
  and Command Code keys run work through both setup key routes; see
  `docs/providers/README.md`.
- The desktop lists every plan from the live `GET /v1/setup/subscriptions`
  catalog in onboarding and in Settings > Connections. Onboarding shows ChatGPT
  as not able to run tasks yet and Claude as not allowed; OpenCode Go and
  Command Code connect with their plan key through
  `/v1/setup/subscriptions/{id}/key`. Settings starts and cancels the real
  ChatGPT PKCE attempt (`POST/DELETE /v1/setup/subscriptions/chatgpt/sign-in`),
  polls status, and signs out (`DELETE /v1/setup/subscriptions/{id}`); the
  browser callback listens on `127.0.0.1:1455` or a free loopback port and
  `HUTCH_NO_BROWSER=1` suppresses the launch for tests.
- The TUI reaches the two plan-key providers through `b` or its key picker; it
  has no ChatGPT sign-in screen.
- C1 contract ratification of the new routes.
