# Authentication, identity and secure sessions (accounts service)

This document is the architecture, threat model, deployment guide, operator
runbook, edge-case matrix and adversarial review for Hutch's web identity and
authentication system. It covers the `accounts/` service (`hutch-accounts`).
The daemon's provider OAuth flows (ChatGPT PKCE/state/nonce, Studio publisher
OAuth) are separate and remain documented in
[vault-and-secure-sign-in.md](vault-and-secure-sign-in.md) and
[providers/README.md](providers/README.md).

## 1. What exists and why no new identity provider

Hutch's own identity surface is the loopback `accounts/` service that already
owned accounts, Stripe entitlement, household devices and encrypted sync. It
previously had email-only signup plus a permanent bearer token. That token was
leaked through URLs and hidden form fields and had no session, revocation,
password or audit model.

This work hardens and extends that service rather than adding an external
identity provider:

- The web service stays loopback-only HTTP behind an operator-configured TLS
  reverse proxy when exposed beyond localhost.
- Accounts, passwords, sessions, MFA state, throttles and audit live in one
  atomic 0600 JSON store (`data_file`) shared by every running instance.
- The legacy `POST /v1/accounts` bearer-token API stays for daemon/desktop
  linking and existing scripted proof; its token is now rotated only after
  reauthentication and is no longer embedded in web pages or URLs.
- No third-party auth SDK or hosted IdP is introduced. Cryptography uses
  vetted crates (`argon2`, `hmac`, `sha1`, `sha2`, `getrandom`).

## 2. Identity lifecycle

1. **Registration** (`POST /v1/auth/signup`, `POST /web/signup`): email +
   password (12-256 bytes). Passwords are hashed with Argon2id (19 MiB memory,
   2 iterations, 1 lane, 32-byte output, 16-byte random salt, PHC string).
   Signup never creates a session, always returns the same generic accepted
   response, and never reveals whether an address already exists. An existing
   address receives a notification email instead of a new account.
2. **Email verification**: a 32-byte random token (stored SHA-256 hashed,
   24-hour TTL, single-use, superseded by a newer request) is delivered only
   through the operator-configured `mail_command`. `require_email_verification`
   blocks sign-in until verified. Resend is email-only, generic, rate-limited.
3. **Sign-in** (`POST /v1/auth/signin`, `POST /web/signin`): normalized email
   lookup, uniform failure message, dummy Argon2id verification for unknown or
   password-less accounts, progressive lockouts keyed by email hash (and client
   address hash when `trusted_proxy` is set). If MFA is enabled, a 5-minute
   hashed challenge is stored and a short-lived `HttpOnly; SameSite=Strict`
   challenge cookie is set instead of a session.
4. **Session issuance**: 256-bit random access and refresh tokens; only their
   SHA-256 hashes are stored. Access TTL 15 minutes, refresh TTL 14 days
   rotating on every refresh, absolute session cap 30 days, at most 20
   sessions per account (oldest evicted).
5. **Refresh** (`POST /v1/auth/refresh`): requires the refresh cookie plus the
   session's CSRF token. Rotates both tokens. Reusing the previous refresh
   token within a 5-second grace window (concurrent tabs) is rejected without
   revoking; reuse after that window revokes the whole session as suspected
   theft. The previous access token remains valid only until its original
   15-minute expiry so in-flight tab requests do not fail on rotation.
6. **Sign-out** revokes the current session and clears cookies. **Sign out
   everywhere** (`logout-all`) and **revoke other sessions** require recent
   reauthentication. **Session management** lists label/created/last-seen/
   expiry metadata and revokes individual sessions only for the owning account.
7. **Password change** requires the current password plus MFA factor when
   enabled; changes the Argon2id hash and revokes every session and token.
8. **Password reset** (`request` generic 202, `confirm` single-use 1-hour
   token) sets a new password, revokes all sessions and tokens, clears login
   throttle state and marks email verified. It never disables MFA: signing in
   after a reset still requires the second factor.
