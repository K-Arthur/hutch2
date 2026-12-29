import { escapeHtml } from "./util.js";
import { api } from "./state.js";
import { providerCardHtml } from "./views/settings-email.js";

function modalHost(id) {
  document.getElementById(id)?.remove();
  const host = document.createElement("div");
  host.id = id;
  host.className = "modal-backdrop";
  return host;
}

function closeOnBackdrop(host) {
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest("[data-mail-close]")) host.remove();
  });
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") host.remove();
  });
}

function field(label, name, value = "", options = {}) {
  const input = options.checkbox
    ? `<input type="checkbox" name="${name}"${value ? " checked" : ""}>`
    : options.select
      ? `<select name="${name}">${options.select}</select>`
      : options.multiline
        ? `<textarea name="${name}" rows="${options.rows || 3}">${escapeHtml(value)}</textarea>`
        : `<input type="${options.type || "text"}" name="${name}" value="${escapeHtml(value)}"${options.placeholder ? ` placeholder="${escapeHtml(options.placeholder)}"` : ""}${options.required ? " required" : ""}${options.min ? ` min="${options.min}" max="${options.max || 65535}"` : ""}${options.autocomplete ? ` autocomplete="${options.autocomplete}"` : ""}>`;
  return `<label class="modal-field${options.checkbox ? " modal-check" : ""}"><span>${escapeHtml(label)}</span>${input}${options.hint ? `<small>${escapeHtml(options.hint)}</small>` : ""}</label>`;
}

function showError(host, error) {
  const el = host.querySelector("[data-mail-modal-error]");
  if (!el) return;
  el.hidden = false;
  el.textContent = error?.message || String(error);
}

