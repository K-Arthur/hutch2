# Vault and secure sign-in: assessment, design and threat model

This document records the security review of the existing Hutch tree, the
threat model for the Vault and secure sign-in work, and the operating rules for
the implementation. It is linked from [docs/README.md](README.md) and covers
both the local daemon (`daemon/`) and the web accounts service (`accounts/`).

> **Implementation status (2026-12-29):** sections 1-2 describe the baseline
> found before this work. The implemented Vault, credential seam, routes, CLI,
> account sign-in and verification results are recorded in sections 6-10 below
> (including the replacement of the plaintext file credential fallback with the
> authenticated Vault store).
> **Follow-up IDENTITY_AUTH (2026-12-29):** the accounts service now also has
> TOTP MFA with single-use recovery codes, verified email change, account
> deletion, session/device management, reauthentication coverage, shared-store
> cross-instance consistency, expanded functional account pages and a 62-test
> plus 34-check real-binary verification matrix. See
> [authentication.md](authentication.md) and
> [accounts/README.md](../accounts/README.md).

## 1. What the repository actually does today

### Local daemon (`daemon/`)

- The daemon listens on loopback HTTP only (`127.0.0.1:<port>`), with no TLS,
  no Unix socket and no WebSocket. `/healthz` is unauthenticated; every `/v1/*`
  route and the agent bridge require `Authorization: Bearer <channel-token>`.
  The token is 32 random bytes (64 hex) at `<app-data>/state/channel-token`
  (0600) or comes from `--token` / `HUTCH_CHANNEL_TOKEN`.
- Runtime credentials go through an allowlisted seam
  (`daemon/src/provider/credentials/`). Each call names an operation
  (`provider_key.resolve`, `platform_tokens.store`, ...). The allowlist validates
  the operation, action and slot family before a backend runs. References are
  `keychain:<service>/<provider>[/<slot>]` or `env:<NAME>`.
- The backend is the OS keychain (`secret-tool` on Linux) with a permissioned
  JSON fallback at `<app-data>/secrets/credentials.json` (0700 directory, 0600
  file) when the keychain is unavailable or `HUTCH_CREDENTIAL_STORE=file`.
  The fallback stores secret values in plaintext.
- Provider keys, plan keys, ChatGPT OAuth tokens, FCM service accounts, channel
  passwords, social platform OAuth bundles, video-generation keys and MCP
  credentials each have named allowlisted slots. Studio/platform tokens are
  resolved server-side and scrubbed from logs and publish errors.
- The agent bridge (`daemon/src/agent_bridge/`) gives ZeroClaw a bootstrap
  token that can claim one session slot. The claimed session token is bound to
  one run, one assistant and that run's offered tool list; the daemon decides
  tools and policy, and the bridge holds no daemon bearer token. Bridge tools
  do not expose credential resolution to the agent.
- MCP servers are spawned lazily. Their configured `env_refs`, `header_refs`
  and `oauth_ref` are resolved from the credential store at spawn time and
  injected server-side. Stdio MCP servers receive env values in their process
  environment; HTTP MCP headers remain in the daemon-to-server request. Logs
  pass through a redactor.
- Studio OAuth and publisher tokens live only in allowlisted credential slots
  (references in `<app-data>/studio/accounts.json`); tokens are not returned by
  routes, are scrubbed from errors, and refresh under a single-flight lock.
- Sync export filters secret-named fields and reduces reference fields to
  credential references before encryption. The daemon-account link at
  `<app-data>/account/account.json` currently stores the web account bearer
  token and the end-to-end sync key in plaintext in a 0600 file.

### Web accounts service (`accounts/`)

- A standalone loopback service serving the pricing page, Stripe test-mode
  hosted checkout, signed webhooks, entitlement, household devices, referrals
  and opaque encrypted sync blobs.
- Accounts are created through `POST /v1/accounts` (email only). The service
  mints a random opaque bearer token (`hat_...`), stores only its SHA-256 hash,
  and returns the token once. There is no password, no sign-in, no email
  verification, no session cookie, no CSRF protection and no login throttling.
- `POST /web/signup` creates an account and redirects to
  `/account?account_id=...&token=...`. The account page embeds the bearer token
  in hidden form fields and the browser URL, and `/web/checkout` and
  `/web/trial` trust those form fields. This leaks the long-lived account token
  into browser history, server/proxy logs and same-origin HTML.
- JSON account routes authenticate `Authorization: Bearer <account_token>` with
  `account_id` in the path and compare `sha256(token)` in file. There is no
  revocation, rotation, lockout or audit trail beyond webhook idempotency.
- The service refuses live Stripe keys and binds loopback only; there is no
  reverse-proxy/TLS configuration, no `public_origin` validation and no mail
  integration.

### Storage and process boundaries

- Transcript, memory, bot config, policy, studio plans and media jobs are local
  files under `<app-data>` or the configured workspace. Some are 0644; they do
  not hold decrypted provider tokens, but they can hold user content.
- The daemon is a trusted local service. Anything that can read its app-data
  folder or channel token can talk to it. The OS user boundary is the primary
  isolation boundary on a single workstation.
- Hutch is single-user/local-first. There are no organisations or multi-tenant
  workspaces in the current ownership model. Bots are separate assistants
  with their own memory and tool grants; that is the only per-actor ownership
  boundary that exists today.

## 2. Identified gaps and vulnerabilities

1. **Plaintext credential fallback.** `HUTCH_CREDENTIAL_STORE=file` stores
   secrets in clear JSON. File permissions are the only protection.
2. **No Vault domain.** There is no authenticated encryption envelope, key
   hierarchy, key versioning, rotation or rewrapping for stored secrets, and no
   tamper-evident audit log for secret access.
3. **Reference contract is implicit.** Reference parsing is tied to the
   credential allowlist and cannot represent a Vault-backed secret, a secure
   file reference, explicit resolution errors or capability checks.
