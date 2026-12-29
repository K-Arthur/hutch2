# Email accounts and assistant — design handoff

Date: 2026-12-28
Design file: [Hutch — Design Foundation](https://www.figma.com/design/lqUxHTLyVIWyqEMw2Fwo1G/Hutch-%E2%80%94-Design-Foundation?node-id=409-24457)
Section: **`02 Desktop app` → `AP · Email accounts and assistant — connect, read, draft, approve and act`** (`1135:71011`)
Status: design complete in Figma; no frontend or backend implementation code written.

This document is the companion to the Figma section. The Figma file is the source
of truth for layout, copy, states and prototype wiring.

## 1. What was designed

A modest, coordinator-style email experience for Hutch, not a Gmail clone:

- **Settings → Email accounts** is the one place to connect, inspect, test,
  reconnect and disconnect mailboxes and choose the default sending account.
- Mail then works through **Hutch's existing chat, assistant and approval
  surfaces** (`Desktop / 02 Main chat`, `Desktop / 04 Job chat`, the existing
  `Permission prompt` and `/v1/approvals`).
- Gmail and Microsoft 365 use browser OAuth with loopback callback and PKCE;
  custom mail uses IMAP and SMTP with a pre-save test. Every secret stays in the
  OS keychain.
- Reading, search, summaries, drafts (new, reply, follow-up) and reversible
  mailbox actions appear in chat. **Sending always parks for explicit approval**,
  matching the existing Mail approval prompt and receipt model.
- The existing paired-address **Email channel** (`Settings → Channels`,
  `Desktop / 17c Configure Email` and `Dialog / Configure Email`) stays a
  separate surface and is not replaced or duplicated.

## 2. Screen and state inventory

All screens are `1440 × 900` dark by default unless noted. Every desktop screen
has a `SPEC · …` strip beneath it with PURPOSE / COMPONENTS / STATES & DATA /
ACCESSIBILITY.

| Screen | Figma node | Spec node | What it covers |
| --- | --- | --- | --- |
| AP01 Email accounts | `1135:71016` | `1135:71449` | Settings → Connections → Email accounts; 3 accounts, default sender, expired Microsoft 365, linked Channels card |
| AP02 Gmail account | `1136:71598` | `1136:72007` | Connected OAuth account: connection facts, permissions, sending rule, disconnect entry |
| AP03 Microsoft 365 expired | `1136:72017` | `1136:72383` | Expired authentication; what stops, what stays, single Reconnect action |
| AP04 Account states | `1136:72393` | `1136:72664` | Checking, success, expired, permission-denied, disconnected, offline, SMTP 535 failure, OAuth waiting |
| AP05 Add an email account | `1137:73943` | `1137:74346` | Provider chooser: Gmail, Microsoft 365/Outlook, custom IMAP/SMTP; what happens next |
| AP06 Gmail sign-in review | `1137:74356` | `1137:74494` | Pre-browser OAuth dialog: server, callback, scopes, token storage, Cancel / Continue |
| AP07 Waiting for Google | `1137:74504` | `1137:74626` | Browser-waiting state with 10-minute limit, loopback listener, reopen and cancel |
| AP08 Custom IMAP and SMTP | `1137:74636` | `1137:75035` | Manual form plus inline failed-test state (SMTP 535), both directions tested before save |
| AP09 Disconnect Gmail | `1137:75045` | `1137:75162` | Confirmation naming what stops, what stays and how to undo; danger action last |
| AP10 Mail summary in chat | `1140:75256` | `1140:75538` | Main chat: Mail reads across Gmail + Fastmail, summarises threads, offers Draft reply / Archive |
| AP11 Follow-up draft | `1140:75548` | `1140:75825` | Job chat: follow-up draft with From visible, Change account, Edit draft and Review & send |
| AP12 Choose sending account | `1140:75835` | `1140:75932` | Account picker over AP11: Gmail default, Fastmail available, Microsoft 365 expired/disabled |
| AP13 Mailbox actions | `1140:75942` | `1140:76209` | Archive + label + mark unread results with Undo and provider capability note |
| AP14 Onboarding connect email | `1142:76362` | `1142:76694` | Existing `Desktop / S02` Getting started backdrop + provider dialog with Not now |
| AP15 Gmail connected | `1142:76704` | `1142:77024` | Post-test success dialog: account, what Mail can do, sending asks first, Done / Add another |
| AP16 Email accounts empty | `1142:77034` | `1142:77395` | Honest empty state with one Connect action and before-connect explanation |
| AP17 New email draft | `1150:79001` | `1150:79278` | New message (not a reply) with From/To/Subject, body, Review & send |
| L-AP01 Email accounts light | `1147:77681` | `1147:77954` | Light variable-mode copy of AP01 |
| L-AP06 Gmail sign-in light | `1147:77781` | `1147:77964` | Light copy of the OAuth review dialog |
| L-AP10 Mail summary light | `1147:77908` | `1147:77974` | Light copy of the chat summary |
| Tablet / AP-T01 Email accounts | `1150:79288` | `1150:79437` | 1024 × 768 responsive check: Sidebar collapsed, nav folded to back action, one column |

Reference boards in the same section:

- **Map / AP01** (`1144:77680`) — how Settings accounts, Mail in chat, review
  before send and backend truth relate.
- **Flows / AP02** (`1144:77708`) — seven main paths through the screens.
- **Mapping / AP03** (`1144:77853`) — screen-to-required-backend routes table.
- **Coverage / AP04** (`1144:77909`) — brief-to-screen coverage plus missing
  states and implementation dependencies.

Start here index: `00 Start here` → `page/02 Desktop app` now lists
`AP · Email accounts and assistant` (`1147:77984`, inside card `409:24472`).

## 3. Screens to components and existing Hutch surfaces

### Existing components and patterns reused

| Area | Reused from the file |
| --- | --- |
| Shell | `Sidebar v2` expanded (`35:500`) and collapsed (`35:631`); `Sidebar v3 — collapsed` cloned for the 1024 check; updated Settings shell from `Desktop / L13` (`269:3423`) |
| Buttons | `Button` component set `23:24`: primary `23:4`/`23:6`, secondary `23:8`/`23:10`, ghost `23:12`/`23:14`, danger `23:20`/`23:22` |
| Status | `Status/Inline` (`926:2291` on, `926:2294` needs, `926:2297` off, `926:2300` fail, `926:2303` run) — shape + word, never colour alone |
| Forms | `Field / Text` (`590:22198`), `Field / Checkbox` (`590:22210`), resized through root layout, labels/hints edited via text overrides |
| Providers | `Provider logo` variants `provider=Gmail` (`140:26`), `provider=Outlook` (`140:28`); `icon/server` (`87:3565`) for custom IMAP/SMTP |
| Icons | `icon/mail`, `icon/plus`, `icon/more`, `icon/shield`, `icon/users`, `icon/alert`, etc. from the Icons frame |
| Assistant / chat | `Avatar` `resident=gable-hutch` (Mail) and `resident=ghost-bell` (Hutch/Main chat); `Message kind=user` (`205:3859`); custom turns following the existing `Desktop / 04` assistant-turn pattern; `Composer` (`37:287`) |
| Draft / approval | Existing `Message kind=draft` (`205:3872`) pattern for the draft card, extended with visible `From` account and follow-up note; existing `Permission prompt` (`37:429`) and `Desktop / 04 Job chat` (`38:337`) remain the review-and-send surface |
| Tokens | `color` variables Dark/Light modes; `radius/*` (`6, 8, 10, 12, 16, full`); `spacing` scale; local `type/*` styles only; `surface-panel`, `surface-raised`, `surface-sunken`, `surface-ground`, `line`, `line-strong`, `overlay` |

### Existing screens and surfaces extended or referenced

| Existing surface | Node | How email uses it |
| --- | --- | --- |
| `Desktop / 04 Job chat — approval docked above the message box` | `38:337` | Reused as the review-and-send step (`AP11` / `AP17` Review & send → this screen). Its expanded `Permission prompt` shows To, Subject, body, `Leaves this computer via Gmail`, undo warning and Allow once / Always allow / Deny / Edit draft |
| `Desktop / 02 Main chat` | `43:2` | Main-chat shell and conversation patterns behind `AP10` / `AP13` |
| `Desktop / 10 Assistants — roster and Mail's page` | `46:2` | `Open Mail` from `AP01` / tablet opens Mail's page, where standing rules and per-assistant access live |
| `Desktop / S02 Getting started` | `102:50` | Backdrop for `AP14`; its existing `Connect your email` button is wired to AP14 and `Not now` returns to S02 |
| `Desktop / 13 Settings, connections` / `L13` | `51:349` / `269:3423` | Settings → Connections apps card (`Mail · Gmail · Manage`); L13's Mail Manage is wired to AP01 |
| `Desktop / 17 Channels` and `Desktop / 17c Configure Email` | `224:401` / `591:22858` | Paired inbound email channel remains separate; `AP01` links to Channels; `Dialog / Configure Email` is not replaced |
| Approval inbox | `1129:67932` | Same `/v1/approvals` queue handles parked sends; no new approval store |
| Foundation / accessibility | `01 Foundation`, `07 Accessibility`, `08 TUI` | Tokens, status semantics, focus/target rules; TUI approval conventions stay unchanged (no TUI screens added) |

### New section-local patterns (no new shared components created)

`AP` reuses the existing component library; email-specific arrangements
(account row, provider chooser row, summary card, draft card, OAuth facts
panel, state card) are built from the existing layout kit and tokens. If these
are later promoted to shared components, the natural home is `Components /
Layout kit` or `D · Additions` without changing their meaning. No new accent
colour, font, radius or spacing token was added.

## 4. Interaction flows and prototype

59 click interactions and one 2-second delayed callback are wired in the Figma
prototype (including the existing S02 Connect button → AP14 and the existing
Connections Mail Manage button → AP01), plus five email flow starting points on
`02 Desktop app`:

1. **Email accounts — Settings** (`1135:71016`)
2. **First run — Connect your email** (`1142:76362`)
3. **Mail in chat — read and summarise** (`1140:75256`)
4. **Draft, review and send** (`1140:75548`)
5. **New email draft** (`1150:79001`)

Main paths:

- **Connect Gmail**: AP01 Add account → AP05 Gmail Connect → AP06 Continue in
  browser → AP07 waiting (auto callback → AP15) → Done → AP02. Cancel paths
  return to AP05.
- **Microsoft 365 / reconnect**: AP01 Microsoft Reconnect → AP03 Expired →
  Reconnect → AP06 → AP07 → AP15. AP04 state cards also link to Reconnect /
  Review scopes.
- **Custom IMAP/SMTP**: AP05 Set up → AP08 (failed test shown; Test connection
  → AP04 state board; Cancel/back → AP05).
- **Onboarding**: S02 existing row → AP14 provider dialog → Gmail/Microsoft →
  AP06; Custom → AP08; Not now → S02. Paired-address channel stays in Channels.
- **Read and summarise**: AP10 result rows → Draft reply → existing `38:337`
  approval; Archive → AP13; row actions stay in chat.
- **Draft new / follow-up / reply**: AP11 (follow-up, Change → AP12, Review &
  send → `38:337`); AP17 (new email, Change → AP12, Review & send → `38:337`);
  replies use the existing `Desktop / 04` approval surface.
- **Disconnect**: AP02 Disconnect → AP09; Cancel → AP02; Disconnect account →
  AP01. AP01 row statuses and AP04 states show the resulting disconnected state.
- **Responsive check**: Tablet AP-T01 rewires the same back/add/manage actions
  to the desktop destinations.

## 5. Backend / API requirements specification

This is a requirements spec, not an implementation. Today the repository has
loopback HTTP (`daemon/src/channel`), bearer channel token auth, keychain
secret references (`daemon/src/provider/credentials` / setup routes), OAuth
loopback/PKCE patterns in `daemon/src/studio/oauth/` and approvals at
`GET /v1/approvals`, `GET /v1/approvals/{id}`,
`POST /v1/approvals/{id}/decision`. The only mail code is the paired inbound
channel in `daemon/src/channels/{config,mail,email}.rs`
(`<app-data>/channels/config.json`, `keychain:hutch/email/password`). **No
`/v1/mail` route exists yet**; the routes below are required.

### 5.1 Account model (daemon-owned)

Required account fields: stable `id`, `provider` (`gmail`, `microsoft365`,
`imap_smtp`), `email`, optional `display_name`, `auth_kind` (`oauth` |
`password`), `status` (`connected` | `expired` | `permission_denied` |
`disconnected` | `offline` | `failed` | `checking`), `is_default`,
`scopes_granted`, `capabilities` (read, search, draft, send, archive, label,
folder, mark_read, undelete), `folders`/`labels`, `last_checked_at`,
`last_error` (redacted code + message), and keychain **reference names only** —
never secret values. Secrets live in the OS keychain (suggested slots
`keychain:hutch/mail/<account-id>/oauth` and
`keychain:hutch/mail/<account-id>/password`); IMAP and SMTP may need separate
credential references.

### 5.2 Required routes

All routes are loopback-only (`127.0.0.1`) with the existing channel-token auth,
idempotent on mutation, JSON, no secrets in responses/logs/transcripts. Errors
use the existing problem shape with stable codes.

| Purpose | Required route / event |
| --- | --- |
| List accounts, default sender | `GET /v1/mail/accounts` |
| Provider catalog / scopes | `GET /v1/mail/providers` |
| Create account record | `POST /v1/mail/accounts` |
| Account status / test | `GET /v1/mail/accounts/{id}/status`, `POST /v1/mail/accounts/{id}/test` |
| OAuth start / poll / cancel | `POST /v1/mail/accounts/{id}/oauth/start` → attempt id; `GET /v1/mail/oauth/{attempt}`; `POST /v1/mail/oauth/{attempt}/cancel` |
| Manual IMAP/SMTP validate and save | `POST /v1/mail/accounts/imap/test`, `POST /v1/mail/accounts/imap` |
| Remove / disconnect | `DELETE /v1/mail/accounts/{id}` |
| Folders / labels | `GET /v1/mail/accounts/{id}/folders` |
| Search / read threads | `POST /v1/mail/search`, `GET /v1/mail/threads/{id}` (account-scoped) |
| Drafts and send-as | `POST /v1/mail/drafts`, `PATCH /v1/mail/drafts/{id}`, `GET /v1/mail/accounts/{id}/send-as` |
| Request send approval | `POST /v1/mail/drafts/{id}/request-send` → approval record using existing PolicyGate/approval path |
| Mailbox actions and undo | `POST /v1/mail/actions` (`archive`, `read`, `unread`, `label`, `move`), `POST /v1/mail/actions/{id}/undo` |
| Live state | SSE `GET /v1/mail/events?after=`; events such as `mail.account.state`, `mail.oauth.state`, `mail.sync.state`, `mail.action.applied`, `mail.action.undone` |

### 5.3 Security and behaviour requirements

- **OAuth**: per-provider authorize/token endpoints, loopback callback on an
  ephemeral port, PKCE S256, random `state`, verify issuer/audience/expiry,
  one-time flow with a 10-minute limit, cancel from UI, refresh with rotation
  and single-flight per account. Gmail scopes: `gmail.readonly`,
  `gmail.compose`, optional `gmail.modify` (labels/archive). Microsoft 365 uses
  Microsoft identity scopes for mail read/send (`Mail.Read`, `Mail.Send`,
  optional `Mail.ReadWrite`), respecting tenant admin consent; never request
  passwords inside Hutch.
- **Manual IMAP/SMTP**: connect test must perform a real IMAP auth/list (or
  header-only fetch) and an SMTP auth check (`NOOP`/capability) before writing
  the account. Test failure saves nothing (atomic). TLS required by default;
  plaintext only explicit local/non-TLS opt-in with a warning. `535` auth
  failure is distinct from network failure. Server passwords stay in keychain
  and are never echoed back.
- **Sending gate**: Mail may create and edit drafts; any send must create an
  approval whose review payload includes account, From, To, Cc/Bcc, Subject,
  body digest/preview and attachment list. Execution happens only on an exact
  `allow once` decision, then records the result in the run/receipt store.
  `deny` leaves the draft untouched; a channel message never approves.
- **Mailbox actions**: expose provider capabilities; hide/disable actions the
  account cannot do (Gmail labels vs IMAP folders, archive support, send-as).
  Archive/mark read/unread/label changes are reversible and return an action
  id with expiry for Undo. Delete/Trash/Spam are out of v1.
- **Disconnect**: revoke at provider when reachable; always delete the local
  secret reference; keep drafts, summaries and receipts; cancel queued sends;
  set those actions/requests to cancelled. Reconnect reuses the same account
  record and existing drafts.
- **Failure honesty**: distinguish `expired` (`invalid_grant`), `permission_denied`
  (scope not granted), `offline`/daemon unreachable, `smtp_auth_failed` (535),
  `imap_unreachable`, `rate_limited` and `failed`. A failed read is never
  rendered as empty; unavailable capability is never offline; saved accounts
  remain visible while checking. Redact provider errors before storing or
  returning them.
- **Tool integration**: read/search/draft/action tools must route through the
  existing agent bridge and PolicyGate; each tool invocation and approval
  writes the existing run/transcript/receipt records. Do not add a parallel
  approval store.

## 6. Missing design states and implementation dependencies

Design states covered: empty (AP16), loading/checking (AP04), success
(AP04/AP15), generic error (AP04/AP08), expired auth (AP03/AP04), permission
denied (AP04), disconnected (AP04/AP09), multi-account (AP01/AP10/AP11/AP12),
light tokens (L-AP01/L-AP06/L-AP10), and a 1024 tablet check (AP-T01).

Still open before build:

- **OAuth apps**: Gmail and Microsoft 365 client IDs/redirect setup, consent
  screen/verification (Gmail restricted scopes, Microsoft tenant admin
  consent); decide BYO client vs Hutch-hosted.
- **Mail storage/index**: unified account/thread/message model and search
  index; sync strategy (IMAP IDLE/poll, Gmail Pub/Sub or polling, Microsoft
  Graph subscriptions) and partial-sync/loading states beyond checking.
- **Capability matrix and aliases**: labels vs folders, archive support,
  send-as aliases, attachment limits, rate limits, provider-specific errors.
- **Attachments**: preview/download/attach, size limits, virus/type handling
  and draft conflict resolution across devices are not drawn.
- **Migration vs channels**: keep paired inbound email channel
  (`daemon/src/channels`) separate; decide whether/when to migrate
  `Dialog / Configure Email` / `Desktop / 17c` and remove legacy config.
- **Approval tool identity**: send and mailbox actions need named tool rows,
  scope digests and receipts in `/v1/approvals`; verify how PolicyGate formats
  mail tool payloads without leaking bodies/secrets.
- **More states**: large-mailbox paging, search-index build, provider rate
  limit, partial folder sync, attachment upload failure, draft conflict,
  permission-denied variations (missing one optional scope), and multiple
  expired accounts are noted but not drawn as separate screens.
- **Phone and TUI**: account management was scoped to desktop; existing phone
  approvals and TUI approval/job-chat conventions remain. No TUI screen was
  added.
- **Out of scope for v1**: delete/Trash/Spam, full label/folder CRUD, rich
  compose toolbar, calendar integration from this page.
- **Design assumptions to confirm**: sample email copy/names (Dana, Priya,
  Harbour Lane) and illustrative counts are scenario content, not product
  data; provider logos are the existing placeholder marks in Foundation and
  should be swapped for official SVGs before shipping.

## 7. Review record

- **Design-system/token audit** over the AP section: 0 unbound fills/strokes
  among new nodes; 0 text nodes without a local `type/*` style; all radii on
  the `radius` scale; all spacing/padding values on the `spacing` scale.
- **Geometry audit**: no top-level frame/spec overlaps in AP; child overflow
  check after fixes found 0 overflows; all spec strips fit their text.
- **Light review**: L-AP01, L-AP06 and L-AP10 use explicit Light mode on both
  screen and spec strip; checked visually.
- **Visual review**: every screen, modal and board was rendered and inspected
  at full size; fixes applied for AP07 spacing, AP10 row alignment, AP11/AP12
  letter clipping, AP12 notes, and Start here index placement.
- **Prototype read-back**: interactions verified via `getInteractionsAsync`
  (sample AP01 Add account → AP05; AP07 delayed callback → AP15); flow starting
  points read back from `02 Desktop app`.
- **Known limits**: the three light screens are token checks, not every state
  repainted; the tablet check covers Email accounts only; route names in
  Mapping/AP03 are requirements, not existing endpoints.