9. **MFA enrollment** (`POST /v1/auth/mfa/enroll`, requires reauth):
   generates a 160-bit base32 secret and an `otpauth://totp/Hutch:...` URI
   (SHA-1, 6 digits, 30 s). `confirm` verifies a code and enables MFA,
   returning ten 80-bit recovery codes once. Only SHA-256 hashes of recovery
   codes are stored. Each code is single-use and regenerating codes invalidates
   all previous ones. Lost devices use an unused recovery code at sign-in or
   reauthentication. Disabling MFA requires recent reauthentication (including
   the second factor when enabled).
10. **Email change** (requires reauth): validates and de-duplicates the new
    address, stores a pending change, sends a 24-hour single-use confirmation
    token to the new address and a notice to the old address. The old address
    stays active until confirmation. Confirmation updates the identity, revokes
    every session and token, and sends a final notice to the old address.
11. **Account deletion** (requires reauth, password + MFA factor, and typing
    the account email): erases the account, sessions, devices, MFA state,
    recovery codes, challenges, one-time tokens, throttles and sync blob; the
    remaining audit records contain no email or secret. The local computers
    keep their files.
12. **Household devices** are listed on the account page and removable after
    reauth; session revocation and device removal are separate controls.

## 3. Transport, cookies, CSRF, CORS and headers

- Loopback listener enforcement stays (`127.0.0.1`, `::1`, `localhost` only).
- Access cookie: `hutch_session`, `HttpOnly`, `SameSite=Lax`, `Path=/`.
  Refresh cookie: `hutch_refresh`, `HttpOnly`, `SameSite=Strict`, `Path=/`.
  MFA challenge cookie: `hutch_mfa`, `HttpOnly`, `SameSite=Strict`, `Path=/`,
  5-minute `Max-Age`. All get `Secure` when `secure_cookies` is true or
  `public_origin` is HTTPS; clearing sets `Max-Age=0` and an epoch `Expires`.
- Tokens never appear in query strings, hidden fields or HTML. The only values
  in page HTML are the per-session CSRF token (required by forms), a one-time
  MFA secret/recovery display on the immediate response, and a one-time
  rotated legacy token display; those are escaped.
- Every cookie-authenticated mutation requires `X-CSRF-Token` (JSON) or the
  `csrf_token` form field, and `Origin`/`Referer` must match `public_origin`
  (or the request Host for loopback development) when present. Bearer-token
  legacy API calls are not cookie-ambient and do not use CSRF.
- No CORS permission header is ever emitted; `OPTIONS` returns 405. Responses
  carry `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline';
  img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri
  'none'`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`,
  `Referrer-Policy: no-referrer`, `Cross-Origin-Opener-Policy: same-origin`,
  `Cross-Origin-Resource-Policy: same-origin`, `Permissions-Policy` and
  `Cache-Control: no-store`; HTTPS mode adds HSTS.
- Email links are built from `public_origin` when configured; otherwise the
  Host header is honored only for loopback addresses (non-loopback falls back
  to `http://127.0.0.1`), preventing Host-header link poisoning.
- Forwarded headers are never trusted for identity. `trusted_proxy` requires
  `public_origin` and only enables client-address throttle keys from the last
  `X-Forwarded-For` hop.

## 4. Reauthentication touched operations

Sensitive operations require `reauthenticated_at` within 5 minutes, set by
`POST /v1/auth/reauth` after verifying the password and, when MFA is enabled, a
current TOTP code or unused recovery code:

- sign out everywhere / revoke other sessions / revoke another session
- rotate the legacy desktop/daemon bearer token
- enroll MFA, disable MFA, regenerate recovery codes
- change email address
- remove a household device
- password change, account deletion and email change additionally confirm the
  password/MFA factor inline even if a reauth window exists.

## 5. Throttling and account enumeration resistance