4. **No runtime capability isolation.** Daemon internals can resolve any
   configured credential; there is no per-run capability object that binds a
   resolution to a bot/run and an allowlist, and no Vault enforcement that
   metadata access is separate from plaintext access.
5. **Web accounts have no authentication.** Email-only signup plus a permanent
   bearer token is not a sign-in system: no password hashing, sessions,
   refresh/rotation, lockout, reauthentication or global revocation.
6. **Account token leakage in the web UI.** Token in query string, hidden form
   fields and `/account` HTML; no CSRF protection; no Origin validation.
7. **Account link secret at rest.** `account/account.json` stores the account
   bearer token and sync key in plaintext.
8. **No audit trail** for secret creation, resolution, denial or rotation.
9. **No deployment hardening contract** for the accounts service behind a
   reverse proxy: cookie `Secure`, trusted forwarded headers, origin checks.
10. **MCP/stdio credential exposure.** Configured credentials passed as process
    environment to a stdio MCP server are visible to that server process. This
    is a configured integration boundary, not an agent boundary, but it must be
    documented and bounded to least-privilege slots.

## 3. Threat model

Assets: provider/plan/API keys, OAuth tokens, sync keys, web account
credentials and sessions, user files/artifacts/memory, transcript content,
vault encryption keys, audit integrity, signing keys.

Application-level encryption protects data at rest from someone who obtains a
copy of stored ciphertext (database/JSON/backup/file) without the master key.
It does **not** protect against a fully compromised running daemon or accounts
process, a root/host compromise while keys are unlocked, or a malicious process
that can already read the live process memory, channel token or key source. A
fully compromised application process must be able to decrypt the secrets it
legitimately uses; those cases rely on host, identity-provider and operational
controls.

### 3.1 Anonymous network attacker

- Assets affected: all daemon/accounts routes and stored secrets.
- Capabilities: reach loopback ports if local network namespace allows, send
  arbitrary HTTP without credentials.
- Entry point: daemon channel port, accounts port, MCP HTTP/stdio surface.
- Attack path: probe routes, replay unauthenticated requests, attempt token
  guessing or spoof forwarded headers.
- Existing protections: loopback bind in both services; bearer token on all
  `/v1/*` daemon routes; account bearer token on account routes; webhook HMAC.
- Required mitigation: keep loopback binding; keep token comparisons
  constant-time; never add "trusted proxy" identity headers without an explicit
  config and trusted-proxy-only deployment; add accounts session auth,
  CSRF/Origin checks, throttling and generic failures.
- Residual risk: local processes in the same user account can read the channel
  token and app-data; host/OS user separation is required.
- Verification: unauthenticated route probes and bad-token tests against real
  services; forwarded-header tests.

### 3.2 Authenticated malicious web user / compromised account

- Assets affected: other accounts' entitlement, devices, referrals, sync
  blobs, account tokens, stored sessions.
- Capabilities: valid account bearer token or stolen session cookie.
- Entry point: `/v1/accounts/{id}/*`, `/v1/sync/{id}`, web forms.
- Attack path: IDOR by changing `account_id`, replays of old sessions/refresh
  tokens, CSRF from another origin, login bombing, enumeration.
- Existing protections: bearer token hash matched per account id; account id
  and token must both match; sync requires active entitlement.
- Required mitigation: server-side session lookup bound to account id; CSRF
  tokens and Origin checks; refresh-token rotation with replay detection;
  revoke-all; Argon2id passwords; throttling/lockout; generic auth errors;
  session metadata and revocation; reauthentication for sensitive operations.
- Residual risk: token theft via browser extension or compromised client;
  compromised accounts can act until sessions are revoked.
- Verification: cross-account IDOR tests, refresh replay tests, CSRF refusal,
  logout-all, rate-limit tests against the real accounts service.

### 3.3 Privilege escalation and cross-workspace/cross-bot access

- Assets affected: secrets owned by another bot or service, policy decisions.
- Capabilities: authenticated local user or agent run calling internal paths.
- Entry point: vault routes, credential resolution, agent bridge tools.
- Attack path: supply another bot's reference, use a service slot from a
  different family, request metadata to infer values, bypass tool allowlist.
- Existing protections: credential allowlist restricts operation and slot
  family; bridge session grants restrict tools; policy gate evaluates bridge
  tool calls.
- Required mitigation: Vault owner field and access matrix; kind/family binding
  on resolution; capability objects bound to run/bot; metadata separate from
  resolve; deny resolution without grant; audit denials.
- Residual risk: the local user is the owner of the machine and can administer
  their own vault; bots are not a hard OS security boundary against the user.
- Verification: unit/integration tests for cross-bot refs, wrong family
  resolution, capability expiry/revocation; real channel route denial tests.

### 3.4 Malicious or compromised agent / prompt injection

- Assets affected: provider keys, MCP credentials, user files.
- Capabilities: model output/tool arguments controlled by an attacker, agent
  process environment contains bridge bootstrap token.
- Entry point: prompt/tool results, bridge tool arguments, MCP tool calls.
- Attack path: ask the model to print env/config, call a bridge tool with a
  path or reference, trick the daemon into resolving a secret and echoing it.
- Existing protections: bridge tools are policy-gated; bridge exposes no
  credential resolution tool; scrubber redacts known saved secrets from tool
  results/logs; private-run mode omits memory and writes no transcript.
- Required mitigation: do not expose Vault values through bridge tool results
  or model prompts; keep credential resolution server-side at the point of use;
  capability-scoped resolution for runs; strip secret values from errors; audit
  attempts; document that stdio MCP env is visible to the MCP server process.
- Residual risk: a malicious configured MCP server can read its own injected
  credentials; a fully compromised process can read its environment/memory.
