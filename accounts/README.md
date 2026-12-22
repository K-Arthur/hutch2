# hutch-accounts: web accounts, entitlement and encrypted sync (S4.2)

A standalone service for the web side of Relay + Sync. It stores accounts,
Stripe identifiers and entitlement state, serves the checkout page, receives
signed Stripe webhooks, and holds only opaque ciphertext for encrypted sync.
Card data never touches this service; checkout is Stripe-hosted in test mode
and live keys are refused at startup.

## Routes

| Method and path | Purpose |
| --- | --- |
| `GET /checkout` (and `/`) | One-screen pricing page with the lapse sentence, $9/month and $90/year, trial, student, founder, supporter and referral terms |
| `GET /plans` | The plan catalog and ruled terms as JSON |
| `POST /v1/accounts` | Create an account (`email` -> account id, bearer token, referral code) |
| `POST /web/signup` | Web form account creation -> account page |
| `GET /account` | Account page showing entitlement and plan forms |
| `POST /web/checkout`, `POST /v1/accounts/{id}/checkout` | Create a Stripe test-mode hosted Checkout Session |
| `POST /web/trial`, `POST /v1/accounts/{id}/trial` | Start the 30-day trial with no card (idempotent) |
| `POST /v1/accounts/{id}/student/reverify` | Record annual student re-verification for another 365 days |
| `GET /v1/accounts/{id}/entitlement` | Entitlement state for the desktop/daemon |
| `POST /v1/accounts/{id}/devices` | Count a paired desktop or phone against household limits (3 / 5) |
| `DELETE /v1/accounts/{id}/devices/{device_id}` | Remove a device from the household count |
| `GET /v1/accounts/{id}/referral` | Referral code and earned months this year |
| `POST /v1/accounts/{id}/referrals/redeem` | Redeem a referral code (give a month, get a month, cap 6/year) |
| `POST /v1/stripe/webhook` | Signature-verified, idempotent entitlement transitions |
| `POST /v1/sync/{id}`, `GET /v1/sync/{id}` | Store/read opaque encrypted sync ciphertext while Relay + Sync is active |

## Run

```sh
cargo run -p hutch-accounts -- serve --config accounts-config.json
```

Config fields: `listen` (loopback), `data_file`, optional `stripe_api_base`,
`stripe_secret` (must begin `sk_test_` or `rk_test_`), `stripe_webhook_secret`,
and optional `clock_file` (test-only unix-second clock).

## Tests and end-to-end proof

```sh
cargo test -p hutch-accounts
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
