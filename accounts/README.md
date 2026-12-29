# hutch-accounts: web accounts, secure sign-in, entitlement and encrypted sync

A standalone loopback service for the web side of Relay + Sync. It stores
accounts, Argon2id password hashes, server-side sessions, TOTP MFA state,
Stripe identifiers and entitlement state; serves the checkout, sign-in,
recovery and account-management pages; receives signed Stripe webhooks; and
holds only opaque ciphertext for encrypted sync. Card data never touches this
service; checkout is Stripe-hosted in test mode and live keys are refused at
startup.

Architecture, threat model, deployment guide, edge-case matrix and the
adversarial review live in [docs/authentication.md](../docs/authentication.md).

## Routes

### Pages and session forms

| Method and path | Purpose |
| --- | --- |
| `GET /`, `GET /checkout` | One-screen pricing page with the lapse sentence, plans and trial terms, plus sign-up/sign-in links |
| `GET /plans` | Plan catalog and ruled terms as JSON |
| `GET /signup`, `POST /web/signup` | Create account with email + password; generic response, redirects to `/signin?signup=1` (never auto-signed-in) |
| `GET /signin`, `POST /web/signin` | Password sign-in; sets session cookies or redirects to `/mfa` when MFA is enabled (generic failures, throttled) |
| `POST /web/signout` | CSRF-protected current-session sign-out |
| `GET /mfa`, `POST /web/mfa` | Two-step verification challenge (TOTP code or single-use recovery code) |
| `GET /forgot`, `POST /web/forgot` | Password reset request (generic response; requires configured mail transport) |
| `GET /reset`, `POST /web/reset` | One-time, one-hour password reset form (`Referrer-Policy: no-referrer`) |
| `GET /verify` | Consume a one-time email verification token |
| `POST /web/verify/resend` | Generic resend of a verification link |
| `GET /verify-email` | Consume an email-change token; revokes sessions and redirects to sign-in |
| `GET /account` | Session-based account page: identity status, plan/trial, reauthentication, MFA enrollment/recovery codes, password/email change, sessions, household devices, token rotation, audit, account deletion, sign-out |
| `POST /web/reauth` | Confirm password (+ MFA factor) for sensitive actions |
| `POST /web/password/change`, `/web/email/change` | Password change (revokes sessions) and verified email change request |
| `POST /web/mfa/enroll`, `/web/mfa/confirm`, `/web/mfa/disable`, `/web/mfa/recovery-codes` | MFA enrollment (one-time secret/URI), confirmation (one-time recovery codes), disable, rotate recovery codes |
| `POST /web/sessions/revoke`, `/web/sessions/revoke-others`, `/web/logout-all` | Revoke one session, all others, or everywhere |
| `POST /web/devices/remove` | Remove a household device |
| `POST /web/account-token/rotate` | Rotate the legacy desktop/daemon bearer token (shown once) |
| `POST /web/account/delete` | Delete account after typing the email + password (+ MFA factor) |
| `POST /web/checkout`, `POST /web/trial` | Session + CSRF checkout/trial forms |

### JSON API