- Verification: tests that bridge tool responses contain no secret; resolver
  denies an unbound run; scrub tests.

### 3.5 Malicious tools, skills, plugins and integrations

- Assets affected: secrets injected into tool processes, host files.
- Capabilities: user-installed skill/MCP/plugin with arbitrary code execution.
- Entry point: skill scripts, stdio MCP servers, presets.
- Attack path: exfiltrate env values, read app-data, call internal endpoints.
- Existing protections: skills are declared but not granted tools; first-use
  gate; MCP allowlists/permission tiers; policy receipts.
- Required mitigation: least-privilege credential slots, redaction, document
  that installed tools are trusted code; Vault grants by service/family and
  audit; avoid passing unrelated credentials in shared env.
- Residual risk: arbitrary code in the same OS user can read accessible files;
  strong sandboxing is an OS/container control outside this repo.
- Verification: allowlist denial tests; MCP log redaction tests; audit events.

### 3.6 Malicious file uploads and downloadable artifacts

- Assets affected: workspace, app-data, preview origin, rendered media.
- Capabilities: crafted upload, path traversal, HTML/JS content, huge files.
- Entry point: Files/attachments, Studio media imports, export bundles.
- Existing protections: media host validates inputs and uses closed FFmpeg
  protocol allowlist; preview is token-gated sandboxed iframe; sizes bounded.
- Required mitigation: continue bounded validation, reject path escapes, keep
  object-store credentials server-side in allowlisted slots, document
  supported storage backends (local files; S3/R2 only via configured staging).
- Residual risk: content-based attacks (parser bugs in media tooling) remain;
  sandboxing and updates are operational controls.
- Verification: existing media/file tests plus staging/credential tests.

### 3.7 Database / filesystem / backup compromise

- Assets affected: encrypted Vault store, credentials JSON, transcript/memory,
  account link file, sync blobs.
- Capabilities: read copies of files, restore an old backup, delete files.
- Entry point: app-data directory, object storage backups, accounts store.
- Attack path: read plaintext fallback credentials, copy ciphertext and try to
  brute force, tamper with audit log, remove master key.
- Existing protections: 0600/0700 permissions on secret files and account link;
  OS keychain for main credential path; opaque sync ciphertext.
- Required mitigation: Vault AEAD with per-record DEK wrapped by HKDF-derived
  KEK, AAD bound to record identity/owner; master key not stored beside the
  encrypted store (env, external key file outside app-data, or OS keychain);
  explicit missing-key failure; key rotation/rewrap; HMAC-chained audit; secure
  delete removes ciphertext and wrapped key; document backup of key separately.
- Residual risk: stolen master key defeats encryption; memory/swap/process
  compromise; backup of ciphertext without key is unreadable but unrecoverable;
  deleted bytes may persist on storage media.
- Verification: ciphertext tamper/AAD swap fails; wrong key fails; missing key
  does not auto-generate; rotation rewrap; audit tamper fails; file modes.

### 3.8 Compromised application server or reverse proxy

- Assets affected: decrypted secrets while in use, session cookies, account
  tokens, logs.
- Capabilities: full control of the accounts/daemon process or TLS terminator.
- Entry point: runtime process, proxy logs, env vars.
- Attack path: read process memory/key source, alter responses, inject
  forwarded identity headers, log tokens in URLs.
- Existing protections: no trusted forwarded-header auth; loopback binds; no
  tokens in URLs after this work; no secrets in logs; secret redaction.
- Required mitigation: fail closed on missing keys; never trust arbitrary
  `X-Forwarded-*` without trusted-proxy config; keep cookies HttpOnly/Secure
  when TLS; explicit `public_origin`; log sanitization; document that a
  compromised app process can decrypt active secrets.
- Residual risk: cannot be mitigated at application layer; requires host/process
  isolation, secret manager/KMS with policy, and monitoring.
- Verification: header trust refusal tests; cookie attribute tests; log/error
  scanning tests; deployment checklist.

### 3.9 Stolen sessions, refresh tokens and account tokens

- Assets affected: web account, entitlement, sync data, linked desktops.
- Capabilities: replay a captured cookie/refresh token/account token.
- Entry point: HTTP requests, browser storage.
- Attack path: use stolen cookie; replay rotated refresh token; keep using an
  old token after logout/reset.
- Existing protections: account bearer token is high-entropy and stored hashed;
  sync data is encrypted client-side so server sees ciphertext only.
- Required mitigation: session tokens random and stored hashed; cookies
  HttpOnly/SameSite/Secure; access/refresh rotation with reuse detection;
  logout-all; password reset revokes sessions; session listing/revocation;
  no localStorage for credentials; session expiry/abs expiration.
- Residual risk: stolen live token works until expiry/revocation; no device
  attestation.
- Verification: real service tests for expiry, rotation, replay, revoke-all.

### 3.10 Credential leakage through logs, errors, traces and serialization

- Assets affected: all secrets.
- Capabilities: read logs, error messages, API JSON, transcript, browser DOM.
- Entry point: routes, channel errors, MCP logs, studio publish errors, web
  pages, frontend diagnostics.
- Existing protections: scrubber replaces saved secrets with `[redacted]`;
  studio tests assert tokens absent from errors/plans/accounts/logs; vault
  metadata routes never return values; secret request Debug is redacted.
- Required mitigation: resolver type that redacts Debug/Display; Vault value
  never serialized; account token removed from URLs and hidden HTML; masked
  display; server errors omit bodies; CSP/referrer policy on token link pages;
  test scans for secret markers across files/logs/responses.
- Residual risk: accidental new code path logging a resolved String; requires
  review/tests.
- Verification: unit/integration tests scanning responses, files, logs; web
  page content checks.

### 3.11 Supply-chain and dependency compromise

