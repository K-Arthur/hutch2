import { escapeHtml } from "./util.js";

function modalHost(id) {
  document.getElementById(id)?.remove();
  const host = document.createElement("div");
  host.id = id;
  host.className = "modal-backdrop";
  return host;
}

function splitList(value) {
  return String(value || "")
    .split(/[\n,]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function initialValues(accounts, draft, prefill) {
  const connected = accounts.filter((account) => account.status !== "disconnected");
  const preferred = draft?.account_id || prefill.account_id || accounts.find((item) => item.is_default)?.id || connected[0]?.id || "";
  return {
    account_id: preferred,
    from: draft?.from || prefill.from || "",
    to: (draft?.to || prefill.to || []).join(", "),
    cc: (draft?.cc || prefill.cc || []).join(", "),
    bcc: (draft?.bcc || prefill.bcc || []).join(", "),
    subject: draft?.subject || prefill.subject || "",
    body: draft?.body || prefill.body || "",
    attachments: (draft?.attachments || []).map((item) => item.name || item).join("\n"),
    in_reply_to: draft?.in_reply_to || prefill.in_reply_to || "",
    references: draft?.references || prefill.references || [],
    thread_id: draft?.thread_id || prefill.thread_id || "",
    intent: draft?.intent || prefill.intent || "",
  };
}

function accountOptions(accounts, selected) {
  return accounts.map((account) => {
    const label = `${account.display_name || account.email || account.id} · ${account.provider_label || account.provider}`;
    const disabled = ["disconnected", "expired", "permission_denied", "checking"].includes(account.status) && account.id !== selected;
    const suffix = account.status === "connected" ? "" : ` (${String(account.status || "").replace("_", " ")})`;
    return `<option value="${escapeHtml(account.id)}"${account.id === selected ? " selected" : ""}${disabled ? " disabled" : ""}>${escapeHtml(label + suffix)}</option>`;
  }).join("");
}

function field(label, name, value, options = {}) {
  const tag = options.multiline
    ? `<textarea name="${name}" rows="${options.rows || 4}"${options.required ? " required" : ""}>${escapeHtml(value || "")}</textarea>`
    : `<input type="${options.type || "text"}" name="${name}" value="${escapeHtml(value || "")}"${options.required ? " required" : ""}${options.placeholder ? ` placeholder="${escapeHtml(options.placeholder)}"` : ""}>`;
  return `<label class="modal-field"><span>${escapeHtml(label)}</span>${tag}${options.hint ? `<small>${escapeHtml(options.hint)}</small>` : ""}</label>`;
}

export function openComposeModal({ api, accounts = [], draft = null, prefill = {}, onSaved, onRequested }) {
  const host = modalHost("mail-compose-host");
  const values = initialValues(accounts, draft, prefill);
  const title = draft ? "Edit draft" : prefill.in_reply_to ? "Reply" : "New email";
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${escapeHtml(title)}">
    <div class="modal-head"><h2 class="modal-title">${escapeHtml(title)}</h2>
      <button type="button" class="modal-close" data-mail-close aria-label="Close">×</button></div>
    <form class="modal-body mail-compose" data-mail-compose-form>
      <label class="modal-field"><span>From account</span>
        <select name="account_id" data-mail-compose-account>${accountOptions(accounts, values.account_id)}</select>
        <small>Change account chooses the sending mailbox. Expired and disconnected accounts are disabled until reconnected.</small>
      </label>
      ${field("From address (verified send-as, optional)", "from", values.from, { placeholder: "Defaults to the account address", hint: "Aliases must be verified at the provider." })}
      ${field("To", "to", values.to, { placeholder: "dana@example.com, Priya <priya@example.com>" })}
      <div class="modal-grid">
        ${field("Cc", "cc", values.cc)}
        ${field("Bcc", "bcc", values.bcc)}
      </div>
      ${field("Subject", "subject", values.subject, { required: true })}
      ${field("Message", "body", values.body, { multiline: true, rows: 8 })}
      ${field("Attachments (workspace file paths, one per line)", "attachments", values.attachments, { multiline: true, rows: 2, hint: "Copied and hashed when the draft is saved; the approval shows names, sizes and sha256." })}
      ${field("Intent for this message", "intent", values.intent, { hint: "Shown to the intent checker and policy layer." })}
      <p class="modal-note" data-mail-compose-note>Sending always parks for explicit approval with the exact recipients, subject, content and attachments. Saving a draft never sends. Nothing leaves this computer until you approve once.</p>
      <p class="modal-error" data-mail-compose-error hidden></p>
      <div class="modal-foot">
        <hutch-button size="sm" variant="ghost" data-mail-close>Cancel</hutch-button>
        <hutch-button size="sm" variant="secondary" data-mail-save-draft>Save draft</hutch-button>
        <hutch-button size="sm" variant="primary" data-mail-review-send>Review &amp; send</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  const form = host.querySelector("[data-mail-compose-form]");
  const errorEl = host.querySelector("[data-mail-compose-error]");
  const noteEl = host.querySelector("[data-mail-compose-note]");
  const close = () => host.remove();
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest("[data-mail-close]")) { event.preventDefault(); close(); }
  });
  host.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); close(); } });
  const payload = () => {
    const fd = new FormData(form);
    const text = (key) => String(fd.get(key) || "").trim();
    return {
      account_id: text("account_id"),
      from: text("from") || undefined,
      to: splitList(text("to")),
      cc: splitList(text("cc")),
      bcc: splitList(text("bcc")),
      subject: text("subject"),
      body: String(fd.get("body") || ""),
      attachments: splitList(String(fd.get("attachments") || "")),
      in_reply_to: values.in_reply_to || undefined,
      references: values.references,
      thread_id: values.thread_id || undefined,
      intent: text("intent") || undefined,
    };
  };
  const save = async () => {
    const body = payload();
    for (const key of Object.keys(body)) if (body[key] === undefined) delete body[key];
    return draft ? api.mailDraftUpdate(draft.id, body) : api.mailDraftCreate(body);
  };
  const showError = (error) => { errorEl.hidden = false; errorEl.textContent = error?.message || String(error); };
  host.querySelector("[data-mail-save-draft]")?.addEventListener("click", async (event) => {
    event.preventDefault();
    errorEl.hidden = true;
    try { const saved = await save(); await onSaved?.(saved); close(); } catch (error) { showError(error); }
  });
  host.querySelector("[data-mail-review-send]")?.addEventListener("click", async (event) => {
    event.preventDefault();
    errorEl.hidden = true;
    try {
      const saved = await save();
      const requested = await api.mailDraftRequestSend(saved.id);
      const approval = requested.approval_id || requested.approval?.id;
      noteEl.hidden = false;
      noteEl.textContent = approval
        ? `Waiting for your approval (${approval}). Review it in the approval dock or Approvals; nothing is sent until you approve once.`
        : "The send request is pending your approval; nothing is sent yet.";
      await onRequested?.(requested);
      close();
    } catch (error) { showError(error); }
  });
  return host;
}
