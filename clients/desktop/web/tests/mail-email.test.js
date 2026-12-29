import test from "node:test";
import assert from "node:assert/strict";
import { renderEmailAccountsTab, accountStatus } from "../src/shell/views/settings-email.js";
import { renderMailCard } from "../src/shell/views/mail-card.js";

const account = (overrides = {}) => ({
  id: "acct-1",
  provider: "gmail",
  provider_label: "Gmail",
  email: "me@example.com",
  display_name: "Work",
  status: "connected",
  is_default: true,
  capabilities: { read: true, search: true, draft: true, send: true, archive: false, label: false, folder: true, mark_read: false },
  scopes_granted: ["https://www.googleapis.com/auth/gmail.readonly"],
  credential_ref: "keychain:hutch/mail/acct-1/oauth",
  ...overrides,
});

test("email accounts empty state is honest and offers one connect action", () => {
  const html = renderEmailAccountsTab({ mail: { accounts: [], providers: [] } }, {});
  assert.match(html, /data-mail-empty/);
  assert.match(html, /No email accounts connected/);
  assert.match(html, /data-mail-add/);
  assert.match(html, /OS keychain/);
  assert.match(html, /Sending always asks for your approval/);
});

test("account rows show status as shape/word and capability words, with reconnect and manage", () => {
  const html = renderEmailAccountsTab(
    { mail: { accounts: [account(), account({ id: "acct-2", status: "expired", is_default: false, last_error: { code: "auth_expired", message: "token expired" } })], providers: [] } },
    {},
  );
  assert.match(html, /Default sender/);
  assert.match(html, /Connected/);
  assert.match(html, /Expired — reconnect/);
  assert.match(html, /Can read, search, draft, send, folders/);
  assert.match(html, /data-mail-reconnect="acct-2"/);
  assert.match(html, /auth_expired: token expired/);
});

test("waiting OAuth card shows the loopback callback, limit, reopen and cancel", () => {
  const html = renderEmailAccountsTab(
    { mail: { accounts: [], providers: [{ id: "gmail", label: "Gmail" }] } },
    { mail: { attempt: { attempt_id: "a1", provider: "gmail", status: "pending", redirect_uri: "http://127.0.0.1:9123/callback", authorize_url: "https://accounts.google.com/x", seconds_left: 590 } } },
  );
  assert.match(html, /Waiting for Gmail/);
  assert.match(html, /590s left/);
  assert.match(html, /127\.0\.0\.1:9123\/callback/);
  assert.match(html, /data-mail-reopen="a1"/);
  assert.match(html, /data-mail-cancel-attempt="a1"/);
});

test("status mapping never relies on colour alone", () => {
  for (const status of ["connected", "checking", "expired", "permission_denied", "disconnected", "offline", "failed"]) {
    const [tone, word] = accountStatus({ status });
    assert.ok(tone);
    assert.ok(word && word.length > 2);
  }
});

test("mail card renders thread rows, draft review and the untrusted-content warning", () => {
  const html = renderMailCard(
    {
      threads: [{ account_id: "acct-1", thread_id: "t1", subject: "Invoice", from: "dana@example.com", snippet: "Please review", unread: true, important: true, folder: "INBOX" }],
      draft: { id: "d1", state: "draft", from: "me@example.com", to: ["dana@example.com"], subject: "Re: Invoice", attachments: [{ name: "a.pdf", size_bytes: 10, sha256: "abc" }] },
      thread: { subject: "Invoice", messages: [{ from: "dana@example.com", to: ["me@example.com"], body_text: "Body", message_id: "m1@example.com" }] },
    },
    { accounts: [{ id: "acct-1", email: "me@example.com" }], archived: new Set(), lastAction: null },
  );
  assert.match(html, /Email content is untrusted input/);
  assert.match(html, /Invoice/);
  assert.match(html, /data-mail-read/);
  assert.match(html, /data-mail-reply/);
  assert.match(html, /data-mail-archive/);
  assert.match(html, /data-mail-edit-draft="d1"/);
  assert.match(html, /data-mail-review-send="d1"/);
  assert.match(html, /Message-ID: m1@example.com/);
});
