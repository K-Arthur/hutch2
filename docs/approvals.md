# Approvals and human-in-the-loop decisions

This page documents Hutch's approval lifecycle, the Adapter fix that makes
ZeroClaw tool requests create real pending approvals, Telegram one-time
approval buttons, the desktop approval experience, and the security,
operations and testing contracts. The approved desktop screens are the Figma
AN section in `Hutch — Design Foundation` (`lqUxHTLyVIWyqEMw2Fwo1G`, node
`1127:66504`): inbox (`1129:67932`), file-write detail (`1130:68354`),
permission dialog (`1130:68631`, dialog `1130:68699`), destructive detail
(`1130:68949`), settled outcomes (`1130:69230`), states (`1130:69890`) and
tablet `AN01` (`1130:75644`), with the shared components in `Approvals /
components` (`1127:66509`).

## 1. Pipeline and lifecycle

1. **Tool request.** ZeroClaw's ACP channel sends
   `session/request_permission` with a `toolCall` (`toolCallId`, `rawInput`,
   optional `title`/`content`; pinned v0.9.0 does not send a tool name, and its
   `file_write`/`file_edit` raw input carries structured arguments without a
   `tool` key).
2. **Tool identity adapter.** `daemon/src/policy/bridge/permission.rs` and
   `permission_identity.rs` resolve identity explicitly from
   `rawInput.tool`, `toolCall.name`, or `_meta.zeroclaw.toolName`; conflicting
   or malformed identities fail closed. The two known ZeroClaw edit/write
   shapes are recognised only from unambiguous fields (`path` + `newText`
   without `oldText` = `file_write`; `path` + `oldText` + `newText` =
   `file_edit`). `file_write`/`file_edit` are classified as the `write` class
   with a structured path target. A missing tool identity or missing path is
   never guessed: the supervisor records a bounded
   `permission request refused` event (without raw arguments) and returns an
   ACP error so ZeroClaw fails closed.
3. **Policy.** `PolicyGate::evaluate` consults the C2 policy snapshot. An
   immediate allow/deny answers ACP directly. A park writes
   `policy.decision` and `approval.requested` to the append-only transcript
   store and returns a pending `Approval` with an expiry from
   `park_ttl_seconds` (30–3600 seconds).
4. **Wait and resume.** The supervisor's permission handler blocks on
   `PolicyGate::wait_for`. Only an `approved` decision returns the ACP
   `allow_once` option; `denied`, `expired`, `withdrawn`, daemon shutdown, a
   run end, or a malformed/unavailable request returns `reject_once`. The
   protected action never executes before a decision, and executes exactly
   once after approval (one `tool.executed` receipt carrying the approval id).
5. **Decision.** Decisions arrive through the C1 route
   `POST /v1/approvals/{id}/decision` (desktop/client, signed phone, standing
   rule validation) or the Telegram inline callback adapter. `PolicyGate`
   serialises decision transitions with a mutex, reconciles expiries/run ends
   first, and the queue transition lock guarantees first-decision-wins.
   `decide_with_rule` accepts `approve_once`, `approve_class` (desktop/phone
   only) or `deny`; a standing rule is rejected for any one-time decision,
   proposals and proof approvals. `approve_class` creates the scoped rule and
   marks the approval approved while holding the decision lock, so two
   concurrent `approve_class` requests cannot create two rules. If the queue
   transition loses a race with expiry or run cancellation, the just-created
   rule is revoked as compensation. A process crash between the rule append
   and the approval decision (or a failed compensating revoke) can still leave
   an active rule with no approved decision; that narrow window is not
   transactional across the two transcript records. Barred classes (`pay`,
   `sign`, `delete`) and new sends remain refused by the existing rule checks.
6. **Settlement.** `approval.decided`, `approval.expired` or
   `approval.withdrawn` is appended once; the projection reflects the state
   everywhere. A decision on an expired/withdrawn/already-decided approval is
   refused with `409` and changes nothing. `Approval::to_json` exposes
   `decided_by` (`client`, `phone`, `telegram`), decision, standing rule id and
   reasons.

### Restart and disconnection

- Pending approvals are in the transcript store with their expiry. On daemon
  restart the policy gate reconciles them: a run that ended or is missing
  becomes `withdrawn`; a past expiry becomes `expired`; nothing is released.
- Telegram prompt markers are also in the store. A restarted worker does not
  resend a prompt for an approval that already has one; it edits any prompt
  whose approval settled while the worker was down to remove the inline
  keyboard and show the outcome. A crash between `sendMessage` and writing the
  prompt marker can send one duplicate prompt after restart; its buttons then
  answer "no longer available" without executing twice.
- Prompt/edit failure backoff state is pruned to current pending approvals and
  un-updated prompts; the worker still scans the transcript store on its
  bounded reconcile tick to find prompt markers, so this is not a claim of
  constant memory over the store history.

## 2. Telegram configuration and setup

Configuration lives at `<app-data>/channels/config.json` (schema version 2;
version 1 files still load). Secrets never live in this file: the bot token is
resolved by reference from the OS keychain (Linux `secret-tool`) or the
permissioned secret file (`HUTCH_CREDENTIAL_STORE=file`), or from an allowlisted
`env:NAME` reference.