- Assets affected: built binaries, crypto correctness.
- Capabilities: malicious crate or binary update.
- Entry point: Cargo dependencies, pinned engine, FFmpeg binary.
- Existing protections: tiny dependency list declared in
  `docs/dependencies.md`; pinned ZeroClaw/FFmpeg hashes; lockfile.
- Required mitigation: use vetted crates only (`chacha20poly1305`, `hkdf`,
  `hmac`, `sha2`, `argon2`), no hand-rolled crypto, name every added dependency
  with what it replaces; keep pin verification.
- Residual risk: upstream compromise of trusted crates; mitigated by versions,
  lockfile review and minimal footprint.
- Verification: `scripts/check_deps.py`, license audit row, lockfile review.

### 3.12 Insider access and wrong recipient channels

- Assets affected: secrets, message destinations, approval decisions.
- Capabilities: someone with shell access or a misconfigured channel.
- Entry point: local OS user, channel config, approval routes.
- Existing protections: policy approval gate for sends/payments/deletes/signs;
  paired phone signatures; channel pairing checks; no approval via channel in
  v1.
- Required mitigation: audit vault administration; require reauth for secret
  display/rotation in UI; keep vault routes behind channel token; never log
  payloads; preserve approval path.
- Residual risk: local OS user can administer the local vault; no multi-admin
  separation in v1.
- Verification: route auth tests; approval refusal through channel; audit log
  records.

### 3.13 Misconfigured deployment and forwarded headers

- Assets affected: session cookies, account access, secrets.
- Capabilities: operator misconfig, proxy misrouting.
- Entry point: accounts config, proxy headers, public origin.
- Attack path: `X-Forwarded-Proto` spoofed to get Secure/non-Secure mismatch;
  cookies sent over HTTP; arbitrary origin posting forms.
- Existing protections: loopback bind in code; config validation for Stripe.
- Required mitigation: explicit `public_origin`; `secure_cookies` mode;
  accept forwarded headers only when `trusted_proxy` is configured; Origin
  check against configured origin; startup validation of HTTPS origin with
  secure cookies; docs with exact reverse-proxy requirements.
- Residual risk: operator can disable protections; misconfiguration remains
  operational.
- Verification: config validation tests; header spoof refusal; cookie flags.

### 3.14 Accidental deletion and encryption-key loss

- Assets affected: all Vault ciphertext; account sync key; credentials.
- Capabilities: accidental file removal, lost key source, disk failure.
- Entry point: app-data backup, key file/keychain loss, rotation mistake.
- Existing protections: atomic writes; no silent key replacement (to be
  implemented).
- Required mitigation: explicit errors on missing key; `vault verify` check;
  documented backup of store + key separately; rotation keeps old keys until
  rewrap completes; test recovery procedure; account recovery does not become
  a bypass.
- Residual risk: without a backup of the master key, ciphertext is
  unrecoverable by design; this is stated to operators.
- Verification: missing-key test; staged rotation test; backup/restore test.

### 3.15 Account recovery abuse

- Assets affected: victim account password, email, sessions.
- Capabilities: attacker requesting resets or using leaked reset tokens.
- Entry point: password reset endpoints, email links.
- Attack path: enumerate emails, reuse reset token, race single-use, reset to
  take over account, verify email with token replay.
- Existing protections: none today.
- Required mitigation: generic request response; random 32-byte tokens stored
  hashed; short TTL; single-use atomic consumption; invalidate sessions on
  reset; throttling; verify currently authenticated/reauthenticated path for
  password change; link pages with `Referrer-Policy: no-referrer`.
- Residual risk: email compromise; no MFA in v1 unless configured later.
- Verification: reset token expiry/replay; request enumeration; session
  invalidation; rate limit.

### 3.16 OAuth / passkey / MFA threats

- Assets affected: provider OAuth tokens, web login.
- Capabilities: callback interception, state forgery, credential replay.
- Entry point: ChatGPT sign-in callback (daemon), studio OAuth callback,
  future web sign-in.
- Existing protections: daemon ChatGPT sign-in uses PKCE, state, nonce, loopback
  callback and JWT checks; studio OAuth uses loopback callback and state.
- Required mitigation for this work: do not add web OAuth/WebAuthn without a
  vetted verification stack and configured provider; keep daemon PKCE checks;
  document deferred methods and required validation if added. MFA is evaluated
  below.
- Residual risk: existing provider sign-in depends on upstream correctness and
  local browser security.
- Verification: existing subscription/studio OAuth tests remain green; new web
  auth tests.

## 4. Design decisions

### 4.1 Vault security domain (daemon)

- New module `daemon/src/vault/`, separate from the credential allowlist:
  crypto, key source, record store, audit, references, resolver and access
  rules each have their own module.
- **Encryption:** XChaCha20-Poly1305 (`chacha20poly1305`, already declared) for
  both the data key envelope and the wrapped data key. HKDF-SHA256 (`hkdf`,
  already declared for relay) derives a per-key-id key-encryption key from the
  master key. HMAC-SHA256 (`hmac`/`sha2`, already declared) chains the audit
  log. No hand-rolled crypto.
- **Envelope:** every record has a random 32-byte data key. The secret is
  encrypted with that data key using a random 24-byte nonce. The data key is
  wrapped by the KEK with its own random nonce. AAD binds the record id, owner,
  name, kind and revision (and key id for the wrapped DEK). This prevents
  record swapping and owner rewriting.