- Sign-up responses are identical for new and existing addresses; Argon2 runs
  before the existence check; existing owners receive a notification email.
- Password reset and verification-resend responses are identical for known and
  unknown addresses (and uniformly rate-limited).
- Sign-in and reauthentication return one generic credential failure and run
  dummy Argon2id verification for unknown/password-less accounts.
- Per-email-hash progressive lockouts (30 s after 5, 5 min after 8, 15 min
  after 11, 1 h after 15) apply equally to unknown addresses, persisted in the
  shared store and bounded to 10,000 entries. MFA attempts lock per account
  and invalidate the challenge after five wrong codes. Behind `trusted_proxy`
  a per-client-address key is also recorded.
- Because every instance reloads the shared store under a file lock, throttle
  state, token single-use, session revocation and recovery-code consumption
  are consistent across instances that share one data file. Multi-host
  deployments need a shared database or reverse-proxy rate limiting; this
  service is a single-host binary and loopback-only by design.
- Clock skew: TOTP accepts ±1 step (30 s) and rejects the future/used step;
  token expiry comparisons use one server clock. Run NTP on the host.

## 6. Audit trail

`data.auth.audit` (bounded to 2,000 events) records signup, duplicate signup
no-op, sign-in ok/denied/mfa pending, refresh rotation/reuse/revocation,
sign-out, session revocation, logout-all, reauth, password change/reset,
email verification/change, MFA enrollment/confirmation/disable/recovery use/
rotation, token rotation, device removal and account deletion. Events contain
time, event name, account id (when known), outcome and a short sanitized
detail; passwords, tokens, codes, secrets, cookies and request bodies are never
recorded. `GET /v1/auth/audit` returns the account's own recent events.

## 7. MFA, passkeys and OAuth/OIDC decisions

- **MFA implemented:** TOTP (RFC 6238 via HMAC-SHA1, RFC 4226 truncation),
  recovery codes, sign-in challenge, reauth enforcement, lockout and audit.
  SMS/email OTP was rejected because it depends on an email/SMS provider and
  adds weak channel recovery; TOTP works without external services.
- **Passkeys/WebAuthn deferred:** no vetted WebAuthn/COSE/attestation crate is
  available in the approved dependency set and hand-rolling credential
  verification would violate the no-hand-rolled-crypto rule. If added later it
  must validate RP ID/origin against the configured origin, single-use
  challenges, credential-id binding, sign-count regression, user verification
  and resident-key flags, and ship a browser registration UI. The account page
  does not display a non-functional passkey control.
- **Web OAuth/OIDC deferred:** there is no configured identity provider or
  client credentials for the web accounts service. The existing daemon
  provider OAuth (ChatGPT) and Studio publisher OAuth already enforce PKCE S256,
  random state, nonce/ID-token validation, loopback redirect URIs and bounded
  callback deadlines; provider outages surface as explicit 502/503 errors
  without issuing local sessions. Adding web OIDC later requires discovery
  allowlisting, state/nonce/PKCE validation, exact redirect-URI matching and an
  explicit provider-outage error path.

## 8. Configuration and deployment

`hutch-accounts serve --config accounts-config.json` fields:

| Field | Meaning |
| --- | --- |
| `listen` | Loopback `host:port` (non-loopback is refused at startup). |
| `data_file` | Atomic 0600 accounts/auth JSON store; back it up. |
| `stripe_api_base`, `stripe_secret`, `stripe_webhook_secret` | Optional Stripe test-mode checkout (live keys refused). |
| `clock_file` | Test-only unix clock file; unset uses system time. |
| `public_origin` | Exact external origin used for links and Origin checks. HTTPS, or HTTP only for loopback. |
| `secure_cookies` | Must be `true` when `public_origin` is HTTPS; startup refuses mismatches. |
| `require_email_verification` | Blocks sign-in until the email link is consumed; requires `mail_command`. |
| `mail_command` | Non-empty argv list executed with the RFC 5322 message on stdin (e.g. `["/usr/sbin/sendmail","-t"]`). No fake delivery: missing command returns `503 mail_unavailable`. |
| `trusted_proxy` | Requires `public_origin`; only enables client-address throttle keys from `X-Forwarded-For`; never trusted for identity. |