| Method and path | Purpose |
| --- | --- |
| `POST /v1/auth/signup` | Generic sign-up (`email`, `password`); never sets a session or reveals whether the address exists |
| `POST /v1/auth/signin` | Password sign-in -> 200 session cookies + CSRF, or 202 `mfa_required` + challenge cookie |
| `POST /v1/auth/mfa/verify` | Verify TOTP `code` or `recovery_code` against the challenge cookie and issue a session |
| `POST /v1/auth/refresh` | Rotate access/refresh cookies (refresh cookie + CSRF + Origin); replay after grace revokes the session |
| `POST /v1/auth/signout` | Revoke current session and clear cookies (CSRF) |
| `GET /v1/auth/sessions`, `DELETE /v1/auth/sessions/{id}`, `POST /v1/auth/sessions/revoke-others` | List own sessions; revoke one/others (reauth for others) |
| `POST /v1/auth/logout-all` | Revoke every session for the account (CSRF + reauth) |
| `POST /v1/auth/reauth` | Password + MFA factor confirmation recorded for 5 minutes |
| `POST /v1/auth/password/change` | Current password + MFA factor; replaces hash, revokes sessions/tokens |
| `POST /v1/auth/password/reset/request`, `/confirm` | Generic request; single-use one-hour token confirmation; preserves MFA |
| `POST /v1/auth/email/verify/request`, `/verify` | Generic resend; single-use verification token |
| `POST /v1/auth/email/change`, `/email/change/confirm` | Reauth-protected change request; confirmation token to the new address |
| `GET /v1/auth/mfa`, `POST /v1/auth/mfa/enroll`, `/confirm`, `/disable`, `/recovery-codes` | MFA status, enrollment (secret/URI once), confirmation (recovery codes once), disable, rotate codes |
| `POST /v1/auth/account/delete` | Reauth + password + MFA factor + typed email confirmation; erases identity data |
| `GET /v1/auth/devices`, `DELETE /v1/auth/devices/{id}` | List/remove household devices (reauth for removal) |
| `POST /v1/auth/account-token/rotate` | Rotate legacy bearer token after reauth (returned once) |
| `GET /v1/auth/audit` | Own recent security events (no passwords/tokens/codes) |
| `POST /v1/accounts` | Legacy API: create email-only account -> account id, bearer token, referral code (kept for daemon/desktop linking) |
| `POST /v1/accounts/{id}/checkout`, `/trial`, `/student/reverify`, `/devices`, `/referrals/redeem` | Legacy bearer-token entitlement operations |
| `GET /v1/accounts/{id}/entitlement`, `/referral` | Entitlement and referral state for the daemon/desktop |
| `DELETE /v1/accounts/{id}/devices/{device_id}` | Remove a device from the household count |
| `POST /v1/stripe/webhook` | Signature-verified, idempotent entitlement transitions |
| `POST /v1/sync/{id}`, `GET /v1/sync/{id}` | Store/read opaque encrypted sync ciphertext while Relay + Sync is active |

## Security model

- **Passwords:** Argon2id (19 MiB, 2 iterations, 1 lane, 32-byte output,
  16-byte random salt, PHC string) via the `argon2` crate; 12-256 byte policy.
  Unknown/password-less accounts get a dummy Argon2id verification so sign-in
  timing does not distinguish addresses.
- **Sessions:** 256-bit random tokens; only SHA-256 hashes stored. Access TTL
  15 min; refresh rotates on every refresh (14-day window, 30-day absolute
  cap); max 20 sessions/account. Previous refresh token reuse within a 5-second
  grace window returns `refresh_in_progress` without revoking (concurrent
  tabs); reuse after grace revokes the session. Previous access token stays
  valid only until its original expiry.
- **Cookies and CSRF:** `hutch_session` (`HttpOnly; SameSite=Lax; Path=/`),
  `hutch_refresh` (`HttpOnly; SameSite=Strict; Path=/`), `hutch_mfa`
  (`HttpOnly; SameSite=Strict; Path=/`, 5 min). All get `Secure` when
  `secure_cookies` is enabled (required for HTTPS `public_origin`). Mutations
  require `X-CSRF-Token` or `csrf_token` plus matching Origin/Referer. No CORS
  headers; CSP, nosniff, frame deny, no-referrer, COOP/CORP and HSTS (TLS)
  are sent on every response.
- **MFA:** TOTP (RFC 6238 HMAC-SHA1, 6 digits, 30 s, ±1 step skew, used-step
  replay tracking) plus ten single-use 80-bit recovery codes (stored hashed),
  five-minute signed challenge cookie, five wrong codes invalidate the
  challenge, per-account lockout. Enrollment/disable/rotation require recent
  reauthentication (which itself requires the factor); password reset never
  bypasses MFA; no email-only MFA reset exists.
- **Reauthentication:** 5-minute window recorded on the session after password
  (+ MFA factor); required for logout-all, revoking other sessions, token
  rotation, email change, MFA changes, device removal. Password change, email
  change and deletion also confirm credentials inline.
- **Recovery and verification tokens:** 32-byte random tokens stored hashed,
  single-use atomic consumption, 1-hour reset / 24-hour email TTL, superseded
  by newer requests. Delivery runs the configured `mail_command` argv (message
  on stdin); no fake delivery (`503 mail_unavailable` if unconfigured or the
  command fails).
- **Enumeration and throttling:** generic signup/reset/verification responses,
  uniform lockouts keyed by normalized email hash (30 s / 5 min / 15 min /
  1 h) for known and unknown addresses, client-address key behind
  `trusted_proxy`; shared file store synchronizes throttles and revocations
  across instances.