```json
{
  "version": 2,
  "telegram": {
    "enabled": true,
    "api_base_url": "https://api.telegram.org",
    "credential_ref": "keychain:hutch/telegram/bot-token",
    "paired_user_id": "123456789",
    "chat_id": "123456789",
    "approval_alerts": true,
    "poll_timeout_secs": 1
  }
}
```

- `paired_user_id` (required, numeric) is the only Telegram account allowed to
  start jobs or press approval buttons.
- `chat_id` (numeric, required to authorize the channel; legacy v1 files that
  omit it still parse but fail closed and refuse messages/callbacks until a
  private chat id is captured) is the authorized **private** chat id captured
  from `message.chat.id` with `chat.type == "private"`. Group chats and any
  other chat id are refused for jobs and callbacks.
- `approval_alerts` (boolean, default true when `chat_id` is set) enables
  one-time inline prompts. Without it the channel keeps the old "decide on
  desktop or phone" notice and never offers approval buttons.
- `poll_timeout_secs` controls long-poll time; use `0` in local protocol tests.

Desktop setup: Settings → Telegram and email → Connect Telegram opens the
guided guide. Steps: open `@BotFather`, `/newbot`, paste the token (stored in
the OS keychain), send a private hello to the bot, press **Find me** (captures
the paired user id and authorized private chat id), then finish. CLI
equivalents:

```sh
hutch-daemon channel add telegram --paired-user-id 123456789 --chat-id 123456789 --approval-alerts true
hutch-daemon channel pair telegram 123456789 123456789
hutch-daemon channel status --json
```

Restart Hutch after changing channel config. The daemon and desktop never print
the bot token; API errors and logs pass through `TelegramApi::redact`.

### Callback protocol and security

- Each pending tool approval (non-private, non-proposal, non-proof) gets one
  message to the authorized private chat with an inline keyboard:
  **Approve once** / **Deny**. Callback data is
  `approval:<32-hex-random-token>:approve|deny`, never a raw approval id or
  argument. The token maps to the approval, chat id and message id in a
  persisted `approval prompt sent` marker.
- A callback is accepted only when all hold: `from.id` equals
  `paired_user_id`; `message.chat.id` equals the configured `chat_id`;
  `message.chat.type == "private"`; the token exists; the message id matches
  the exact prompt sent; the action is in the offered actions (`approve`,
  `deny`). Anything else is refused, answered without leaking request details,
  and recorded as an `approval callback refused` channel marker (no token or
  argument in the record).
- An accepted tap maps to `approve_once` or `deny` and goes through the same
  `PolicyGate::decide_with_rule` path with `decided_by: "telegram"`. Telegram
  v1 never offers `approve_class` or any persistent grant; lasting permissions
  stay on desktop/phone where scope, expiry (7 days default) and 100-use limit
  are confirmed in the Figma scope dialog.
