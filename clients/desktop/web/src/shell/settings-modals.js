import { escapeHtml } from "./util.js";
import { api } from "./state.js";

export function openRuleEditModal(rule, { onSaved }) {
  document.getElementById("settings-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "settings-modal-host";
  host.className = "modal-backdrop";
  const label = rule.label || rule.action || rule.id;
  const effect = rule.effect || "allow";
  host.innerHTML = `<div class="modal-card" role="dialog" aria-modal="true" aria-label="Edit standing rule">
    <div class="modal-head">
      <h2 class="modal-title">Edit standing rule</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-rule-form>
      <div class="limit-row"><span>Action</span><strong>${escapeHtml(label)}</strong></div>
      <label class="modal-field"><span>Effect</span>
        <select name="effect">
          <option value="allow"${effect === "allow" ? " selected" : ""}>Always allow</option>
          <option value="ask"${effect === "ask" ? " selected" : ""}>Ask every time</option>
          <option value="never"${effect === "never" ? " selected" : ""}>Never</option>
        </select>
      </label>
      <p class="modal-error" data-modal-err hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" variant="primary" data-save-rule>Save rule</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  const form = host.querySelector("[data-rule-form]");
  const errEl = host.querySelector("[data-modal-err]");
  host.addEventListener("click", async (e) => {
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    if (e.target.closest("[data-save-rule]")) {
      try {
        await api.standingRuleEdit(rule.id, { effect: form.elements.effect.value });
        host.remove();
        onSaved?.();
      } catch (err) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
    }
  });
}

export function openChannelModal(kind, channels, { onSaved }) {
  document.getElementById("settings-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "settings-modal-host";
  host.className = "modal-backdrop";
  const isTg = kind === "telegram";
  const cur = (isTg ? channels?.telegram : channels?.email) || {};
  const allowedList = (isTg ? cur.allowed_accounts : cur.allowed_senders) || [];

  const fields = isTg
    ? `<label class="modal-field"><span>Enable Telegram channel</span>
        <input type="checkbox" name="enabled"${cur.enabled ? " checked" : ""}>
      </label>
      <label class="modal-field"><span>Bot token (stored in OS keychain)</span>
        <input type="password" name="token" placeholder="${cur.token_in_keychain ? "Token saved in keychain — leave blank to keep" : "123456:ABC-DEF..."}" autocomplete="off">
      </label>
      <label class="modal-field"><span>Bot username</span>
        <input type="text" name="bot_username" value="${escapeHtml(cur.bot_username || "")}" placeholder="my_hutch_bot">
      </label>
      <label class="modal-field"><span>Allowed Telegram usernames (comma-separated)</span>
        <input type="text" name="allowed" value="${escapeHtml(allowedList.join(", "))}" placeholder="alice, bob">
      </label>`
    : `<label class="modal-field"><span>Enable Email channel</span>
        <input type="checkbox" name="enabled"${cur.enabled ? " checked" : ""}>
      </label>
      <label class="modal-field"><span>Workspace email address</span>
        <input type="email" name="address" value="${escapeHtml(cur.address || "")}" placeholder="hutch@example.com">
      </label>
      <label class="modal-field"><span>Allowed sender addresses (comma-separated)</span>
        <input type="text" name="allowed" value="${escapeHtml(allowedList.join(", "))}" placeholder="you@example.com">
      </label>`;

  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Configure ${escapeHtml(kind)}">
    <div class="modal-head">
      <h2 class="modal-title">${isTg ? "Configure Telegram" : "Configure Email"}</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-channel-form>
      ${fields}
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
    if (e.target.closest("[data-save-channel]")) {
      const fd = new FormData(form);
      const allowed = String(fd.get("allowed") || "")
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const payload = isTg
        ? {
            kind: "telegram",
            enabled: Boolean(form.elements.enabled?.checked),
            token: String(fd.get("token") || "").trim(),
            bot_username: String(fd.get("bot_username") || "").trim().replace(/^@/, ""),
            allowed_accounts: allowed,
          }
        : {
            kind: "email",
            enabled: Boolean(form.elements.enabled?.checked),
            address: String(fd.get("address") || "").trim(),
            allowed_senders: allowed,
          };
      try {
        await api.channelSave(payload);
        host.remove();
        onSaved?.();
      } catch (err) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
    }
  });
}