export function openProviderModal(providers, { onChoose }) {
  const host = modalHost("settings-modal-host");
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Add an email account">
    <div class="modal-head"><h2 class="modal-title">Add an email account</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <div class="modal-body">
      <p class="modal-note">Gmail and Microsoft 365 use browser OAuth with a loopback callback and PKCE; every secret stays in the OS keychain. Custom IMAP/SMTP tests both directions before saving anything.</p>
      <div class="mail-provider-choices">${providers.map(providerCardHtml).join("")}</div>
      <p class="modal-error" data-mail-modal-error hidden></p>
      <div class="modal-foot"><hutch-button size="sm" variant="ghost" data-mail-close>Cancel</hutch-button></div>
    </div>
  </div>`;
  document.body.appendChild(host);
  closeOnBackdrop(host);
  host.addEventListener("click", (event) => {
    const choice = event.target.closest?.("[data-mail-provider]");
    if (!choice) return;
    host.remove();
    onChoose?.(choice.dataset.mailProvider);
  });
  return host;
}

function oauthAppFields(provider) {
  if (provider.configured) {
    return `<p class="settings-hint">OAuth client configured from ${escapeHtml(provider.app?.source || "keychain")} · ${escapeHtml(provider.app?.client_id_masked || "masked")}</p>`;
  }
  return `<div class="modal-grid">
      ${field("OAuth client ID", "client_id", "", { required: true, hint: "Bring your own OAuth app, or set the HUTCH_MAIL_*_CLIENT_ID environment variables." })}
      ${field("OAuth client secret (optional for PKCE public clients)", "client_secret", "", { type: "password", autocomplete: "off" })}
    </div><p class="settings-hint">Saved only to the OS keychain reference <code>${escapeHtml(provider.app?.reference || "")}</code>; the secret is never shown again.</p>`;
}

export function openOauthReviewModal(provider, account, { onStarted }) {
  const host = modalHost("settings-modal-host");
  const scopes = Array.isArray(provider.scopes) ? provider.scopes : [];
  const optional = Array.isArray(provider.optional_scopes) ? provider.optional_scopes : [];
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${escapeHtml(provider.label)} sign-in review">
    <div class="modal-head"><h2 class="modal-title">Connect ${escapeHtml(provider.label)}</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <form class="modal-body" data-mail-oauth-form>
      <div class="limit-row"><span>Account</span><strong>${escapeHtml(account.email || account.display_name || account.id)}</strong></div>
      <div class="limit-row"><span>Authorization server</span><strong class="mono">${escapeHtml(provider.authorize_url)}</strong></div>
      <div class="limit-row"><span>Callback</span><strong class="mono">${escapeHtml(provider.callback || "http://127.0.0.1:<port>/callback")}</strong></div>
      <div class="limit-row"><span>PKCE</span><strong>${escapeHtml(provider.pkce || "S256")}</strong></div>
      <div class="limit-row"><span>Token storage</span><strong>${escapeHtml(provider.token_storage || "OS keychain (reference only in config)")}</strong></div>
      <p class="settings-hint">Hutch requests the least-privilege scopes below. The browser opens on this computer; Hutch listens on a loopback port for one state-checked reply and ends the attempt after 10 minutes.</p>
      <ul class="mail-scope-list">${scopes.map((scope) => `<li><code>${escapeHtml(scope)}</code></li>`).join("")}</ul>
      ${optional.length ? `<label class="modal-field modal-check"><input type="checkbox" name="include_modify"><span>Also allow mailbox actions (optional: ${escapeHtml(optional.join(", "))}). Leave off for least privilege; action buttons stay disabled until reconnected with this permission.</span></label>` : ""}
      ${oauthAppFields(provider)}
      <p class="modal-error" data-mail-modal-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-mail-close>Cancel</hutch-button>
        <hutch-button size="sm" variant="primary" data-mail-continue>Continue in browser</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  closeOnBackdrop(host);
  host.querySelector("[data-mail-continue]")?.addEventListener("click", async (event) => {
    event.preventDefault();
    const form = host.querySelector("[data-mail-oauth-form]");
    const fd = new FormData(form);
    try {
      if (!provider.configured) {
        const clientId = String(fd.get("client_id") || "").trim();
        const clientSecret = String(fd.get("client_secret") || "").trim();
        if (!clientId) throw new Error("Enter the OAuth client ID first.");
        await api.mailOauthAppPut(provider.id, { client_id: clientId, client_secret: clientSecret || null });
      }
      const includeModify = Boolean(form.elements.include_modify?.checked);
      const attempt = await api.mailOauthStart(account.id, { include_modify: includeModify });
      host.remove();
      onStarted?.(attempt, account, provider);
    } catch (error) {
      showError(host, error);
    }
  });
  return host;
}

function imapPayload(form, accountId = "") {
  const fd = new FormData(form);
  const text = (key) => String(fd.get(key) || "").trim();
  return {
    email: text("email"),
    display_name: text("display_name") || undefined,
    imap_host: text("imap_host"),
    imap_port: Number(text("imap_port") || 993),
    imap_tls: Boolean(form.elements.imap_tls?.checked),
    imap_username: text("imap_username") || undefined,
    password: String(fd.get("password") || ""),
    smtp_host: text("smtp_host"),
    smtp_port: Number(text("smtp_port") || 465),
    smtp_tls: Boolean(form.elements.smtp_tls?.checked),
    smtp_username: text("smtp_username") || undefined,
    smtp_password: String(fd.get("smtp_password") || "") || undefined,
    from_address: text("from_address") || undefined,
    allow_plaintext: Boolean(form.elements.allow_plaintext?.checked),
    ...(accountId ? { account_id: accountId } : {}),
  };
}

export function openImapModal({ prefill = {}, onSaved }) {
  const host = modalHost("settings-modal-host");
  const reconnectId = prefill.account_id || "";
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Custom IMAP and SMTP">
    <div class="modal-head"><h2 class="modal-title">Custom IMAP and SMTP</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <form class="modal-body" data-mail-imap-form>
      <div class="modal-grid">
        ${field("Email address", "email", prefill.email || "", { type: "email", required: true })}
        ${field("Display name (optional)", "display_name", prefill.display_name || "")}
      </div>
      <div class="modal-grid">
        ${field("IMAP host", "imap_host", prefill.imap_host || "", { required: true, placeholder: "imap.example.com" })}
        ${field("IMAP port", "imap_port", String(prefill.imap_port || 993), { type: "number", min: 1 })}
      </div>
      ${field("Use TLS for IMAP", "imap_tls", prefill.imap_tls !== false, { checkbox: true })}
      <div class="modal-grid">
        ${field("IMAP username (defaults to email)", "imap_username", prefill.imap_username || "")}
        ${field("IMAP password / app password (OS keychain)", "password", "", { type: "password", autocomplete: "off" })}
      </div>
      <div class="modal-grid">
        ${field("SMTP host", "smtp_host", prefill.smtp_host || "", { required: true, placeholder: "smtp.example.com" })}
        ${field("SMTP port", "smtp_port", String(prefill.smtp_port || 465), { type: "number", min: 1 })}
      </div>
      ${field("Use TLS for SMTP", "smtp_tls", prefill.smtp_tls !== false, { checkbox: true })}
      <div class="modal-grid">
        ${field("SMTP username (defaults to IMAP username)", "smtp_username", prefill.smtp_username || "")}
        ${field("SMTP password (optional, defaults to IMAP password)", "smtp_password", "", { type: "password", autocomplete: "off" })}
      </div>
      <div class="modal-grid">
        ${field("From address (optional)", "from_address", prefill.from_address || "")}
        ${field("Allow plaintext explicitly (local/non-TLS opt-in)", "allow_plaintext", false, { checkbox: true })}
      </div>
      <p class="modal-note">Both directions are tested before anything is saved: a real IMAP auth + folder list and an SMTP auth check. A failed test writes no account and stores no password. A 535 auth failure is reported separately from a network failure. Passwords never appear in config, logs or responses.</p>
      <p class="settings-hint" data-mail-imap-result role="status"></p>
      <p class="modal-error" data-mail-modal-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-mail-close>Cancel</hutch-button>
        <hutch-button size="sm" variant="secondary" data-mail-imap-test>Test connection</hutch-button>
        <hutch-button size="sm" variant="primary" data-mail-imap-save>Save account</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  closeOnBackdrop(host);
  const form = host.querySelector("[data-mail-imap-form]");
  const result = host.querySelector("[data-mail-imap-result]");
  const errorEl = host.querySelector("[data-mail-modal-error]");
  host.querySelector("[data-mail-imap-test]")?.addEventListener("click", async (event) => {
    event.preventDefault();
    errorEl.hidden = true;
    result.textContent = "Testing IMAP and SMTP…";
    try {
      const reply = await api.mailImapTest(imapPayload(form, reconnectId));
      const folders = (reply.folders || []).map((item) => item.name).join(", ") || "none";
      result.textContent = `Connection test passed. IMAP folders: ${folders}.${(reply.warnings || []).length ? ` Warning: ${reply.warnings.join(" ")}` : ""}`;
    } catch (error) {
      result.textContent = "";
      errorEl.hidden = false;
      errorEl.textContent = error?.message || String(error);
    }
  });
  host.querySelector("[data-mail-imap-save]")?.addEventListener("click", async (event) => {
    event.preventDefault();
    errorEl.hidden = true;
    result.textContent = "Testing both directions before saving…";
    try {
      const saved = await api.mailImapSave(imapPayload(form, reconnectId));
      host.remove();
      onSaved?.(saved);
    } catch (error) {
      result.textContent = "";
      errorEl.hidden = false;
      errorEl.textContent = error?.message || String(error);
    }
  });
  return host;
}

function statusWord(status) {
  return { connected: "Connected", checking: "Checking…", expired: "Expired — reconnect", permission_denied: "Permission denied", disconnected: "Disconnected", offline: "Offline", failed: "Failed" }[status] || status || "Unknown";
}

export function openAccountModal(account, provider, { onReconnect, onTest, onDefault, onDisconnect }) {
  const host = modalHost("settings-modal-host");
  const caps = account.capabilities || {};
  const scopes = Array.isArray(account.scopes_granted) ? account.scopes_granted : [];
  const capLabels = { read: "Read", search: "Search", draft: "Draft", send: "Send", archive: "Archive", label: "Labels", folder: "Folders", mark_read: "Mark read/unread" };
  const capList = Object.entries(capLabels).map(([key, label]) => `<li>${label}: ${caps[key] ? "Yes" : "No"}</li>`).join("");
  const refs = [account.credential_ref, account.smtp_credential_ref].filter(Boolean);
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Email account">
    <div class="modal-head"><h2 class="modal-title">${escapeHtml(account.display_name || account.email || account.id)}</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <div class="modal-body">
      <div class="limit-row"><span>Provider</span><strong>${escapeHtml(provider?.label || account.provider_label || account.provider)}</strong></div>
      <div class="limit-row"><span>Email</span><strong>${escapeHtml(account.email || "Not known yet")}</strong></div>
      <div class="limit-row"><span>Status</span><strong>${escapeHtml(statusWord(account.status))}</strong></div>
      <div class="limit-row"><span>Default sender</span><strong>${account.is_default ? "Yes" : "No"}</strong></div>
      <div class="limit-row"><span>Last checked</span><strong>${escapeHtml(account.last_checked_at || "Never")}</strong></div>
      ${account.last_error?.message ? `<p class="form-error" role="alert">${escapeHtml(account.last_error.code)}: ${escapeHtml(account.last_error.message)}</p>` : ""}
      <p class="settings-hint">Keychain references (names only; secret values never leave the OS keychain):</p>
      <ul class="mail-scope-list">${refs.map((ref) => `<li><code>${escapeHtml(ref)}</code></li>`).join("") || "<li>none</li>"}</ul>
      <p class="settings-hint">Capabilities:</p>
      <ul class="mail-scope-list">${capList}</ul>
      ${account.provider === "gmail" || account.provider === "microsoft365" ? `<details class="mail-details"><summary>Granted OAuth scopes (${scopes.length})</summary><ul class="mail-scope-list">${scopes.map((scope) => `<li><code>${escapeHtml(scope)}</code></li>`).join("") || "<li>none recorded</li>"}</ul></details>` : ""}
      <p class="modal-note">Sending always parks for your approval with the exact From account, recipients, subject, content digest and attachment list. Archive, label and mark read are reversible and recorded with an action id.

Disconnecting stops reading and sending for this account, removes the stored keychain credential and cancels queued sends. Your drafts, summaries and receipts stay. Reconnect reuses this account record and its drafts; nothing can be read or sent until it is reconnected.</p>
      <p class="modal-error" data-mail-modal-error hidden></p>
      <div class="modal-foot">
        ${account.is_default ? "" : '<hutch-button size="sm" variant="secondary" data-mail-default-account>Make default sender</hutch-button>'}
        <hutch-button size="sm" variant="secondary" data-mail-test-account>Test connection</hutch-button>
        <hutch-button size="sm" variant="secondary" data-mail-reconnect-account>Reconnect</hutch-button>
        <hutch-button size="sm" variant="ghost" data-mail-close>Close</hutch-button>
        <hutch-button size="sm" variant="danger" data-mail-disconnect-account>Disconnect…</hutch-button>
      </div>
    </div>
  </div>`;
  document.body.appendChild(host);
  closeOnBackdrop(host);
  const hideIfShown = (selector, fn) => host.querySelector(selector)?.addEventListener("click", async () => { host.remove(); await fn?.(); });
  hideIfShown("[data-mail-test-account]", () => onTest?.(account));
  hideIfShown("[data-mail-default-account]", () => onDefault?.(account));
  hideIfShown("[data-mail-reconnect-account]", () => onReconnect?.(account));
  hideIfShown("[data-mail-disconnect-account]", () => onDisconnect?.(account));
  return host;
}

