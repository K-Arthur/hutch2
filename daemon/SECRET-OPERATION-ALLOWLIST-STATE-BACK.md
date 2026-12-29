# Secret operation allowlist state-back

Item 9 (Kevin, December 18, 2026), adopted from the Arden research
(recommendation 5, smaller piece). This is the brief's state-back for the daemon
secret-operation allowlist.

## Base and freshness

- Branch `agent/secret-operation-allowlist`, cut fresh from `origin/main` at
  `4faf9ede3724b490c4280df02ce493efaf37d4ce` (PR #79, contract amendments
  v1.4). Verified with `git merge-base --is-ancestor 4faf9ede3724 origin/main`
  before starting; local HEAD matched `origin/main` at start.
- Worktree `.worktrees/secret-allowlist` was used because the shared checkout
  carried unrelated uncommitted work. Write set is `daemon/` only. No
  dependencies added or changed; no store location, stored shape, or S3.3
  mobile storage design changed.

## Current seam inventory (before this change)

Every daemon path to secret material was checked. Code evidence is the symbol
and file in the tree after this change; the old seam was
`daemon/src/provider/credentials.rs` (`CredentialStore::resolve/store/remove`
and `keychain_present`), plus one direct `secret-tool` bypass in
`daemon/src/channels/config.rs::clear_credential`.

| Secret material | Current daemon access path (code evidence) | Operations the inventory needs |
| --- | --- | --- |
| Hosted provider keys and per-bot provisioning keys | `setup/catalog.rs::key_ref_for` names `keychain:<service>/<provider>`; `setup/provider.rs::connect_hosted` reads previous, stores new, removes or restores on failure; `provider/fetch.rs::fetch_provider` -> `provider/metadata/mod.rs::resolve_secret`; `provider/execute/mod.rs::secret_for` reads the bot key ref from `provider.bot_key`; `provider/provision.rs::provision_bot_key` reads the management key and stores the per-bot key; `websearch/mod.rs::execute` -> `resolve_secret`; `setup/state.rs::provider_view` checks presence | `provider_key.resolve`, `provider_key.store`, `provider_key.remove`, `provider_key.present` |
| Plan keys (OpenCode Go, Command Code) | `subscription/plan_key.rs::credential_ref` builds the provider slot; `status` reads, `keep` stores, `disconnect` removes, `stored_key` reads; `channel/subscription.rs::connect_key` also calls `setup/provider.rs::connect_hosted` for the plan profile | `plan_key.resolve`, `plan_key.store`, `plan_key.remove` |
| ChatGPT sign-in tokens | `subscription/store.rs::load_tokens/save_tokens/clear_tokens` read, store and remove the single `keychain:<service>/chatgpt` slot; used by `subscription/signin.rs`, `account.rs` and `channel/subscription.rs` | `chatgpt_tokens.resolve`, `chatgpt_tokens.store`, `chatgpt_tokens.remove` |
| FCM service-account credential | `push/mod.rs::default_credential_reference` (or configured `push_credential_reference`) supplies a keychain or `env:` reference; `push/fcm.rs::FcmClient::account` resolves it; no daemon write/delete path exists | `fcm_credential.resolve` |
| Paired channel credentials (Telegram bot token, email IMAP/SMTP passwords) | `channels/config.rs::resolve_credential` called from `channels/mod.rs::spawn` for telegram token, email password and optional SMTP password; `cli/channel.rs::remove` calls `channels/config.rs::clear_credential` | `channel_credential.resolve`, `channel_credential.remove` |

### Pairing material specifically

- Phone pairing sessions (`push/pairing.rs::PairingSessions`) keep a random
  session id, a 10-character code stored only as SHA-256, a TTL and an attempt
  count in memory. They never read or write the OS keychain or `CredentialStore`.
- The paired device registry (`push/registry.rs`, `push/registry_file.rs`)
  keeps push tokens, public keys, device names and pairing timestamps in the
  0600 app-data file `<app-data>/push/devices.json`. The phone's private key
  never exists on the daemon side; `push/signing.rs::verify_signature` reads
  only the public key from that live registry.
- The loopback channel bearer token (`channel/token.rs::resolve`) comes from an
  explicit CLI value, `HUTCH_CHANNEL_TOKEN`, or the 0600 file
  `<app-data>/state/channel-token`. It is not a keychain reference today.
- The Firebase key is handed to the `openssl` CLI through a 0600 temporary file
  removed by a drop guard (`push/signer.rs::TempKey`); it never enters app data
  or logs.

None of these pairing/local paths asks the credential store for a secret, so no
new operation was added for them, and their storage is unchanged per the brief's
"what is stored, where it is stored" boundary. If "pairing material" meant the
credentials for paired Telegram/email channel surfaces, they are covered by the
`channel_credential.*` operations in the table above.

- **Mail accounts (EMAIL_ACCOUNTS):** `mail_credential.resolve`, `mail_credential.store`, `mail_credential.remove` and `mail_credential.present` serve `keychain:hutch/mail/<account-id>/{oauth,password,smtp}` and `keychain:hutch/mail/_app-{provider}/app` references only (no env references). Account files hold reference names only; token bundles and passwords never enter config, API responses, logs or transcripts.

## Final allowlist and mechanism

The allowlist is exactly 13 named operations in
`daemon/src/provider/credentials/allowlist.rs::OPERATIONS`
(`allowlist_operations()` exposes the names). A `SecretRequest` can only be
built through `SecretRequest::new`, which:

1. refuses any operation name not in `OPERATIONS` ("is not on the allowlist");
2. fixes the action (`Resolve`, `Store`, `Remove`, `Present`) to the listed
   operation and refuses a missing/empty secret on `Store` or a secret supplied
   to any read/delete/check;
3. parses and validates the reference against that operation's slot family:
   - provider keys: `env:<NAME>` or `keychain:<service>/<provider>[/<bot>]`
     under Hutch's configured service (or the default `hutch`), with provider
     and slot segments restricted to `[A-Za-z0-9._-]` and reserved non-provider
     slots `chatgpt`, `telegram`, `email` and `fcm` refused;
   - plan keys: `keychain:<service>/opencode-go` or `/commandcode` only (no
     environment, no bot segment);
   - ChatGPT tokens: `keychain:<service>/chatgpt` only (no environment, no slot);
   - FCM credential: `env:<NAME>` or `keychain:<service>/fcm` only;
   - channel credentials: `env:<NAME>` or
     `keychain:<service>/{telegram,email}[/<slot>]` only.
4. rewrites the reference to the validated canonical slot. The `SecretRequest`
   fields are private and `Debug` redacts the secret.

`CredentialStore` (`daemon/src/provider/credentials.rs`) has no raw
resolve/store/remove-by-reference method any more: `execute(SecretRequest)` is
the only backend entry point, and the 13 named default methods (`provider_key_*`,
`plan_key_*`, `chatgpt_tokens_*`, `fcm_credential_resolve`,
`channel_credential_*`) all construct the validated request first. `invoke` is
the explicit string-named door for tests/audit and refuses an unlisted name
before `execute` runs.

`SystemCredentials::execute` -> `provider/credentials/backend.rs::execute` is
the only code that runs `secret-tool` (lookup/store/clear/presence) or reads
`env:` values. `channels/config.rs` no longer spawns `secret-tool` directly
(its old clear bypass is gone), and `setup/state.rs` presence checks go through
`provider_key.present`.

## Edge cases and failure paths

- Empty, null, malformed, non-`env:`/`keychain:` references, empty segments,
  extra path segments, malformed environment names, control/unicode/`..` in
  segments: refused in `SecretRequest::new` before the backend runs.
- Cross-family references (`provider_key.resolve` on `keychain:hutch/chatgpt`,
  `plan_key.resolve` on `keychain:hutch/anthropic`, `fcm_credential.resolve` on
  `keychain:hutch/openrouter`, channel op on another provider): refused.
- Wrong service (`keychain:login/keyring`): refused; only Hutch's configured
  service and the default `hutch` are accepted.
- Store with no secret or an empty secret: refused; read/remove/present with a
  secret attached: refused.
- Store/remove on an `env:` reference: the broker validates the operation and
  the backend refuses the write/delete with the existing environment-credential
  message (the channel remove helper keeps its historical no-op for `env:`).
- Keychain failures (missing entry, empty or non-UTF-8 value, `secret-tool`
  spawn/exit failure) return errors without echoing secret material; the backend
  never logs the value, and request `Debug` prints `<redacted>`.
- Provider presence check and key restore are idempotent: remove returns
  whether the slot existed; restore uses store or remove based on whether a
  previous value existed.
- Environment keychain service override: `HUTCH_KEYCHAIN_SERVICE` changes the
  accepted configured service through `setup/catalog.rs::keychain_service`;
  provider provisioning now writes under that same configured service.

## Tests named

- `daemon/tests/secret_allowlist.rs` (new):
  - `allowlist_is_the_named_inventory_only`
  - `unlisted_operations_are_refused_before_the_backend_runs`
  - `provider_operations_still_work`
  - `plan_operations_still_work`
  - `subscription_and_fcm_operations_still_work`
  - `channel_operations_still_work`
  - `references_outside_the_operation_family_are_refused`
  - `debug_output_never_prints_a_secret`
- `daemon/src/provider/credentials.rs` unit tests:
  `allowlist_is_the_named_inventory_only`,
  `unknown_operations_and_bad_references_are_refused`,
  `keychain_present_reads_env_without_touching_the_keychain`.
- `daemon/src/channels/tests.rs`:
  `channel_credentials_use_only_the_allowlisted_operations`.
- Existing real caller suites still pass unchanged in intent and now exercise the
  allowlisted operations: `provider_keys`, `provider_cost`, `provider_router`,
  `push_proof` (FCM credential + pairing), `subscription` (plan keys and
  ChatGPT tokens), `setup_routes`, and the daemon library unit tests.

## Gate

`./scripts/check.sh` ran in full on this working tree (based on `4faf9ed`) and
ended with `ALL CHECKS PASSED` (format, clippy `-D warnings`, typecheck, tests,
size limits: `OK 1159 files checked`, dependency manifest: `OK 7 third-party
dependencies declared`, performance harness ok).

One pre-existing race in the coding-lane trace was exposed by the full gate on
this checkout: `coding_lane::gate::failing_check_is_fed_back_fixed_within_the_bound_and_self_review_is_recorded`
read the store after `run.ended` while gate follow-up trace entries were still
draining, because `emit_run_ended` emitted the terminal record before later
queued ACP trace lines. `supervisor/coding/trace/map.rs::emit_run_ended` now
emits all remaining queued trace entries first and the `run.ended` record last;
the test passed three consecutive retries and the full gate passed. This is
inside the `daemon/` write set and does not change the allowlist design; it is
called out here as the one surprise the gate surfaced.
