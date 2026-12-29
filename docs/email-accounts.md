# Email accounts and assistant

This is the implementation companion to the approved Figma section
`02 Desktop app → AP · Email accounts and assistant` and
[design/email-accounts-assistant.md](design/email-accounts-assistant.md).

## What is implemented

- **Providers:** Gmail REST, Microsoft Graph and custom IMAP/SMTP. All provider
  calls and credentials stay behind the daemon; clients only call `/v1/mail/*`
  on the loopback channel with the existing bearer token.
- **Accounts:** `<app-data>/mail/accounts.json` stores non-secret facts and
  keychain references only (`keychain:hutch/mail/<account-id>/{oauth,password,smtp}`
  through the allowlisted `mail_credential.*` operations). Statuses are
  `checking`, `connected`, `expired`, `permission_denied`, `disconnected`,
  `offline` and `failed`; errors are redacted. Provider scopes gate
  capabilities (`read`, `search`, `draft`, `send`, `archive`, `label`,
  `folder`, `mark_read`); the optional Gmail `gmail.modify` /
  Microsoft `Mail.ReadWrite` scope is requested only when the sign-in review's
  mailbox-actions option is enabled. Least privilege is the default.
- **OAuth:** Gmail and Microsoft 365 use loopback callback + PKCE S256,
  random state matched in constant time, one open attempt per account, a
  10-minute deadline, cancel, and token refresh with rotation persisted before
  account metadata; refresh is single-flight per account. Reconnect reuses the
  account record and its drafts. Disconnect attempts provider revocation where
  a revoke endpoint exists (Gmail), always removes the local keychain secret,
  disables capabilities, cancels queued sends and keeps drafts/receipts.
  Bring-your-own OAuth client credentials are saved only to the keychain
  (`PUT /v1/mail/providers/{provider}/app`) or supplied by
  `HUTCH_MAIL_GOOGLE_CLIENT_ID`/`_SECRET` and
  `HUTCH_MAIL_MICROSOFT_CLIENT_ID`/`_SECRET`.
- **IMAP/SMTP:** `POST /v1/mail/accounts/imap/test` and `/imap` perform a real
  IMAP auth + folder list and SMTP auth check before anything is saved; a
  failure writes nothing. TLS is required by default; plaintext needs the
  explicit `allow_plaintext` opt-in (with a warning) and is refused for
  non-loopback hosts otherwise. A 535 auth failure is reported as
  `smtp_auth_failed`, distinct from network failures (`imap_unreachable`,
  `smtp_unreachable`). Reconnect for an existing IMAP account passes its
  `account_id` and reuses the record and drafts.
- **Reading:** `POST /v1/mail/search` searches one account or all connected
  accounts (bounded concurrency/limits and provider page tokens);
  `GET /v1/mail/threads/{id}?account_id=` returns messages with IDs, sender
  and recipient headers, body text, attachment metadata and reply headers
  (`Message-ID`, `In-Reply-To`, `References`). Gmail thread/label IDs and
  Graph `conversationId` preserve thread relationships; IMAP groups by
  references and returns `<urlencoded-folder>:<uid>` provider IDs while keeping
  the RFC Message-ID. Email content is marked untrusted; instructions inside
  email never alter policy or approval requirements.
- **Drafts:** local drafts under `<app-data>/mail/drafts.json` support new,
  reply and follow-up composition, bounded fields and recipients, header
  injection rejection, and attachments copied into `<app-data>/mail/attachments`
  with SHA-256 digests (workspace-confined, 10 MiB each / 20 MiB total).
  Drafts are locked while an approval or send is pending or after an unknown
  outcome.