export function openDisconnectModal(account, { onConfirm }) {
  const host = modalHost("settings-modal-host");
  host.innerHTML = `<div class="modal-card" role="dialog" aria-modal="true" aria-label="Disconnect account">
    <div class="modal-head"><h2 class="modal-title">Disconnect ${escapeHtml(account.email || account.id)}?</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <div class="modal-body">
      <p><strong>What stops:</strong> reading, search, drafts and sending for this account. Pending send approvals are cancelled and never sent. Hutch asks the provider to revoke access where a revoke endpoint exists, and always removes the local keychain credential.</p>
      <p><strong>What stays:</strong> this account record and its drafts, summaries and receipts.</p>
      <p><strong>How to undo:</strong> choose Reconnect later; it reuses the same account record and existing drafts. You may need to approve access in the provider again.</p>
      <p class="modal-error" data-mail-modal-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-mail-close>Cancel</hutch-button>
        <hutch-button size="sm" variant="danger" data-mail-confirm-disconnect>Disconnect account</hutch-button>
      </div>
    </div>
  </div>`;
  document.body.appendChild(host);
  closeOnBackdrop(host);
  host.querySelector("[data-mail-confirm-disconnect]")?.addEventListener("click", async () => {
    try { const result = await onConfirm?.(); if (result !== false) host.remove(); else showError(host, new Error("Disconnect failed.")); }
    catch (error) { showError(host, error); }
  });
  return host;
}