- **Key sources and precedence:**
  1. `HUTCH_VAULT_MASTER_KEY` (64 hex chars), ID from key fingerprint.
  2. `HUTCH_VAULT_PREVIOUS_MASTER_KEYS` (comma-separated hex) for staged
     rotation.
  3. `HUTCH_VAULT_KEY_FILE` (64 hex or JSON key ring). A key file inside the
     app-data directory is refused: the only copy of the master key must not
     sit beside the encrypted store.
  4. OS keychain slot `service=hutch, provider=vault-master` where available.
  - Missing key is a hard error. No auto-generated replacement is written beside
    the store. `hutch-daemon vault init` is an explicit operator action to
    install a generated key into the configured source/keychain.
  - `vault rotate`/`rewrap` uses the key ring's active key, rewraps every
    record's DEK, rewrites audit chain MACs and reports the old/new key IDs.
    Old keys are removed by the operator only after verification.
- **Record ownership:** `user` (the local operator) or `bot:<id>`. Operations
  are create, update, delete, revoke, view metadata, resolve, rotate. Principals
  are local user, bot, run/agent (capability-bound) and named services (family
  bound). Metadata does not imply plaintext.
- **SecretRef sources:**
  - `vault:user/<name>` and `vault:bot/<bot>/<name>`
  - `env:<NAME>`
  - `keychain:<service>/<provider>[/<slot>]` (existing slots)
  - `file:<absolute path>` (user/service only, permissions checked on Unix)
  - `external:<provider>/<id>` is rejected unless an operator supplies a
    provably configured provider; none exists in this repo, so it fails closed.
  - `command:` is rejected (no sandbox justifies it); unsupported references
    never resolve to empty.
- **Runtime resolver:** resolves short-lived, can cache with a short TTL keyed
  by reference + record revision + key ID + principal; invalidates on
  create/update/delete/rotate; errors are explicit (`missing`, `revoked`,
  `expired`, `key_unavailable`, `corrupt_ciphertext`, `access_denied`,
  `unsupported_reference`, `provider_unavailable`). It exposes a redacted
  wrapper, never serializes values and supports server-side header injection.
- **Credential allowlist integration:** `vault:...` is accepted as a slot for
  the existing named operations. The operation family maps to record kind and
  service grant, so a provider key cannot be resolved through an MCP slot. This
  lets existing daemon paths use Vault-backed refs without changing callers;
  existing keychain/env behavior stays intact.
- **Audit:** JSONL `<app-data>/vault/audit.jsonl`, 0600, HMAC-SHA256 chain with
  previous MAC; verifies on load/open. Records creation, update, delete,
  revoke, rotation, resolution and denials with actor, record id, revision and
  outcome, never a secret value. Tampering fails closed.

### 4.2 Secure sign-in (accounts service)

- Sign-in methods chosen for this architecture: email + password with
  Argon2id, server-side cookie sessions with access/refresh rotation, CSRF,
  email verification, password reset, logout/global revocation, throttling and
  reauthentication for sensitive operations.
- Methods implemented in the follow-up: TOTP MFA (RFC 6238 HMAC-SHA1) with
  single-use hashed recovery codes, sign-in challenges, reauthentication and
  lockout; see [authentication.md](authentication.md) for the full identity
  lifecycle, edge-case matrix, deployment runbook and adversarial review.
- Methods deliberately deferred and documented: WebAuthn/passkeys (needs a
  vetted RP/origin/attestation stack and browser registration UI), web
  OAuth/OIDC (no configured identity provider), SMS/email OTP (needs an
  external messaging provider and weakens recovery). The existing daemon
  provider OAuth (ChatGPT) remains PKCE/state/nonce checked and is not part of
  web sign-in.
- **Password storage:** Argon2id PHC strings using `argon2` 0.5.3 with explicit
  memory/time/parallelism parameters. Container/session partner: none stored.
- **Sessions:** random 256-bit identifiers; only hashes stored in the accounts
  store; session record has account id, creation/expiry/absolute expiry, last
  seen, label and rotation state. Access cookie short-lived, refresh cookie
  longer; refresh rotates both tokens and a replayed old refresh token revokes
  the session. `HttpOnly`, `SameSite=Lax` for access and `Strict` for refresh,
  `Secure` when configured for HTTPS/public origin. Sessions deleted on logout,
  logout-all, password reset.
- **CSRF and origins:** web forms carry a per-session CSRF token; cookie-auth
  JSON mutations require `X-CSRF-Token`; `Origin`/`Referer` checked against the
  configured `public_origin` when present. Bearer-token API calls are not
  cookie-ambient and do not use CSRF.
- **Email verification and reset:** 32-byte random tokens, stored hashed,
  single-use, time-limited. Request responses are generic. Delivery is through
  an explicitly configured mail transport; if absent the token endpoints return
  a clear unavailable error instead of a fake success. Verification is required
  when configured (`require_email_verification`).
- **Throttling:** failed password attempts tracked per normalized email hash
  in the store with progressive lockout; applies equally to unknown emails
  (uniform behavior and dummy Argon2 verification) to avoid enumeration.
- **Reauthentication:** sensitive operations (password change, session
  revocation, account token rotation) require a recent password confirmation
  recorded on the session; otherwise `reauth_required`.
- **Deployment:** reuses the loopback-only HTTP server; adds explicit
  `public_origin`, `secure_cookies`/HTTPS requirement and `trusted_proxy` flag.
  Forwarded headers are ignored unless `trusted_proxy` is explicitly enabled;
  the service never enables trusted-proxy authentication automatically.
  Cookies never go into query strings or hidden HTML forms.
- **Legacy API compatibility:** existing `/v1/accounts` bearer-token API stays
  for daemon/desktop linking and existing scripted checks; new password paths
  are additive. Web pages stop putting tokens in URLs and use sessions.

### 4.3 Agent and storage rules

- Agents never receive Vault plaintext through bridge tools or model prompts.
  Credentials are resolved server-side at use time; MCP HTTP injection stays in
  daemon-to-server headers. Stdio MCP env injection is documented as a
  configured integration trust boundary and restricted by allowlist.
