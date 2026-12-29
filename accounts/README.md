# hutch-accounts: web accounts, secure sign-in, entitlement and encrypted sync (S4.2)

A standalone service for the web side of Relay + Sync. It stores accounts,
Argon2id password hashes, server-side sessions, Stripe identifiers and
entitlement state, serves the checkout and sign-in pages, receives signed
Stripe webhooks, and holds only opaque ciphertext for encrypted sync. Card data
never touches this service; checkout is Stripe-hosted in test mode and live
keys are refused at startup.

## Routes

| Method and path | Purpose |
| --- | --- |
| `GET /checkout` (and `/`) | One-screen pricing page with the lapse sentence, $9/month and $90/year, trial, student, founder, supporter and referral terms, plus the email + password sign-up form |
| `GET /plans` | The plan catalog and ruled terms as JSON |
| `GET /signup`, `POST /web/signup` | Create an account with email + password (Argon2id), set session cookies, redirect `/account`; when verification is required, send a link and wait for verification |
| `GET /signin`, `POST /web/signin` | Password sign-in with session cookies (generic failures, throttled) |
| `POST /web/signout` | CSRF-protected sign-out of the current session |
| `GET /account` | Session-based account page: entitlement, CSRF-protected plan and trial forms, sign-out; no bearer token in HTML or URLs |
| `POST /web/checkout`, `POST /web/trial` | Session + CSRF checkout/trial forms (303 to Stripe hosted checkout or back to `/account`) |
| `GET /forgot`, `POST /web/forgot` | Password-reset request (generic response; requires a configured mail transport) |
| `GET /reset`, `POST /web/reset` | One-time, time-limited password reset form (`Referrer-Policy: no-referrer`) |
| `GET /verify` | Consume a one-time email verification token |
| `POST /v1/accounts` | Legacy API: create an account (`email` -> account id, bearer token, referral code); no password, kept for daemon/desktop linking |
| `POST /v1/auth/signup`, `POST /v1/auth/signin` | JSON sign-up/sign-in; access/refresh cookies are set, JSON returns account/session metadata and the CSRF token only |
| `POST /v1/auth/refresh` | Rotate access and refresh cookies (refresh cookie + CSRF + Origin check); replay of a rotated refresh token revokes the session |
| `POST /v1/auth/signout` | Revoke the current session and clear cookies (CSRF) |
| `POST /v1/auth/logout-all` | Revoke every session for the account (CSRF + recent reauthentication) |
| `POST /v1/auth/reauth` | Confirm the password again; unlocks sensitive operations for 5 minutes |
| `GET /v1/auth/sessions`, `DELETE /v1/auth/sessions/{id}` | List own sessions with metadata; revoke one (own current session directly, others after reauth) |
| `POST /v1/auth/password/change` | Change the password (current password required); revokes all sessions |
| `POST /v1/auth/password/reset/request`, `POST /v1/auth/password/reset/confirm` | Request/confirm a single-use reset token via the configured mail command |
| `POST /v1/auth/email/verify/request`, `POST /v1/auth/email/verify` | Resend verification (session + CSRF) or consume a verification token |
| `POST /v1/auth/account-token/rotate` | Replace the legacy `hat_...` bearer token once, after CSRF + recent reauth |
| `GET /v1/auth/audit` | Account-scoped authentication audit events (no secrets or tokens) |
| `POST /v1/accounts/{id}/checkout`, `/trial`, `/student/reverify` | Legacy bearer-token JSON entitlement operations |
| `GET /v1/accounts/{id}/entitlement` | Entitlement state for the desktop/daemon |
| `POST /v1/accounts/{id}/devices`, `DELETE /v1/accounts/{id}/devices/{device_id}` | Count a paired desktop or phone against household limits (3 / 5) |
| `GET /v1/accounts/{id}/referral`, `POST /v1/accounts/{id}/referrals/redeem` | Referral code, earned months and redemption |
| `POST /v1/stripe/webhook` | Signature-verified, idempotent entitlement transitions |
| `POST /v1/sync/{id}`, `GET /v1/sync/{id}` | Store/read opaque encrypted sync ciphertext while Relay + Sync is active |