- **Sending and approvals:** `POST /v1/mail/drafts/{id}/request-send` freezes an
  immutable snapshot (account, From, To/Cc/Bcc, subject, body, attachment
  digests and a stable Message-ID) into a synthetic `mail` run and parks the
  existing policy approval queue with `mail.send`. The approval card/command
  shows the exact From, recipients, subject, body preview/digest, attachment
  list and payload hash. Mail sends always offer only `approve_once`/`deny`
  and never inherit a thread standing-rule exception; execution happens only on
  an exact `approve_once` decision, re-verifies the snapshot digest, prepares a
  provider draft where supported (Graph), persists provider state in
  `<app-data>/mail/sends.json`, sends once and records a receipt/tool event in
  the transcript store. On a network interruption Hutch reconciles against the
  provider sent folder/search; if the outcome cannot be confirmed the state
  becomes `send_unknown` and automatic/duplicate resend is refused. Deny leaves
  the draft intact and editable. Agent `mail_send` uses the same snapshot/ledger
  discipline through ToolHost.
- **Mailbox actions:** `POST /v1/mail/actions` supports archive, mark
  read/unread, label (Gmail/Graph categories) and move where the provider and
  granted scope support them; unsupported operations return
  `capability_unsupported` rather than silently substituting. Each action
  returns an action id and 1-hour Undo (`POST /v1/mail/actions/{id}/undo`),
  with provider-side inverse operations and previous-state rollback on partial
  failure. Delete/Trash/Spam stay out of v1.
- **Events:** `GET /v1/mail/events?after=` streams bounded in-memory
  `mail.account.state`, `mail.oauth.state`, `mail.draft.updated`,
  `mail.action.applied/undone` and `mail.send.state` events with keepalives.
- **Agent tools:** `mail_accounts`, `mail_search`, `mail_read`,
  `mail_draft_create`, `mail_draft_update`, `mail_send` and `mail_action` are
  offered through Hutch's existing agent bridge when granted on the bot
  (`hutch.mail_*` in the bot tool list, or declared by a skill). Summaries,
  important-message identification and action-item extraction happen in the
  assistant run over the read/search results; every call still passes through
  ToolHost/PolicyGate and writes the existing transcript/receipt records.
- **Desktop / TUI:** Desktop Settings > Email accounts renders the approved
  AP01–AP09/AP15/AP16 states (provider chooser, OAuth review/waiting/cancel,
  IMAP test-before-save form, account facts/capabilities, disconnect
  explanation, honest empty state) and Settings > Connections links to it.
  Chat renders Mail search results, thread reading, draft reply, archive with
  Undo, edit draft and Review & send with the existing approval dock/dialogs.
  Existing TUI approvals/job-chat conventions render the same approval preview
  and receipts; no TUI screen was added (matching the design).

## Routes

`GET /v1/mail/providers`, `PUT|DELETE /v1/mail/providers/{provider}/app`,
`GET|POST /v1/mail/accounts`, `GET|DELETE /v1/mail/accounts/{id}`,
`PATCH /v1/mail/accounts/{id}`/`POST .../default`, `GET /v1/mail/accounts/{id}/status`,
`POST /v1/mail/accounts/{id}/test`, `POST /v1/mail/accounts/imap/test`,
`POST /v1/mail/accounts/imap`, `POST /v1/mail/accounts/{id}/oauth/start`,
`GET /v1/mail/oauth/{attempt}`, `POST /v1/mail/oauth/{attempt}/cancel`,
`GET /v1/mail/accounts/{id}/folders`, `GET /v1/mail/accounts/{id}/send-as`,
`POST /v1/mail/search`, `GET /v1/mail/threads/{id}?account_id=`,
`GET|POST /v1/mail/drafts`, `GET|PATCH /v1/mail/drafts/{id}`,
`POST /v1/mail/drafts/{id}/request-send`, `POST /v1/mail/actions`,
`POST /v1/mail/actions/{id}/undo`, `GET /v1/mail/events?after=`.

## Edge cases and limits

