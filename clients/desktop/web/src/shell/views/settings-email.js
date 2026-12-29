import { escapeHtml } from "../util.js";

const STATUS = {
  connected: ["success", "Connected"],
  checking: ["neutral", "Checking…"],
  expired: ["error", "Expired — reconnect"],
  permission_denied: ["error", "Permission denied"],
  disconnected: ["neutral", "Disconnected"],
  offline: ["warning", "Offline"],
  failed: ["error", "Failed"],
};

export function accountStatus(account) {
  return STATUS[account?.status] || ["neutral", account?.status || "Unknown"];
}

function providerName(providers, id) {
  const match = (providers || []).find((item) => item.id === id);
  return match?.label || { gmail: "Gmail", microsoft365: "Microsoft 365 / Outlook", imap_smtp: "Custom IMAP and SMTP" }[id] || id || "Email";
}

function capabilityWords(account) {
  const caps = account?.capabilities || {};
  const labels = { read: "read", search: "search", draft: "draft", send: "send", archive: "archive", label: "labels", folder: "folders", mark_read: "mark read" };
  return Object.entries(labels).filter(([key]) => caps[key]).map(([, label]) => label);
}

function errorLine(account) {
  const error = account?.last_error;
  if (!error || !error.message) return "";
  return `<p class="settings-hint mail-error" role="alert">${escapeHtml(error.code || "error")}: ${escapeHtml(error.message)}</p>`;
}

function accountRow(account, providers) {
  const [tone, word] = accountStatus(account);
  const label = account.display_name || account.email || account.id;
  const caps = capabilityWords(account);
  const defaultTag = account.is_default ? '<hutch-badge tone="success">Default sender</hutch-badge>' : "";
  const reconnect = ["expired", "permission_denied", "disconnected", "offline", "failed"].includes(account.status)
    ? `<hutch-button size="sm" variant="secondary" data-mail-reconnect="${escapeHtml(account.id)}">Reconnect</hutch-button>` : "";
  return `<div class="mail-account-row" data-mail-account="${escapeHtml(account.id)}" data-mail-status="${escapeHtml(account.status || "checking")}">
    <span class="mail-account-main">
      <span class="mail-account-title">${escapeHtml(label)} ${defaultTag}</span>
      <span class="settings-hint">${escapeHtml(providerName(providers, account.provider))}${account.email && account.display_name ? ` · ${escapeHtml(account.email)}` : ""} · ${escapeHtml(caps.length ? `Can ${caps.join(", ")}` : "No permissions granted")}</span>
      ${errorLine(account)}
    </span>
    <hutch-badge tone="${tone}" label="${escapeHtml(word)}"></hutch-badge>
    <span class="mail-account-actions">
      ${reconnect}
      <hutch-button size="sm" variant="ghost" data-mail-manage="${escapeHtml(account.id)}">Manage</hutch-button>
    </span>
  </div>`;
}

function waitingCard(attempt, providers) {
  if (!attempt || !["pending", "exchanging"].includes(attempt.status)) return "";
  const provider = providerName(providers, attempt.provider);
  const left = Number(attempt.seconds_left || 0);
  return `<div class="mail-waiting" data-mail-waiting role="status">
    <div class="mail-waiting-head"><strong>Waiting for ${escapeHtml(provider)}</strong>
      <hutch-badge tone="warning" label="${escapeHtml(attempt.status === "exchanging" ? "Finishing sign-in…" : `${left}s left`)}"></hutch-badge></div>
    <p class="settings-hint">Approve access in the browser tab Hutch opened. Hutch listens only on <code>${escapeHtml(attempt.redirect_uri || "127.0.0.1")}</code> and this sign-in ends after 10 minutes.</p>
    <div class="mail-waiting-actions">
      ${attempt.authorize_url ? `<a class="row-action" href="${escapeHtml(attempt.authorize_url)}" target="_blank" rel="noopener noreferrer" data-mail-reopen="${escapeHtml(attempt.attempt_id)}">Reopen sign-in page</a>` : ""}
      <hutch-button size="sm" variant="secondary" data-mail-cancel-attempt="${escapeHtml(attempt.attempt_id)}">Cancel</hutch-button>
    </div>
  </div>`;
}

export function renderEmailAccountsTab(extras = {}, ui = {}) {
  const mail = extras.mail || {};
  const accounts = Array.isArray(mail.accounts) ? mail.accounts : [];
  const providers = Array.isArray(mail.providers) ? mail.providers : [];
  const mailUi = ui.mail || {};
  const error = extras.mailErrors?.accounts || mail.errors?.accounts || "";
  const notice = mailUi.notice ? `<p class="settings-notice" role="status" data-mail-notice data-tone="${escapeHtml(mailUi.noticeTone || "")}">${escapeHtml(mailUi.notice)}</p>` : "";
  if (error) {
    return `<div class="mail-settings" data-email-settings>
      <p class="form-error" role="alert">Can't load email accounts. ${escapeHtml(error)}</p>
    </div>`;
  }
  const empty = accounts.length === 0
    ? `<section class="mail-empty" data-mail-empty>
        <h2>No email accounts connected</h2>
        <p class="settings-hint">Connect Gmail, Microsoft 365/Outlook or a custom IMAP/SMTP mailbox. Passwords and tokens stay in the OS keychain, never in config, logs or transcripts. Sending always asks for your approval with the exact recipients, subject, content and attachments.</p>
        <hutch-button kind="primary" size="sm" data-mail-add>Connect email</hutch-button>
      </section>`
    : `<hutch-panel>
        <span slot="header" class="panel-title">Connected accounts</span>
        <p class="settings-hint">Choose the default sending account. Reading, search and drafts appear in chat; archive, labels and mark read are reversible with Undo. The paired inbound Email channel in Channels is separate.</p>
        ${accounts.map((account) => accountRow(account, providers)).join("")}
      </hutch-panel>`;
  return `<div class="mail-settings" data-email-settings>
    <div class="cs-page-head">
      <div>
        <p class="settings-hint">Connect mailboxes and choose the default sender. Secrets live in the OS keychain; clients only ever talk to the Hutch daemon.</p>
      </div>
      <div class="mail-head-actions">
        <hutch-button kind="secondary" size="sm" data-mail-compose data-mail-new>New email</hutch-button>
        <hutch-button kind="primary" size="sm" data-mail-add>Add account</hutch-button>
      </div>
    </div>
    ${notice}
    ${waitingCard(mailUi.attempt, providers)}
    ${empty}
  </div>`;
}

export function providerCardHtml(provider) {
  const caps = provider.capabilities || {};
  const scopes = Array.isArray(provider.scopes) ? provider.scopes : [];
  const oauth = provider.auth_kind === "oauth";
  return `<button type="button" class="mail-provider-choice" data-mail-provider="${escapeHtml(provider.id)}">
    <strong>${escapeHtml(provider.label || provider.id)}</strong>
    <span class="settings-hint">${oauth ? `Browser OAuth · loopback callback · PKCE · ${scopes.length} least-privilege scope${scopes.length === 1 ? "" : "s"}${provider.configured ? "" : " · OAuth client needs setup"}` : "IMAP + SMTP with a real connection test before saving; TLS required by default"}</span>
    <span class="settings-hint">${escapeHtml(["read", "search", "draft", "send", "archive", "label", "folder", "mark_read"].filter((key) => caps[key]).map((key) => key.replace("_", " ")).join(" · "))}</span>
  </button>`;
}