## Security model

- **Passwords:** Argon2id (19 MiB memory, 2 iterations, 1 lane, 32-byte output)
  with random 16-byte salts, encoded as PHC strings. Passwords must be 12-256
  bytes. Sign-in runs a dummy Argon2id verification for unknown emails so
  timing does not distinguish registered addresses, and returns one generic
  error for bad credentials.
- **Throttling:** failed attempts are tracked per normalized email hash
  (registered and unknown alike) with progressive lockouts (30 s after 5, 5 min
  after 8, 15 min after 11, 1 h after 15) persisted in the accounts store and
  bounded in size.
- **Sessions:** 256-bit random tokens; only SHA-256 hashes are stored. Access
  tokens live 15 minutes, refresh tokens rotate on every refresh (14-day window,
  30-day absolute cap) and a replayed old refresh token revokes the whole
  session. Sessions are server-side records bound to the account id; logging
  out, password change/reset and `logout-all` remove them.
- **Cookies:** access cookie `hutch_session` (`HttpOnly`, `SameSite=Lax`,
  `Path=/`), refresh cookie `hutch_refresh` (`HttpOnly`, `SameSite=Strict`,
  `Path=/v1/auth`), both `Secure` when `secure_cookies` is enabled (required
  for an https `public_origin`). Tokens never appear in URLs, HTML or hidden
  fields; the old `account_id`/`token` query/form flow is gone.
- **CSRF and origins:** cookie-authenticated mutations require the session CSRF
  token in `X-CSRF-Token` or the `csrf_token` form field, and a matching
  `Origin`/`Referer` when the browser sends one (against `public_origin`, or
  the request `Host` in local development). Bearer-token API calls are not
  cookie-ambient and stay CSRF-free.
- **Reauthentication:** session revocation, logout-all, password change and
  legacy token rotation require a password confirmation recorded on the
  session within 5 minutes (`reauth_required` otherwise).
- **Email verification and reset:** 32-byte random tokens stored only hashed,
  single-use, atomic consumption, 1-hour reset TTL, 24-hour verification TTL.
  Request responses are generic. Delivery runs the configured `mail_command`
  argv (message on stdin, e.g. `["/usr/sbin/sendmail", "-t"]`); if no command is
  configured the endpoint returns `503 mail_unavailable` rather than pretending
  to send.
- **Deployment config:** `public_origin` (https, or http loopback only),
  `secure_cookies`, `require_email_verification`, `mail_command`,
  `trusted_proxy`. Startup refuses an http non-loopback origin, an https origin
  without `secure_cookies`, and `trusted_proxy` without `public_origin`.
  Forwarded headers are never trusted for identity; the service still binds
  loopback only.
- **Audit:** authentication events (sign-in success/denial, refresh rotation
  and reuse, session revocation, password/reset, reauth, email verification,
  token rotation) are persisted in the accounts store without passwords, tokens
  or request bodies.

## Run

```sh
cargo run -p hutch-accounts -- serve --config accounts-config.json
```

Config fields: `listen` (loopback), `data_file`, optional `stripe_api_base`,
`stripe_secret` (must begin `sk_test_` or `rk_test_`), `stripe_webhook_secret`,
optional `clock_file` (test-only unix-second clock), optional `public_origin`,
`secure_cookies`, `require_email_verification`, `mail_command` (argv array) and
`trusted_proxy`.

## Tests and real-environment proof

```sh
cargo test -p hutch-accounts
python3 scripts/vault_signin_smoke.py
python3 clients/desktop/tools/check_relay_subscription.py
```

The scripted proof drives the real accounts service, real relay forwarder
(against a scripted FCM endpoint), real daemon channel and real desktop shell:
purchase via signed webhook, relay delivery, encrypted sync between two
computers with planted-secret exclusion, refund locking registration and
delivery, Desktop 19/19b rendering, local features/transcript/memory use while
lapsed, student annual re-verification lapse/re-verify under the test clock,
and the day-30 trial stop with no card and no charge attempt. Evidence lands in
`clients/desktop/design/evidence/relay-subscription.json`.