Reverse-proxy requirements:

1. Terminate TLS at the proxy and set `public_origin` to the exact external
   `https://` origin with `secure_cookies: true`.
2. Forward only to the loopback listener; the proxy is the sole network path.
3. Do not inject or forward identity headers; the service ignores them.
4. Preserve the `Host` header matching `public_origin`; never log cookies,
   tokens or request bodies; rate-limit at the proxy as a second layer.
5. Keep the data file on a local filesystem shared by all instances; do not run
   multiple hosts against separate copies expecting shared revocation.

Mail configuration: configure a real SMTP/sendmail command for production.
The local acceptance proof uses `tee -a` as a real configured command writing
to a temp file; external SMTP delivery is BLOCKED in this environment because
no relay credentials exist. Tokens are never printed to service logs.

File permissions and backup: the data file and lock file are created 0600 on
Unix. Back up `data_file`; it contains Argon2id hashes, hashed session/refresh/
reset/verification tokens, TOTP secrets and hashed recovery codes, never
plaintext passwords or raw session/reset tokens. Restore with the service
stopped and file mode 0600.

Incident response:

- Suspected session theft: sign in, reauthenticate and use **Sign out
  everywhere**; rotate the desktop/daemon token; review the account audit
  events.
- Suspected password compromise: reset the password (revokes sessions while
  preserving MFA) and review sessions/devices.
- Suspected MFA device loss: sign in with a saved recovery code, reauthenticate
  and disable or regenerate codes from the account page.
- Lost both MFA device and recovery codes: there is intentionally no password
  reset or email-only MFA bypass. The local operator must restore the account
  from a backup or delete/recreate it; document this in support procedures.
- Suspected host compromise while the service runs: treat stored password
  hashes, TOTP secrets and the legacy token as exposed; rotate credentials and
  rebuild from a clean host.

## 9. Edge-case matrix