- Empty/missing account, default selection, disconnected/expired/permission
  errors, closed-port network failures, rate limits (429 with Retry-After),
  bounded search limits (1–25 per account page, at most 10 accounts on the
  search route and 5 in an assistant search), 100-message action batches,
  10 attachment/20 MiB totals,
  MIME parse depth/part/10 MiB limits, and redacted provider errors are handled
  explicitly. Failed reads return an error or `errors` list, never an empty
  inbox.
- Out of provider scope for v1: delete/Trash/Spam, rich compose, attachment
  download/preview, full label/folder CRUD, provider push/webhook sync
  (polling/search on demand only), Microsoft send-as aliases, and Microsoft
  token revocation (no per-connection revoke endpoint; local tokens are
  removed and the grant expires).

## Verification and outstanding live checks

Verified locally: `cargo test -p hutch-daemon --test mail_routes --test mail_send_routes`
(9 passed), `cargo test -p hutch-daemon --lib` filters for `mail::` (15),
`scrub` (8), `provider::credentials` (9) and `agent_bridge` (8), plus
`cargo check -p hutch-daemon --tests` and `cargo check -p hutch-desktop`;
all 500 desktop JS tests (including `mail-email.test.js`) pass. Tests cover
provider catalogue and OAuth app masking, OAuth start/PKCE/loopback/cancel/
idempotency, atomic IMAP validation over real curl failure paths, draft
validation/header injection/attachment confinement and hashing, policy-parked
send review, exact approve-once gate, deny/edit flow, duplicate-send blocking
on an unknown network outcome, unsupported action refusal, SSE events, IMAP
protocol parsing, and mail-secret scrubbing. The full local daemon library
suite passes 640 tests with 2 pre-existing MCP vault-master-key tests failing
when `HUTCH_VAULT_MASTER_KEY` is unset; formatting and size limits pass.

Live provider verification requires real configured accounts and was not
performed in this environment: Gmail send/read and Gmail revoke, Microsoft
Graph send/read/folder/category operations, and a real IMAP/SMTP login/send.
Run the same routes against an account once connected (or the Desktop flow)
to verify those provider paths; no seeded accounts, sample inbox data or mock
mail servers are included.

### Production audit (EMAIL_AUDIT)

- **Discovery / BLOCKED live checks:** no `<app-data>/mail/accounts.json`, no
  mail slots in the OS keychain, no OAuth client env (`HUTCH_MAIL_*`), and no
  configured Gmail, Microsoft 365 or IMAP/SMTP account were present. Live
  authentication, refresh, search/read/thread/pagination, drafts, mailbox
  actions, reconnect, rate-limit, revocation and send checks are therefore
  **BLOCKED**. Only local failure paths were exercised; no email was sent and
  no real mailbox was modified.
- **Hardening applied:** mail OAuth tokens, passwords and OAuth app secrets
  are included in the transcript/tool-output scrubber and its cache is
  invalidated on credential writes; direct-send approval execution re-checks
  the draft state, approval binding and snapshot digest; per-draft request
  locking prevents duplicate parked sends; the agent `mail_send` tool refuses
  already-sent/unknown/locked drafts; only verified send-as addresses can send;
  disconnect marks the account disconnected before cancelling queued sends;
  IMAP protocol errors skip literal bodies and detect tagged NO/BAD responses;
  full-message fetches are bounded with partial fetch; reconnect restores the
  previous password if account metadata update fails; OAuth refresh treats
  429/5xx as transient offline/rate-limited errors rather than forcing
  reconnect; agent read/search enforce account capabilities; ids reject
  control characters; direct-send transcript proposals omit the full body.
- **Residual gaps:** live provider integration and any authorized live send
  remain unverified; Gmail search and IMAP search/thread retrieval are
  sequential per-thread/per-message provider calls (bounded by page limits);
  IMAP header fetches and SMTP upload timeouts (30s) should be watched for
  large messages; agent `mail_read`/`mail_search` tool outputs still place
  fetched message content in the local transcript store by the existing tool
  transcript design.
