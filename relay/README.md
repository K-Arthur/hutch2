# hutch-relay: push-only relay forwarder (S4.1 v1)

A small standalone forwarder that wakes a phone when work waits. It is
push-only: direct connections (LAN, Tailscale, tunnel) carry the data path.
The forwarder never carries approval content, run content or anything else
readable.

## Stateless by construction

- No database, no files, no subscription store. At registration the forwarder
  seals the routing claims (`provider`, `app`, `environment`,
  `subscription_id`, `device_token`, `issued_at`) into the endpoint URL with
  XChaCha20-Poly1305 under a relay-only seal key. Only the forwarder can open
  it; each push carries its own routing.
- The endpoint token is `v1.<key_id>.<base64url(nonce||ciphertext)>`; the key id
  is bound into the AEAD associated data. Unknown key ids fail closed.
- The daemon encrypts the payload to the device P-256 public key using the Web
  Push construction (RFC 8291, `aes128gcm`, one record) and pads the plaintext
  to one of the fixed body sizes `512`, `1024`, `2048` so ciphertext length
  does not reveal the event kind. The forwarder only forwards opaque
  ciphertext.
- Inside the encryption is the S3.6 content-free shape only: counts, times and
  HMAC-keyed ids. No titles, previews, names, summaries, prompts, commands or
  raw ids. The collapse topic is an HMAC-SHA-256 of the dedup key under the
  per-subscription auth secret (truncated to 128 bits, base64url, 22 chars).
- Provider credentials (FCM service account, APNs key) live only on the
  forwarder, never on the daemon.

## Routes

| Method and path | Purpose |
| --- | --- |
| `GET /healthz` | Liveness; always `200 ok` |
| `GET /readyz` | Readiness; `200 ready` when a provider and seal key are configured, else `503` |
| `GET /metrics` | Aggregate-only counters, no labels, ids, tokens or paths |
| `POST /v1/register` | Mint a sealed endpoint for one subscription; requires `Authorization: Bearer <registration_token>` when configured |
| `POST /v1/push/{sealed}` | Forward opaque ciphertext: `Content-Encoding: aes128gcm`, `TTL`, optional `Topic`, `Urgency`; returns `201`, `410` for a dead device token, `404` for an invalid endpoint, `429` for the per-endpoint rate limit, `502` for a provider failure |

The forwarder writes no access log and no request-path log. Errors are status
codes only; provider response bodies, tokens and endpoint URLs are never
echoed. Rate-limit buckets are in-memory, bounded and keyed by a hash of the
sealed token.

## Configuration and seal-key rotation

`hutch-relay serve --config PATH` (or `HUTCH_RELAY_CONFIG`) reads a JSON file
holding only configuration and keys:

```json
{
  "listen": "127.0.0.1:8788",
  "public_base_url": "https://relay.example",
  "registration_token": "shared-with-daemon",
  "seal_keys": [{"id": "k1", "key": "<base64url 32 bytes>"}],
  "active_seal_key": "k1",
  "rate_limit_per_minute": 60,
  "fcm": {
    "project_id": "hutch-test",
    "app": "com.hutch.pushproof",
    "environment": "prod",
    "service_account_ref": "env:HUTCH_FCM_SERVICE_ACCOUNT"
  },
  "apns": {
    "app": "com.hutch.pushproof",
    "environment": "prod",
    "team_id": "TEAMID",
    "key_id": "KEYID",
    "private_key_ref": "file:/run/secrets/apns-key.p8"
  }
}
```

Provider credential values may be inline or `env:NAME` / `file:PATH`
references. `fcm.base_url`, `fcm.token_uri` and `apns.base_url` can be pointed
at scripted fake endpoints for tests.

Seal-key rotation follows the multi-key-id procedure:

1. Add the new key under a new id to `seal_keys` while the old id stays.
2. Flip `active_seal_key` to the new id and restart. New registrations mint
   under the new id; old endpoints still open under the old id.
3. Devices re-register on their next info check and receive new endpoints.
4. Retire the old key after the fixed window by removing it from `seal_keys`.

Key ids are unique and checked at startup, and the id is part of the AAD, so
the bytes behind an existing key id never change.

## Delivery shapes

- **FCM (HTTP v1):** data-only high-priority message with `kind: hutch_relay`,
  `encoding: aes128gcm`, base64url `body`, optional `topic`; `android.ttl` and
  `android.collapse_key` from the request. OAuth2 token fetches are
  single-flighted. `404`/`410` maps to `410`.
- **APNs (token auth):** ES256 provider token signed with the P-256 key;
  `apns-topic`, `apns-push-type: alert`, `apns-priority: 10`,
  `apns-expiration`, `apns-collapse-id`. The envelope carries the fixed generic
  alert (`Hutch` / `New notification`) with `mutable-content: 1`; the opaque
  ciphertext sits under `hutch.body`. Real content appears only if on-device
  decryption succeeds. `410` and dead-token `400` reasons map to `410`.

## Tests

```sh
cargo test -p hutch-push-crypto -p hutch-relay
cargo test -p hutch-daemon --test push_proof relay::
cargo test -p hutch-daemon --lib push::tests::relay
```

The relay suite runs scripted fake FCM and APNs endpoints on loopback, covers
seal rotation, statelessness (no files created), single-flighted token fetch,
per-endpoint rate limits, gone answers and the APNs generic fallback. Live
A36/FCM proof is recorded in `S4.1-STATE-BACK.md`; live APNs proof is owed when
a Mac and Apple credentials exist.