| Case | Behaviour and coverage |
| --- | --- |
| Concurrent login sessions | Per-account cap 20, oldest evicted; each session independent; tested (`auth.rs`, `auth_flows.rs`, `auth_concurrency.rs`). |
| Multiple browser tabs | Access token remains valid through refresh rotation; previous refresh token within 5 s grace returns `refresh_in_progress` without revoking; tested concurrently. |
| Multiple devices | Separate labelled sessions and household devices; session/device lists and revocation tested. |
| Expired/revoked sessions | 401 `session_expired` with cookie clear; access auto-refresh on `/account`; expired refresh redirects `/signin?expired=1`; revocation reloads from shared file. |
| Refresh-token replay | Reuse of previous token outside grace revokes the session and audit records `refresh_reuse`; replay tests in auth/concurrency/smoke. |
| Account deletion | Reauth + password/MFA + email confirmation; removes account, sessions, devices, tokens, MFA and sync blob; tested. |
| Email address changes | Reauth, pending state, confirmation to new address, notice to old, uniqueness check, token expiry/supersede, full session revocation; tested. |
| Unverified accounts | Signup generic; sign-in blocked only after correct password; resend generic; verification token single-use/expiry; tested. |
| Password changes during active sessions | Current password + MFA factor; revokes all sessions/tokens and clears cookies; tested. |
| Lost MFA devices | Recovery code signs in or reauthenticates once; code reuse refused; regeneration invalidates old codes; no password-reset bypass; tested. |
| Recovery-code reuse | Single-use under store lock, including concurrent attempts; tested. |
| OAuth provider outages / state / redirect URIs | Web OIDC deferred; existing daemon PKCE/state/nonce/redirect code reviewed (loopback redirect derived from bound listener; mismatched state/client rejected); provider outages return 502/503 without local session. |
| Invalid redirect URIs / open redirect | No redirect parameter is accepted by auth routes; only fixed local paths or Stripe checkout URL from configured API; email change/verify links use `public_origin` or loopback host. |
| Clock skew | TOTP ±30 s with replay step tracking; expiry uses service clock (`clock_file` in tests); NTP documented. |
| Distributed rate limiting | Shared store synchronises throttles across instances on one data file; per-client key behind `trusted_proxy`; proxy rate limiting documented for multi-host. |
| Cookies behind HTTPS proxies | Explicit `public_origin` + `secure_cookies` validation; `Secure`/HSTS asserted; forwarded proto never consulted; startup refuses insecure combos. |
| WebSocket authentication | No WebSocket endpoint exists in the accounts service or daemon; SSE daemon routes stay behind the bearer channel token. If WebSockets are added, authenticate the upgrade with a session/token before accepting and enforce Origin/CSRF-equivalent checks. |
| CSRF and CORS | Per-session token + Origin/Referer check on cookie mutations; no CORS headers; preflight refused; tested. |
| Race conditions in session revocation | All mutations serialized by in-process mutex + OS file lock with reload; concurrent refresh/reset/recovery/revoke tests. |
| Host header poisoning | Non-loopback Host ignored when `public_origin` is unset; tested. |
| Malformed/oversized/unicode input | Body limit 2 MB, form/JSON validation, control characters rejected in emails/labels, HTML escaping on all pages; tested. |
| Enumeration | Generic signup/reset/verification responses, dummy Argon2, uniform throttle; tested. |
| Resource exhaustion | Bounded sessions (20/account), challenges (5/account), tokens (2,000), throttle map (10,000), audit (2,000), body 2 MB, header 32 KiB/64 lines. |

## 10. Adversarial review of entry points

Reviewed every route and state change in `accounts/src/auth_routes*.rs` and
`auth_web*.rs`:

| Entry point | Auth/CSRF | Threats considered and result |
| --- | --- | --- |
| `POST /v1/auth/signup`, `POST /web/signup` | Public, Origin check | Enumeration (generic + Argon2 before check), XSS (escaped), mail bombing (verification rate limit), duplicate password overwrite (no mutation) — passed. |
| `POST /v1/auth/signin`, `POST /web/signin` | Public, Origin check | Credential stuffing (progressive shared throttle), timing/user enumeration (dummy Argon2 + generic error), login CSRF (Origin check + JSON content type), MFA bypass (challenge required before session) — passed. |
| `POST /v1/auth/mfa/verify`, `POST /web/mfa` | Challenge cookie, Origin check | Code brute force (5 attempts + per-account throttle), challenge fixation (256-bit hashed token), replay (TOTP last-step + recovery single-use), challenge expiry — passed. |
| `POST /v1/auth/refresh` | Refresh cookie + CSRF + Origin | CSRF (token), stolen old token replay (grace then revoke), concurrent tab race (one winner), revoked session (401) — passed. |
| `POST /v1/auth/signout`, `logout-all`, `sessions/*`, `DELETE /sessions/{id}` | Access cookie + CSRF; reauth for others/all | IDOR across accounts (account id bound from session), CSRF, missing reauth, revocation race — passed. |
| `POST /v1/auth/reauth` | Access cookie + CSRF | Password brute force (throttle), MFA bypass (factor mandatory), session fixation (marks existing session only) — passed. |
| `POST /v1/auth/password/change` | Access cookie + CSRF + password + MFA | Stolen-session takeover without MFA (blocked), session survival after change (revoked) — passed. |
| `POST /v1/auth/password/reset/*`, `email/verify/*` | Public, Origin check; single-use token | Enumeration (generic), token replay/race (atomic consume), expiry, MFA bypass (MFA preserved), mail link host injection (fallback loopback) — passed. |
| `POST /v1/auth/email/change[/confirm]`, `/web/email/change` | Session + CSRF + reauth; token confirm | Unconfirmed takeover (old stays active), collision (409), token reuse/expiry, session survival (revoked), XSS (escaped) — passed. |
| `POST /v1/auth/mfa/enroll|confirm|disable|recovery-codes`, `GET /mfa` | Session + CSRF; reauth for enroll/disable/rotate | Enroll without reauth, secret re-display (only pending and immediate response), disable without factor (reauth requires factor), code reuse (invalidated) — passed. |
| `POST /v1/auth/account/delete`, `/web/account/delete` | Session + CSRF + password + MFA + email confirm | Accidental deletion (typed email), MFA bypass (factor), orphaned sessions/tokens/sync/device data (erased), CSRF — passed. |
| `GET /v1/auth/audit`, `sessions`, `devices`, `/account` | Access cookie (+ auto-refresh) | Cross-account read (session-bound), token leakage in HTML (none), secret leakage in audit (scanned) — passed. |
| Legacy `/v1/accounts/*`, `/v1/sync/*` bearer routes | Bearer token hash constant-time match | IDOR (account id + token match), duplicate legacy email (409), token rotation reauth, sync inactive entitlement (402) — existing tests pass. |
| `/healthz`, `/plans`, `/checkout`, `/signin`, etc. | Public | Clickjacking/CSP/XSS/headers, Host poisoning in links, no CORS — passed. |