- Object storage (Studio S3/R2 staging) keeps access keys in allowlisted
  credential slots, never in agent prompts or browser state; local file
  storage is not encrypted by default, and backup/retention instructions are
  documented. Vault is the encrypted-at-rest store for secrets, not a blanket
  content encryption layer for media.
- Existing storage backends verified in this repo: local filesystem;
  Studio staging via configured S3/R2 credentials (no live bucket configured
  here, so live verification is BLOCKED and a procedure is documented).

## 5. Verification rules

Results are classified as PASS (executed against real local code/binaries and
configured filesystem), FAIL, BLOCKED (real external dependency/authorization
missing) or NOT VERIFIED. Unit tests with narrow test doubles are not presented
as integration proof. No real user data, existing credentials, active sessions
or production accounts are modified during verification; real-environment runs
use a fresh temporary app-data folder and the actual built binaries. Live mail
delivery, live Stripe, real OAuth providers, real object storage and any
external provider API calls are BLOCKED unless configured credentials exist and
explicit authorization is given.

Verification matrix is updated at the end of the work in section 8 (the
operator runbook lives in [docs/vault-and-secure-sign-in.md](vault-and-secure-sign-in.md)
and [accounts/README.md](../accounts/README.md)).


## 6. Vault implementation

### 6.1 Modules and ownership

- `daemon/src/vault/` is a separate security domain with one responsibility per
  file: `crypto.rs` (XChaCha20-Poly1305 + HKDF + HMAC), `key.rs`/`key_source.rs`
  (master keys, key ring, file/keychain sources), `store.rs` (atomic 0600 JSON
  store + short cross-process lock), `record.rs`/`record_validate.rs` (record
  identity, kind, owner, grants and validation), `record_ops.rs` (create,
  update, delete, revoke), `resolve.rs`/`service_ops.rs` (principal resolution
  and allowlist service operations), `capability.rs` (short-lived revocable
  handles), `secret_ref.rs` (typed references), `resolver.rs` (redacted runtime
  resolver and header injection), `rotate.rs` (rewrap + audit re-MAC),
  `audit.rs` (HMAC chain), `access.rs` (permission matrix), `error.rs` (stable
  codes), `mod.rs` (Vault lifecycle/status).
- `daemon/src/provider/credentials/` keeps the allowlist seam. `vault:...`
  references are accepted for every slot family and resolve only through
  `Vault::resolve_service`, which binds the record kind to the family's service
  (`provider`, `plan`, `subscription`, `push`, `channels`, `studio`, `videogen`,
  `mcp`). `keychain:` slots use the OS keychain when available; otherwise
  (or with `HUTCH_CREDENTIAL_STORE=file`) they are stored encrypted in the
  Vault under a deterministic `vault:user/fallback-<hash>` record. The old
  plaintext `secrets/credentials.json` backend was removed; it is no longer
  read or written (operators re-enter old keys once).
- `daemon/src/channel/routes/vault.rs` and `vault_admin.rs` expose the
  bearer-gated routes; `daemon/src/cli/vault.rs` adds
  `hutch-daemon vault status|list|verify|audit|init|rotate`.
- `clients/desktop` exposes Settings > Vault through `commands_vault.rs` and
  `views/settings-vault.js`: masked write-only secret entry, masked value
  replacement, revoke/delete, verify, rotate, capability revoke and audit
  history. Values are never returned to the webview or stored in JS state.

### 6.2 Encryption and key hierarchy

- Every record has a random 256-bit data key. The value is sealed with
  XChaCha20-Poly1305 using a random 24-byte nonce and AAD
  `hutch-vault-value-v1|<id>|<owner>|<kind>|<revision>`.
- The data key is wrapped with XChaCha20-Poly1305 under a per-key-id KEK derived
  from the master key with HKDF-SHA256 (`hutch-vault-kek-salt-v1` and
  `hutch-vault-kek-v1:<key_id>`), with its own random nonce and AAD
  `hutch-vault-dek-v1|<key_id>|<binding>`.
- The envelope is versioned (`version: 1`, `key_id`, `wrap_nonce`,
  `wrapped_dek`, `value_nonce`, `ciphertext`). Swapping envelopes between
  records, moving a record to another owner/kind/revision, tampering ciphertext
  or using the wrong key all fail authentication (`vault_corrupt_ciphertext`,
  `vault_key_unavailable`).
- Master key sources (highest first): `HUTCH_VAULT_MASTER_KEY` (64 hex; optional
  `HUTCH_VAULT_PREVIOUS_MASTER_KEYS`), `HUTCH_VAULT_KEY_FILE` (64-hex key or a
  versioned key-ring JSON `{version, active, keys}`), OS keychain
  (`secret-tool`, service `hutch`, provider `vault-master`). Key files must be
  mode 0600 (no group/other bits) and outside the app-data directory. A missing
  key is a hard error on every operation; nothing is generated or written next
  to the store.
- Key ids are `mk-` + the first 12 hex characters of SHA-256(master key).
- Rotation (`POST /v1/vault/rotate` or `hutch-daemon vault rotate`) loads the
  staged ring (new key active plus old keys), rewraps every record's data key
  without re-encrypting values, re-MACs the audit chain under the active key,
  and reports `rewrapped`, `previous_active_key_id` and `active_key_id`. If an
  old key is missing from the ring it fails before writing; the old key must
  stay in the ring until the command succeeds.
- `hutch-daemon vault init --key-file PATH | --keychain` generates a new key
  and writes it to the explicit source; the hex key is never printed. It refuses
  a path inside app-data.

### 6.3 Audit and access control

- `<app-data>/vault/audit.jsonl` (0600, 0700 folder) records create, update,
  delete, revoke, rotate, verify, metadata view/list, resolve (ok/denied/error)
  with sequence, timestamp, actor, record id, revision, outcome and a short
  sanitized detail. The MAC covers the previous MAC and every field using an
  HKDF-derived audit key; the chain is verified on open and every read.
  Tampering fails closed with `vault_audit_tampered`. No secret value is ever
  logged.
