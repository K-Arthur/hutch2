import { escapeHtml } from "./util.js";
import { api } from "./state.js";

const SCOPE_KINDS = ["app", "path", "domain", "sender", "action_class"];

function modalHost(id) {
  document.getElementById(id)?.remove();
  const host = document.createElement("div");
  host.id = id;
  host.className = "modal-backdrop";
  return host;
}

function checkboxField(name, label, checked) {
  return `<label class="modal-field modal-check"><input type="checkbox" name="${name}"${
    checked ? " checked" : ""
  }><span>${escapeHtml(label)}</span></label>`;
}

export function openRuleEditModal(rule, { onSaved }) {
  const host = modalHost("settings-modal-host");
  const scope = rule.scope && typeof rule.scope === "object" ? rule.scope : {};
  const kind = scope.kind || "action_class";
  const value = scope.value || "";
  const options = SCOPE_KINDS.map(
    (item) => `<option value="${item}"${kind === item ? " selected" : ""}>${item}</option>`,
  ).join("");
  host.innerHTML = `<div class="modal-card" role="dialog" aria-modal="true" aria-label="Edit standing rule">
    <div class="modal-head">
      <h2 class="modal-title">Edit standing rule</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-rule-form>
      <div class="limit-row"><span>Action class</span><strong>${escapeHtml(rule.action_class || rule.action || rule.id)}</strong></div>
      <label class="modal-field"><span>Scope kind</span>
        <select name="scope_kind">${options}</select>
      </label>
      <label class="modal-field"><span>Scope value</span>
        <input type="text" name="scope_value" value="${escapeHtml(value)}" required>
      </label>
      <label class="modal-field"><span>Maximum uses</span>
        <input type="number" name="max_uses" min="1" max="1000" value="${escapeHtml(String(rule.max_uses || 1000))}">
      </label>
      <label class="modal-field"><span>Expires at (RFC 3339)</span>
        <input type="text" name="expires_at" value="${escapeHtml(rule.expires_at || "")}" spellcheck="false">
      </label>
      <p class="modal-error" data-modal-err hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" variant="primary" data-save-rule>Save rule</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); host.remove(); }
  });
  const form = host.querySelector("[data-rule-form]");
  const errEl = host.querySelector("[data-modal-err]");
  host.addEventListener("click", async (e) => {
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    if (!e.target.closest("[data-save-rule]")) return;
    const fd = new FormData(form);
    const patch = {
      scope_kind: String(fd.get("scope_kind") || kind),
      scope_value: String(fd.get("scope_value") || "").trim(),
      max_uses: Number(fd.get("max_uses") || rule.max_uses || 1000),
    };
    const expires = String(fd.get("expires_at") || "").trim();
    if (expires) patch.expires_at = expires;
    try {
      await api.standingRuleEdit(rule.id, patch);
      host.remove();
      onSaved?.();
    } catch (err) {
      errEl.hidden = false;
      errEl.textContent = err?.message || String(err);
    }
  });
}

function telegramFields(cur) {
  return `${checkboxField("enabled", "Enable Telegram channel", cur.enabled)}
    <label class="modal-field"><span>Paired Telegram user ID (numeric)</span>
      <input type="text" name="paired_user_id" value="${escapeHtml(cur.paired_user_id || "")}" inputmode="numeric" placeholder="123456789">
      <small>Only messages from this account are accepted. A reply can never approve anything.</small>
    </label>
    <label class="modal-field"><span>Bot token (stored in OS keychain)</span>
      <input type="password" name="token" autocomplete="off" placeholder="${
        cur.token_in_keychain ? "Token saved in keychain — leave blank to keep" : "123456:ABC-DEF..."
      }">
      <small>Keychain reference: <code>${escapeHtml(cur.credential_ref || "keychain:hutch/telegram/bot-token")}</code></small>
    </label>
    <label class="modal-field"><span>Telegram API base URL</span>
      <input type="text" name="api_base_url" value="${escapeHtml(cur.api_base_url || "https://api.telegram.org")}" spellcheck="false">
    </label>`;
}

function emailFields(cur) {
  return `${checkboxField("enabled", "Enable Email channel", cur.enabled)}
    <div class="modal-grid">
      <label class="modal-field"><span>IMAP host</span>
        <input type="text" name="imap_host" value="${escapeHtml(cur.imap_host || "")}" placeholder="imap.example.com"></label>
      <label class="modal-field"><span>IMAP port</span>
        <input type="number" name="imap_port" value="${escapeHtml(String(cur.imap_port || 993))}" min="1" max="65535"></label>
      <label class="modal-field"><span>Folder</span>
        <input type="text" name="folder" value="${escapeHtml(cur.folder || "INBOX")}"></label>
      <label class="modal-field"><span>Username</span>
        <input type="text" name="username" value="${escapeHtml(cur.username || "")}" spellcheck="false"></label>
    </div>
    ${checkboxField("imap_tls", "Use TLS for IMAP", cur.imap_tls !== false)}
    <label class="modal-field"><span>Mailbox password (stored in OS keychain)</span>
      <input type="password" name="password" autocomplete="off" placeholder="${
        cur.password_in_keychain ? "Password saved in keychain — leave blank to keep" : "Mailbox or app password"
      }">
      <small>Keychain reference: <code>${escapeHtml(cur.password_ref || "keychain:hutch/email/password")}</code></small>
    </label>
    <label class="modal-field"><span>Paired address (only mail from this address can start work)</span>
      <input type="email" name="paired_address" value="${escapeHtml(cur.paired_address || "")}" placeholder="you@example.com"></label>
    <div class="modal-grid">
      <label class="modal-field"><span>SMTP host (optional)</span>
        <input type="text" name="smtp_host" value="${escapeHtml(cur.smtp_host || "")}" placeholder="smtp.example.com"></label>
      <label class="modal-field"><span>SMTP port</span>
        <input type="number" name="smtp_port" value="${escapeHtml(String(cur.smtp_port || 465))}" min="1" max="65535"></label>
      <label class="modal-field"><span>From address (optional)</span>
        <input type="email" name="from_address" value="${escapeHtml(cur.from_address || "")}"></label>
      <label class="modal-field"><span>Subject marker (optional)</span>
        <input type="text" name="subject_marker" value="${escapeHtml(cur.subject_marker || "")}"></label>
    </div>
    ${checkboxField("smtp_tls", "Use TLS for SMTP", cur.smtp_tls !== false)}`;
}

function channelPayload(kind, form, isTg) {
  const fd = new FormData(form);
  const text = (key) => String(fd.get(key) || "").trim();
  if (isTg) {
    return {
      kind: "telegram",
      enabled: Boolean(form.elements.enabled?.checked),
      paired_user_id: text("paired_user_id"),
      token: text("token"),
      api_base_url: text("api_base_url"),
    };
  }
  return {
    kind: "email",
    enabled: Boolean(form.elements.enabled?.checked),
    imap_host: text("imap_host"),
    imap_port: Number(text("imap_port") || 993),
    imap_tls: Boolean(form.elements.imap_tls?.checked),
    folder: text("folder") || "INBOX",
    username: text("username"),
    password: text("password"),
    paired_address: text("paired_address"),
    smtp_host: text("smtp_host"),
    smtp_port: Number(text("smtp_port") || 465),
    smtp_tls: Boolean(form.elements.smtp_tls?.checked),
    from_address: text("from_address"),
    subject_marker: text("subject_marker"),
  };
}

export function openChannelModal(kind, channels, { onSaved }) {
  const host = modalHost("settings-modal-host");
  const isTg = kind === "telegram";
  const cur = (isTg ? channels?.telegram : channels?.email) || {};
  const fields = isTg ? telegramFields(cur) : emailFields(cur);
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Configure ${escapeHtml(kind)}">
    <div class="modal-head">
      <h2 class="modal-title">${isTg ? "Configure Telegram" : "Configure Email"}</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-channel-form>
      ${fields}
      <p class="modal-note">Saving writes the daemon's channel config and keeps secret values in the OS keychain. Restart Hutch for the worker to pick up the change.</p>
      <p class="modal-error" data-modal-err hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" variant="primary" data-save-channel>Save channel</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  const form = host.querySelector("[data-channel-form]");
  const errEl = host.querySelector("[data-modal-err]");
  host.addEventListener("click", async (e) => {
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    if (!e.target.closest("[data-save-channel]")) return;
    try {
      await api.channelSave(channelPayload(kind, form, isTg));
      host.remove();
      onSaved?.();
    } catch (err) {
      errEl.hidden = false;
      errEl.textContent = err?.message || String(err);
    }
  });
}