Residual risks: a compromised running process can read hashes/TOTP secrets;
TOTP secrets live in the 0600 store (database encryption is an operational
control); single-host shared store does not provide cross-host consistency;
no WebAuthn/OIDC yet; a stolen live access token works until its 15-minute
expiry (previous access remains valid until its original expiry); an attacker
with a valid password can still trigger per-email lockouts (uniform by design);
reset/verification mail delivery timing differs when the mail command runs only
for a registered address (responses and throttles are uniform, timing is not
constant).

## 11. Verification matrix

Commands and real-environment proof are recorded at the end of implementation
in `accounts/README.md` and in the task result; the matrix below reflects the
real local runs on 2026-12-29:

- **Automated tests (PASS, 62 tests):** `cargo test -p hutch-accounts` — unit
  tests for base32/constant-time/TOTP vectors and integration tests covering
  sign-up, sign-in, cookies, CSRF/Origin, headers, refresh rotation/grace/
  replay, throttling, config validation, verification, reset, password change,
  token rotation, MFA enrollment/challenge/recovery/lockout/skew/reauth, email
  change, deletion, devices, audit, session auto-refresh/expiry, shared-store
  concurrency and races, and web form lifecycles.
- **Lint and limits (PASS):** `cargo clippy -p hutch-accounts --all-targets --
  -D warnings`; scoped `check_limits` over `accounts/` and the smoke script
  (all files ≤ 400 lines, functions ≤ 60 lines, no unfinished markers).
- **Real-binary smoke (PASS, 34 checks):** `python3
  scripts/accounts_signin_smoke.py` spawns `target/debug/hutch-accounts` with
  fresh temp data/clock and a real configured local `tee -a` mail command, then
  verifies generic signup, mail verification single-use, hardened cookies,
  refresh grace/replay, TOTP MFA + recovery reuse refusal, reset preserving
  MFA, reauth with MFA, deletion and security headers.
- **BLOCKED:** live external SMTP delivery (no relay configured; local command
  delivery verified), Stripe live/test checkout (not needed for auth), web
  OAuth/OIDC (no configured IdP), passkey/WebAuthn (no vetted stack/browser
  registration flow), multi-host distributed rate limiting (single-process
  loopback design; shared-file multi-instance verified instead).
- **NOT VERIFIED:** browser automation of the server-rendered pages (HTTP
  form flows are exercised; no browser binary automation run), live reverse
  proxy TLS termination (config validation and cookie/HSTS flags tested).