- Duplicate or stale taps (already decided, expired, withdrawn, or a callback
  after restart) answer with the current state ("Already approved", "Expired.
  Nothing ran.", "Withdrawn. Nothing ran.") and never execute again.
- Every accepted or stale tap edits the prompt with `editMessageText` to show
  the outcome (numeric `message_id`) and removes the inline keyboard; prompt
  sends and stale-prompt edits retry with bounded exponential backoff (honoring
  Telegram `retry_after` on 429), and retry state is pruned when the prompt is
  updated.
- Private-run approvals are never sent to Telegram. Argument text is
  best-effort redacted (`API_KEY=[hidden]`, bearer tokens, secret env refs,
  `--token`-style flags, known key prefixes) and truncated before sending; the
  redactor is heuristic and not a proof that arbitrary free-form text contains
  no credential. Bot tokens are always redacted from errors and logs.

### Live verification record

On 2026-12-29 the live Telegram approval path was verified on this machine
against `https://api.telegram.org` using the bot token stored in the OS keychain
(`keychain:hutch/telegram/bot-token`) and an isolated app-data directory whose
schema-2 `channels/config.json` paired the owner's private chat captured from
the owner's `/start` update. A scripted ACP permission request parked a write
approval; the real daemon delivered the inline prompt with `sendMessage`, the
owner tapped **Approve once**, and the callback recorded one `approval.decided`
event (`decision: approve_once`, `decided_by: telegram`). The run completed
with exactly one `tool.executed` event and the prompt was edited with the
settled outcome and no inline keyboard (`approval prompt updated`). The bot
token and chat id are not written to the repository or transcript store.

For a new installation: create a bot with `@BotFather`, store the token in the
keychain (or allowed secret file), pair the owner's private chat via `/start`
(Find me/desktop captures `paired_user_id` and `chat_id`), set
`approval_alerts`, restart the daemon, and trigger a parked action from the
paired private chat or desktop. Network/proxy requirements: outbound HTTPS to
`api.telegram.org` (or configured `api_base_url`), and no other process or
webhook consuming the same bot's `getUpdates` updates.

## 3. Desktop approvals

The desktop inbox (`#/approvals`) reads `/v1/approvals` plus run detail for
pending/focused cards, never cached counts:

- Inbox: `Approvals` header with live waiting count or "All caught up"; the
  waiting list shows status shape + word, expiry, title, human sentence,
  `Tool/class/target` line, risk/rememberability line, and Approve once /
  Always allow… (only when the daemon offers `approve_class` and the class is
  not barred/send) / Deny / Review. The right rail explains remembered
  permissions and live waiting timing.
- Review/detail (`#/approvals?approval=<id>`): page-header actions; "What will
  happen" with risk and redacted preview; "Arguments · long command" for long
  or sensitive arguments with "Show full command" (still redacted) and explicit
  hidden-value count/explanation; "Why it parked"; "After you decide" with the
  policy recommendation; right rail risk/scope, one-time vs remembered
  semantics, and request details/expiry.
- Always allow opens the Figma scope dialog (Only this request vs Allow future
  actions on the explicit scope; 100 uses, 7 days; barred classes listed). The
  desktop sends an explicit `standing_rule` derived from the card: path scope
  for file paths, domain scope for URLs, app scope for apps, and action-class
  scope otherwise, so the consent text matches the rule that is created. The
  daemon rejects `approve_class` without a rule from the desktop IPC command.
  Barred destructive requests never show Always allow and use a danger action.
- Settled rows show Approved/Denied/Expired/Withdrawn with who decided (desktop,
  phone, Telegram) and what happened; expired/withdrawn requests never offer
  decisions.
- States: loading skeleton, empty ("Nothing is waiting" with morning brief
  link), unavailable (no policy with Open Settings), disconnected (daemon
  unreachable with Retry), failed/refused notice per card, and Telegram not set
  up guidance from Settings. Independent requests use per-approval in-flight
  guards, so deciding one does not block another; duplicate clicks for the same
  approval are ignored while in flight and backend idempotency/state rejects
  replays after refresh/navigation.
- Sensitive tool arguments are best-effort redacted in `approvals/what.rs`
  with a hidden-value occurrence count (redactions in summary, target and
  preview can count the same value more than once); the transcript store still
  holds the original record. Treat the redactor and its count as a safety net,
  not a guarantee for arbitrary textual secrets.

`desktop-approval.png` audit: the file is not in this repository. It lives in
the sibling portfolio repository (`K-Arthur/kevin-arthur-portfolio`,
`public/images/case-studies/hutch/desktop-approval.png`) and is a fixture
screenshot of the desktop private-chat selftest (`S211_PRIVATE private salary
question`, `private-secret.txt`, "Private, not saved"). It was not added here,
not replaced with a new production asset, and left untouched in the portfolio
because deleting it requires updating the portfolio's case-study `heroImage` /
`cardImage` / figure map references.

## 4. Verification

Run from the repository root:

```sh
cargo test -p hutch-daemon --test policy_bridge
cargo test -p hutch-daemon --test approvals
cargo test -p hutch-daemon --test telegram_approvals -- --test-threads=1
cargo test -p hutch-daemon --lib channels::tests
cargo test -p hutch-desktop approvals:: real_channels telegram_pair
node --test clients/desktop/web/tests/approvals-inbox.test.js \
  clients/desktop/web/tests/safety.test.js \
  clients/desktop/web/tests/telegram-guide.test.js \
  clients/desktop/web/tests/layout.test.js
./scripts/check.sh
```

`policy_bridge` includes exact ZeroClaw v0.9.0/HEAD `file_write`/`file_edit`
payloads without `rawInput.tool`, tool `name`/`_meta` fallbacks, and
missing/malformed/conflicting fail-closed cases. `approvals` covers approve
once, deny, expiry, cancel/run-end, standing-rule refusal for one-time
decisions, and restart; `telegram_approvals` runs the real channel worker,
supervisor, ACP permission path and policy queue against a loopback Bot API
protocol server (not live Telegram) covering inline approve/deny, redaction,
forged/unauthorized/wrong-chat/wrong-message/malformed callbacks, duplicate
replay, expiry, cancellation, concurrent requests in one private chat remaining
independent, and restart reconciliation without duplicate prompts. The desktop protocol check `clients/desktop/tools/check_channels.py`
also exercises the fixture Telegram Bot API inline callback path, the channel
approval flow (approve/deny/cancel, forged callbacks, prompt edits), email
threading and the full desktop channel selftest; on 2026-12-29 it passed all
69 assertions with evidence in `clients/desktop/design/evidence/channels.json`.
Its Bot API fixture is still a loopback protocol fixture, not live Telegram;
the live verification is recorded in "Live verification record" above.

## 5. Known limitations

- Live Telegram Bot API verification requires the operator's own bot
  credentials and paired private chat. This machine was verified on 2026-12-29
  (see "Live verification record" above); a new machine or bot must repeat the
  pairing and live check.
- Telegram v1 supports one-time approve/deny only, not persistent grants or
  editing standing rules.
- A single stalled `getUpdates` HTTP request can delay Telegram callback
  delivery until the transport read timeout; the approval queue and desktop/
  phone surfaces remain independent and fail closed.
- Channel config changes take effect after daemon restart. No webhook mode is
  implemented; only `getUpdates` long polling is used.
