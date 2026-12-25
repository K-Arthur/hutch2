import { escapeHtml } from "./util.js";

const e = escapeHtml;
const HOST = "data-creator-acct-modal";

export function closeCreatorModal() {
  document.querySelector(`[${HOST}]`)?.remove();
}

/** A small form dialog. `onSubmit(FormData)` may throw; its message is shown in the dialog. */
export function openFormModal({ title, intro = "", fields, submitLabel, onSubmit, extraFoot = "" }) {
  closeCreatorModal();
  const host = document.createElement("div");
  host.className = "modal-backdrop";
  host.setAttribute(HOST, "true");
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${e(title)}">
    <div class="modal-head">
      <h2 class="modal-title">${e(title)}</h2>
      <button type="button" class="modal-close" data-close aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-form>
      ${intro ? `<p class="settings-hint">${intro}</p>` : ""}
      ${fields}
      <p class="modal-error" data-error hidden></p>
      <div class="modal-foot">
        ${extraFoot}
        <hutch-button kind="ghost" size="sm" type="button" data-close>Cancel</hutch-button>
        <hutch-button kind="primary" size="sm" type="submit">${e(submitLabel)}</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeCreatorModal();
    }
  });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest?.("[data-close]")) closeCreatorModal();
  });
  host.querySelector("[data-form]")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    const errEl = host.querySelector("[data-error]");
    try {
      await onSubmit(new FormData(event.target), host);
    } catch (error) {
      if (errEl) {
        errEl.hidden = false;
        errEl.textContent = error?.message || String(error);
      }
    }
  });
  host.querySelector("input,select")?.focus();
  return host;
}

const secret = (name, label, hint) =>
  `<label class="modal-field"><span>${e(label)}</span><input type="password" name="${name}" autocomplete="off" spellcheck="false" placeholder="${e(hint)}"></label>`;

/** Client ID and secret of the user's own OAuth app. The secret is write-only. */
export function openAppModal(platform, app, { label, onSave, onRemove }) {
  const have = Boolean(app?.configured);
  const keep = have ? "leave blank to keep the saved value" : "";
  const port = app?.redirect_port ? ` value="${e(String(app.redirect_port))}"` : "";
  const fields = `
    <label class="modal-field"><span>Client ID</span><input type="text" name="client_id" autocomplete="off" spellcheck="false" placeholder="${e(have ? app.client_id_masked || "" : "")}${have ? ` · ${keep}` : ""}"></label>
    ${secret("client_secret", "Client secret (stored only in the OS keychain)", keep)}
    <label class="modal-field"><span>Redirect port (optional)</span><input type="number" name="redirect_port" min="1024" max="65535"${port} placeholder="any free port"></label>
    <p class="settings-hint">In the ${e(label)} developer console, add the redirect URI <span class="studio-mono">${e(app?.redirect_uri || "http://127.0.0.1:<port>/callback")}</span>. Some providers only accept a fixed port, so set one here to match.</p>`;
  const remove = have ? `<hutch-button kind="danger" size="sm" type="button" data-remove-app>Remove credentials</hutch-button>` : "";
  const host = openFormModal({
    title: `${label} OAuth app`,
    fields,
    submitLabel: "Save credentials",
    extraFoot: remove,
    onSubmit: async (data) => {
      const payload = {};
      const id = String(data.get("client_id") || "").trim();
      const sec = String(data.get("client_secret") || "").trim();
      const portText = String(data.get("redirect_port") || "").trim();
      if (id) payload.client_id = id;
      if (sec) payload.client_secret = sec;
      if (portText) payload.redirect_port = Number(portText);
      await onSave(payload);
      closeCreatorModal();
    },
  });
  host.querySelector("[data-remove-app]")?.addEventListener("click", async () => {
    try {
      await onRemove();
      closeCreatorModal();
    } catch (error) {
      const errEl = host.querySelector("[data-error]");
      if (errEl) {
        errEl.hidden = false;
        errEl.textContent = error?.message || String(error);
      }
    }
  });
}

/** Access key pair for the user's staging bucket. Write-only. */
export function openStagingKeyModal({ onSave }) {
  openFormModal({
    title: "Staging bucket access key",
    intro: "Hutch stores this key only in the OS keychain. Use a key that can write, read and delete objects in the staging bucket and nothing else.",
    fields: `<label class="modal-field"><span>Access key ID</span><input type="text" name="access_key_id" autocomplete="off" spellcheck="false" required></label>
      ${secret("secret_access_key", "Secret access key", "")}`,
    submitLabel: "Save key",
    onSubmit: async (data) => {
      await onSave({
        access_key_id: String(data.get("access_key_id") || "").trim(),
        secret_access_key: String(data.get("secret_access_key") || "").trim(),
      });
      closeCreatorModal();
    },
  });
}

/** Paste a token for a platform without OAuth sign-in (X, LinkedIn, Bluesky dry-run accounts). */
export function openTokenModal({ onSave }) {
  openFormModal({
    title: "Connect social account",
    intro: "YouTube, Instagram and TikTok connect with OAuth from their cards. Use this form for other platforms or to paste an existing token.",
    fields: `<label class="modal-field"><span>Platform</span>
        <select name="platform">
          <option value="youtube">YouTube</option><option value="instagram">Instagram</option><option value="tiktok">TikTok</option>
          <option value="x">X</option><option value="linkedin">LinkedIn</option><option value="bluesky">Bluesky</option>
        </select></label>
      <label class="modal-field"><span>Account id</span><input type="text" name="account_id" required placeholder="acct_yt_1"></label>
      <label class="modal-field"><span>Label</span><input type="text" name="label" placeholder="Main channel"></label>
      <label class="modal-field"><span>Handle</span><input type="text" name="handle" placeholder="@hutchstudio"></label>
      ${secret("access_token", "Access token (stored only in OS keychain)", "")}
      ${secret("refresh_token", "Refresh token (optional)", "")}`,
    submitLabel: "Save account",
    onSubmit: async (fd) => {
      const payload = {
        platform: String(fd.get("platform") || "youtube"),
        account_id: String(fd.get("account_id") || "").trim(),
        label: String(fd.get("label") || "").trim() || undefined,
        handle: String(fd.get("handle") || "").trim() || undefined,
      };
      const access = String(fd.get("access_token") || "").trim();
      const refresh = String(fd.get("refresh_token") || "").trim();
      if (access) payload.tokens = { access_token: access, refresh_token: refresh || undefined, expires_in: 3600 };
      await onSave(payload);
      closeCreatorModal();
    },
  });
}
