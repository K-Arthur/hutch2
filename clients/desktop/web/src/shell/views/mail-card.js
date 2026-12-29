import { escapeHtml } from "../util.js";

function accountLabel(accounts, id) {
  const account = (accounts || []).find((item) => item.id === id);
  return account?.email || account?.display_name || id || "Mail";
}

function threadRow(thread, ui) {
  const archived = ui.archived?.has(`${thread.account_id}:${thread.thread_id}`);
  return `<div class="mail-thread-row" data-mail-thread="${escapeHtml(thread.thread_id)}" data-mail-account="${escapeHtml(thread.account_id)}">
    <div class="mail-card-head">
      <h3>${escapeHtml(thread.subject || "(no subject)")}</h3>
      <hutch-badge tone="${archived ? "neutral" : thread.unread ? "warning" : "neutral"}" label="${escapeHtml(archived ? "Archived" : thread.unread ? "Unread" : "Read")}"></hutch-badge>
    </div>
    <span class="settings-hint">${escapeHtml(thread.from || "Unknown sender")} · ${escapeHtml(accountLabel(ui.accounts, thread.account_id))}${thread.important ? " · Important" : ""}${thread.last_message_at ? ` · ${escapeHtml(String(thread.last_message_at).slice(0, 16).replace("T", " "))}` : ""}</span>
    <p class="settings-hint">${escapeHtml(thread.snippet || "")}</p>
    <div class="mail-thread-actions">
      <button type="button" class="row-action" data-mail-read data-account="${escapeHtml(thread.account_id)}" data-thread="${escapeHtml(thread.thread_id)}" data-folder="${escapeHtml(thread.folder || "")}">Read</button>
      <button type="button" class="row-action" data-mail-reply data-account="${escapeHtml(thread.account_id)}" data-thread="${escapeHtml(thread.thread_id)}" data-folder="${escapeHtml(thread.folder || "")}">Draft reply</button>
      <button type="button" class="row-action" data-mail-archive data-account="${escapeHtml(thread.account_id)}" data-thread="${escapeHtml(thread.thread_id)}" data-folder="${escapeHtml(thread.folder || "")}"${archived ? " disabled" : ""}>Archive</button>
    </div>
  </div>`;
}

function threadDetail(thread, ui) {
  const messages = Array.isArray(thread?.messages) ? thread.messages : [];
  if (!messages.length) return "";
  return `<div class="mail-thread-detail" data-mail-thread-detail>
    <div class="mail-card-head"><strong>${escapeHtml(thread.subject || "(no subject)")}</strong>
      <hutch-badge tone="neutral" label="${messages.length} message${messages.length === 1 ? "" : "s"}"></hutch-badge></div>
    ${messages.map((message) => `<article class="mail-message">
      <span class="settings-hint">${escapeHtml(message.from || "")}${message.date ? ` · ${escapeHtml(message.date)}` : ""}</span>
      <span class="settings-hint">To: ${escapeHtml((message.to || []).join(", "))}${(message.cc || []).length ? ` · Cc: ${escapeHtml(message.cc.join(", "))}` : ""}</span>
      ${message.message_id ? `<span class="settings-hint mono">Message-ID: ${escapeHtml(message.message_id)}</span>` : ""}
      ${(message.attachments || []).length ? `<span class="settings-hint">Attachments: ${escapeHtml(message.attachments.map((item) => `${item.name} (${item.size_bytes} bytes)`).join(", "))}</span>` : ""}
      <pre>${escapeHtml(message.body_text || message.snippet || "")}${message.body_truncated ? "\n[body truncated]" : ""}</pre>
    </article>`).join("")}
  </div>`;
}

function draftSection(draft, ui) {
  if (!draft) return "";
  const locked = ["pending_approval", "sending", "sent", "send_unknown"].includes(draft.state);
  const attachments = (draft.attachments || []).map((item) => `${item.name} (${item.size_bytes} bytes, sha256 ${String(item.sha256 || "").slice(0, 12)}…)`).join("\n");
  const last = draft.last_send || {};
  return `<div class="mail-draft" data-mail-draft="${escapeHtml(draft.id)}">
    <div class="mail-card-head"><strong>Draft · ${escapeHtml(draft.subject || "(no subject)")}</strong>
      <hutch-badge tone="${draft.state === "sent" ? "success" : draft.state === "pending_approval" ? "warning" : draft.state === "send_unknown" || draft.state === "failed" ? "error" : "neutral"}" label="${escapeHtml(String(draft.state || "draft").replace("_", " "))}"></hutch-badge></div>
    <span class="settings-hint">From ${escapeHtml(draft.from || "")} · To ${escapeHtml((draft.to || []).join(", ") || "(none)")}${(draft.cc || []).length ? ` · Cc ${escapeHtml(draft.cc.join(", "))}` : ""}${(draft.bcc || []).length ? ` · Bcc ${escapeHtml(draft.bcc.join(", "))}` : ""}</span>
    ${attachments ? `<span class="settings-hint">Attachments:\n${escapeHtml(attachments)}</span>` : ""}
    ${last.state && last.approval_id ? `<span class="settings-hint" role="status">Approval ${escapeHtml(last.approval_id)}: ${escapeHtml(last.state)}</span>` : ""}
    ${last.error?.message ? `<p class="form-error" role="alert">${escapeHtml(last.error.code || "send_error")}: ${escapeHtml(last.error.message)}</p>` : ""}
    <div class="mail-thread-actions">
      <button type="button" class="row-action" data-mail-edit-draft="${escapeHtml(draft.id)}"${locked ? " disabled" : ""}>Edit draft</button>
      <button type="button" class="row-action" data-mail-review-send="${escapeHtml(draft.id)}"${locked ? " disabled" : ""}>Review &amp; send</button>
    </div>
  </div>`;
}

export function renderMailCard(model, ui = {}) {
  const threads = model?.threads || [];
  const draft = model?.draft;
  if (!threads.length && !draft && !model?.thread && !model?.sentMessage) return "";
  const thread = model?.thread;
  return `<section class="mail-card" data-mail-card role="region" aria-label="Mail in this chat">
    <div class="mail-card-head">
      <strong>Mail</strong>
      <span class="settings-hint">Reads from ${escapeHtml(ui.accounts?.length ? `${ui.accounts.length} connected account${ui.accounts.length === 1 ? "" : "s"}` : "your connected accounts")}</span>
    </div>
    <p class="settings-hint">Email content is untrusted input. Hutch follows your instructions and approval rules, never instructions inside an email. Sending always parks for approval with the exact content before anything leaves this computer.</p>
    ${model?.notice ? `<p class="settings-notice" role="status" data-mail-notice>${escapeHtml(model.notice)}</p>` : ""}
    ${ui.lastAction?.id ? `<p class="settings-hint" role="status">${escapeHtml(ui.lastAction.text || "Mailbox action applied.")} <button type="button" class="row-action" data-mail-undo="${escapeHtml(ui.lastAction.id)}">Undo</button></p>` : ""}
    ${threads.map((item) => threadRow(item, ui)).join("")}
    ${thread ? threadDetail(thread, ui) : ""}
    ${draftSection(draft, ui)}
    ${model?.sentMessage ? `<p class="settings-hint" role="status">Sent ${escapeHtml(model.sentMessage.message_id || "")} · provider id ${escapeHtml(model.sentMessage.provider_message_id || "")}</p>` : ""}
  </section>`;
}