- **Storage and concurrency:** single atomic 0600 JSON store plus 0600 lock
  file; every read/write reloads under an in-process mutex and OS file lock.
  Mutations performed before a refused result (throttle/audit/challenge
  attempts/consumed tokens) are committed.
- **Audit:** account-scoped persisted events (bounded 2,000) never contain
  passwords, tokens, codes or request bodies.
- **Deployment config:** `public_origin` (HTTPS, or HTTP loopback only),
  `secure_cookies`, `require_email_verification`, `mail_command`,
  `trusted_proxy`. Startup refuses an HTTP non-loopback origin, an HTTPS
  origin without `secure_cookies`, and `trusted_proxy` without
  `public_origin`. Forwarded headers are never trusted for identity; the
  listener stays loopback-only. Email links use `public_origin` or loopback
  Host fallback to prevent Host-header poisoning.
- **Deferred with rationale:** passkeys/WebAuthn (no vetted stack/browser
  registration UI; hand-rolled crypto barred) and web OAuth/OIDC (no
  configured identity provider). Existing daemon provider OAuth keeps
  PKCE/state/nonce/loopback redirect validation. The account page exposes no
  non-functional passkey/OAuth controls.

## Config, run and deployment

```sh
cargo run -p hutch-accounts -- serve --config accounts-config.json
```

Config fields: `listen` (loopback), `data_file`, optional `stripe_api_base`,
`stripe_secret` (must begin `sk_test_` or `rk_test_`), `stripe_webhook_secret`,
optional `clock_file` (test-only unix-second clock), optional `public_origin`,
`secure_cookies`, `require_email_verification`, `mail_command` (argv array) and
`trusted_proxy`.

For HTTPS behind a reverse proxy set the exact external `https://` origin as
`public_origin` with `secure_cookies: true`, forward only to the loopback
listener, never inject identity headers, keep cookies/tokens out of proxy logs,
and rate-limit at the proxy as a second layer. Back up `data_file`; restore
with mode 0600 while the service is stopped. See
[docs/authentication.md](../docs/authentication.md) for the full runbook and
incident response.

## Tests and verification (2026-12-29)

```sh
cargo test -p hutch-accounts
cargo clippy -p hutch-accounts --all-targets -- -D warnings
cargo build -p hutch-accounts
python3 scripts/accounts_signin_smoke.py
```

- **PASS:** `cargo test -p hutch-accounts` — 62 unit/integration tests over the
  real TCP server, real files and test clock: encoding/TOTP vectors, signup
  generic/Argon2id, cookie flags, CSRF/Origin, security headers/no CORS, Host
  poisoning, verification, reset expiry/single-use, password change, token
  rotation, MFA enrollment/challenge/recovery/reuse/lockout/skew/reauth,
  email change, deletion, devices, audit, session auto-refresh/expiry, shared
  store across instances, concurrent refresh/reset/recovery/revocation races,
  and web form lifecycles.
- **PASS:** `python3 scripts/accounts_signin_smoke.py` — 34 checks against the
  built `hutch-accounts` binary with fresh temporary data/clock and a real
  configured local `tee -a` mail command; proves signup/verification/session
  cookies/refresh grace+replay/MFA TOTP+recovery/reset preserving MFA/reauth
  with MFA/deletion/security headers.
- **PASS:** `cargo clippy -p hutch-accounts --all-targets -- -D warnings` and
  scoped `check_limits` for `accounts/` and the smoke script.
- **BLOCKED:** live external SMTP delivery (no relay configured; local command
  delivery verified), live Stripe checkout (not needed for auth), web
  OAuth/OIDC (no configured IdP), passkeys/WebAuthn (no vetted stack/browser
  flow), multi-host distributed rate limiting (single-host shared-file design;
  proxy rate limiting documented).
- **NOT VERIFIED:** browser automation of the server-rendered pages (HTTP form
  flows are exercised; no browser binary automation run), live proxy TLS
  termination (config validation, cookie flags and HSTS tested).

The existing scripted relay proof
(`clients/desktop/tools/check_relay_subscription.py`) continues to drive the
legacy bearer-token API, Stripe webhook, relay delivery, encrypted sync,
Desktop 19/19b rendering and trial stop; evidence lands in
`clients/desktop/design/evidence/relay-subscription.json`.