- Principals: `User` (local operator; full metadata/admin), `Bot(id)` (resolve
  own records or records explicitly granted to it, and only with a live
  capability naming the exact reference), `Agent{run_id, bot_id}` (same, bound
  to the run id; revoked by `revoke-run`), `Service(name)` (resolve/create/
  update/delete only records of the service's own kind). Metadata access does
  not imply plaintext access.
- Capabilities are in-memory handles (`cap-<32 hex>`) with a principal, exact
  allowed `vault:` references, a 1-86400 second TTL, revocation by id, by run,
  by bot or all. The channel route `POST /v1/vault/capabilities` mints them;
  expired or revoked handles stop resolution immediately.
- Resolution errors are explicit and never fall back: missing/revoked/expired
  records, owner or kind mismatch, denied capability, corrupt envelope, missing
  key, unsupported reference. `ResolvedSecret` has a redacted `Debug`, no
  `Display`/serialization, and wipes its buffer on drop; `SecretResolver` adds
  guarded `env:` and `file:` references (file must be 0600, absolute, no `..`),
  refuses `command:`, fails closed for unconfigured `external:` providers, and
  supports egress-time header injection (`inject_header`). Bot and agent
  principals cannot resolve `env:` or `file:` references.

## 7. Secure sign-in implementation

- `accounts/src/auth/` separates password hashing (`password.rs`), sessions
  (`session.rs`), cookies (`cookies.rs`), throttling (`throttle.rs`),
  one-time tokens (`tokens.rs`), mail transport (`mail.rs`), config/origin
  rules (`config.rs`), audit (`audit.rs`), signup/signin/refresh (`ops.rs`) and
  management operations (`ops_manage.rs`). `auth_routes.rs` serves `/v1/auth/*`
  JSON; `auth_web.rs` and `auth_pages.rs` render the web pages.
- Argon2id (19 MiB, t=2, p=1, 32-byte output, 16-byte random salt, PHC string);
  dummy verification for unknown emails; 12-256 byte password policy.
- Sessions: 256-bit access/refresh tokens stored hashed, access TTL 15 min,
  refresh TTL 14 days rotated per refresh, absolute cap 30 days, previous
  refresh hash kept for replay detection (reuse revokes the session). Per
  session CSRF token. `HttpOnly` cookies with `SameSite=Lax` (access, `/`),
  `SameSite=Strict` (refresh, `/v1/auth`) and `Secure` in TLS mode.
- CSRF: token required on cookie-auth mutations via `X-CSRF-Token` or form
  `csrf_token`; `Origin`/`Referer` checked when present. Browser web forms and
  the account page carry the session CSRF token; account bearer tokens are no
  longer embedded in URLs or HTML.
- Recovery: password reset tokens (32 random bytes, stored hashed, 1 h TTL,
  single-use atomic consume), verification tokens (24 h TTL, single-use). Both
  are delivered only through the configured `mail_command` argv (message on
  stdin); without one the endpoint returns `503 mail_unavailable`. Reset
  confirms revoke all sessions and clear throttle state; responses for requests
  are generic.
- Reauthentication: `POST /v1/auth/reauth` verifies the password and records a
  5-minute window on the session; logout-all, other-session revocation, password
  change and legacy bearer token rotation require it (`reauth_required`).
- Throttling is keyed by normalized email hash for known and unknown addresses
  (30 s / 5 min / 15 min / 1 h progressive lockout) and stored in the accounts
  file, bounded to 10,000 entries. Because the service is a single loopback
  process with one data file, there is no cross-instance counter; if an operator
  fronts it with a reverse proxy, the proxy should also rate-limit.
- Config validation refuses `http` non-loopback `public_origin`, an `https`
  origin without `secure_cookies`, and `trusted_proxy` without `public_origin`.
  Forwarded identity headers are never trusted; the listener remains loopback.

## 8. Verification matrix (2026-12-29)

Executed against the real built binaries with fresh temporary app-data and a
real configured local mail command (`tee`), via
`python3 scripts/vault_signin_smoke.py`:

- **Vault (PASS, 27 checks):** keyless status/503 fail-closed; bearer gate;
  key-file init/0600/outside-app-data/inside-app-data refusal; encrypted create
  and metadata-only list; ciphertext at rest; verify; update revision; duplicate
  409; bad id 400; bot record + capability mint/list/revoke; audit entries with
  no secret; tampered ciphertext refused; tampered audit refused; staged rotation
  rewrap/verify/old-key removal; missing key reported and no auto-generation.
- **Accounts (PASS, 21 checks):** required verification signup/mail/blocked
  sign-in/verify/single-use; hardened cookies; Argon2id hash and no raw token in
  the store; CSRF refusal; reauth requirement; reauth; logout-all; refresh
  rotation and replay revocation; generic reset request, confirm, single-use,
  old password refused, new password accepted; unknown-email throttle; legacy
  bearer API still works.
- **Automated tests (PASS):** `cargo test -p hutch-daemon --test vault --test
  vault_ops --test vault_security --test vault_refs` (19 tests) and
  `cargo test -p hutch-accounts` (auth 9 + flows 10 + existing entitlement,
  student, trial tests). Desktop JS tests for the Vault tab pass
  (`node --test clients/desktop/web/tests/settings-vault.test.js`).
- **BLOCKED:** live external SMTP delivery (no external relay/SMTP configured;
  verified with the configured local `tee` transport), live Stripe, OAuth/OIDC
  and WebAuthn/Passkey flows (none configured; deliberately deferred).
- **NOT VERIFIED:** multi-host/distributed session throttling (single-process
  service by design), a live external object-storage bucket for Studio staging
  (credentials not present), and live delivery of account-link encryption
  (see limitations).

## 9. Operator runbook

### 9.1 First-time Vault setup

```sh
# 1. Create a master key outside app-data (0600). Prints only the key id.
hutch-daemon vault init --key-file /secure/path/hutch-vault-key.json
export HUTCH_VAULT_KEY_FILE=/secure/path/hutch-vault-key.json
#    or store it in the OS keychain (Linux Secret Service):
hutch-daemon vault init --keychain

# 2. Install the same variable in the daemon and every client process.
hutch-daemon vault status           # key_present: true, key_source, counts
hutch-daemon vault verify           # decrypts/authenticates every envelope
```

Without a key, Vault reads/writes fail with `vault_key_unavailable`; the
plaintext file fallback is gone.

### 9.2 Using Vault references

Store a secret (`POST /v1/vault/records`, Settings > Vault, or the credential
seam), then reference it as `vault:user/<id>` or `vault:bot/<bot>/<id>` in the
credential slots/provider records. Values are write-only through every route;
`hutch-daemon vault list` shows metadata only. Existing keychain slots keep
working and use the encrypted Vault fallback when no keychain is present or
`HUTCH_CREDENTIAL_STORE=file` is set. Old `secrets/credentials.json` is not
read; re-enter those keys and delete the old file.

### 9.3 Backup, restore and key loss

- Back up `<app-data>/vault/store.json` and `<app-data>/vault/audit.jsonl`
  together, and back up the master key file **separately** (or ensure the
  keychain is backed up). Ciphertext without the key is unrecoverable by
  design.
- Restore both the store and audit files with their key into the same
  app-data path with the same `HUTCH_VAULT_KEY_FILE`/env configuration, then run
  `hutch-daemon vault verify`.
- If the master key is lost, do not create a new key beside the store and do
  not delete the store until the old key is confirmed unrecoverable. A new key
  cannot decrypt old records; re-provision affected credentials deliberately.

### 9.4 Rotation

1. Create a new 64-hex key and write a key-ring JSON
   `{"version":"1.0.0","active":"<new mk-...>","keys":{"<new mk-...>":"<new hex>","<old mk-...>":"<old hex>"}}`
   (the key id is `mk-` + the first 12 hex of SHA-256 of the key bytes).
2. Point `HUTCH_VAULT_KEY_FILE` at the ring and run
   `hutch-daemon vault rotate` (or `POST /v1/vault/rotate` with the daemon
   configured for the ring). Confirm `rewrapped` equals the record count and
   `hutch-daemon vault verify` passes with the new-only ring.
3. Remove old keys from the ring only after verification. If rotation fails
   partway, keep both keys and re-run; nothing is rewritten until every old key
   is present.

### 9.5 Accounts service deployment

- Start with a config JSON and keep the listener on `127.0.0.1`.
- For TLS termination in front of the service, set `public_origin` to the exact
  external `https://` origin and `secure_cookies: true` (startup refuses the
  mismatch). Behind a proxy, the proxy must be the only network path to the
  service; `trusted_proxy: true` is only accepted with `public_origin` and never
  enables forwarded-identity authentication.
- Configure `mail_command` (argv list, e.g. `["/usr/sbin/sendmail","-t"]`) for
  verification and reset links; without it those endpoints return
  `503 mail_unavailable`.
- The service file is `data_file` (0600 on Unix). Back it up with the same care
  as sessions/accounts; it contains password hashes, hashed session/reset
  tokens and audit events, never plaintext passwords or tokens.
- Legacy email-only accounts created by `POST /v1/accounts` keep bearer-token
  API access but cannot use password sign-in until a reset/verification flow
  sets a password.

### 9.6 Incident response

- Suspected session/refresh theft: revoke all sessions via the account page
  (`logout-all` after reauth) or the bearer `POST /v1/accounts/{id}/...`
  rotation; rotate the legacy account token and password.
- Suspected Vault key exposure: stage a new key ring and run `vault rotate`;
  rotate the affected upstream credentials; review `vault/audit.jsonl` and the
  accounts `auth.audit` events. A tampered audit chain refuses to load
  (`vault_audit_tampered`) — preserve the file for forensics and restore from
  backup.
- Suspected host compromise while keys are unlocked: application-layer
  encryption cannot protect live process memory; treat all stored credentials as
  exposed, rotate them from another host, and rebuild.

## 10. Known limitations and residual risks

- A fully compromised running daemon/accounts process (or root reading process
  memory while keys are loaded) can decrypt active secrets; host/OS separation,
  a KMS/remote signer, and monitoring are the mitigations.
- The local account link file `<app-data>/account/account.json` still stores
  the web account bearer token and sync key in plaintext at 0600 (Gap 7). It
  needs the OS-user isolation and disk encryption controls noted in section 3.7
  until it is migrated to Vault-backed references.
- Stdio MCP servers receive their configured credentials in the child
  environment; that is a configured integration trust boundary, confined by
  allowlisted slots and redaction.
- WebAuthn/passkeys, OAuth/OIDC web sign-in and MFA are not implemented; the
  daemon's provider OAuth (ChatGPT PKCE/state/nonce) remains the only OAuth
  flow. Email verification is the only second-factor-like control available
  when required.
- Account throttling and sessions live in one process/file; distributed
  deployments need a shared store or proxy-level rate limiting. The accounts
  service intentionally binds loopback only.
- File/media storage is not encrypted at rest; Vault encrypts secrets, not user
  content. Studio S3/R2 staging keeps credentials in the credential seam and has
  no live bucket configured here (live verification BLOCKED).
- Live external mail, Stripe, provider APIs and object storage were not
  exercised in this environment; only the real accounts/daemon binaries,
  filesystem stores and the configured local mail command were executed.
- Deleted ciphertext may persist on storage media until overwritten; backups of
  ciphertext without keys are unrecoverable by design.
