import { openComposeModal } from "./mail-compose.js";
import { renderMailCard } from "./views/mail-card.js";

function parseOutput(payload) {
  const raw = payload?.result?.output;
  if (typeof raw !== "string" || !raw.trim()) return null;
  try { return JSON.parse(raw); } catch { return null; }
}

function deriveModel(records) {
  const model = { threads: [], thread: null, draft: null, sentMessage: null, notice: "" };
  for (const record of records || []) {
    if (record?.type !== "tool.executed") continue;
    const payload = record.payload || {};
    if (payload.status !== "completed") continue;
    const name = payload.tool_name || "";
    const out = parseOutput(payload);
    if (!out) continue;
    if (name === "hutch.mail_search" && Array.isArray(out.threads)) {
      model.threads = out.threads;
    } else if (name === "hutch.mail_read" && out.thread) {
      model.thread = out.thread;
    } else if ((name === "hutch.mail_draft_create" || name === "hutch.mail_draft_update") && out.id) {
      model.draft = out;
    } else if (name === "hutch.mail_send" && out.sent) {
      model.sentMessage = out;
      model.draft = null;
    }
  }
  return model;
}

function threadKey(thread) {
  return `${thread.account_id}:${thread.thread_id}`;
}

function messagePrefill(thread, message, accountId) {
  const subject = thread.subject || "";
  const refs = Array.isArray(message.references) ? [...message.references] : [];
  if (message.message_id && !refs.includes(message.message_id)) refs.push(message.message_id);
  return {
    account_id: accountId,
    to: message.from ? [message.from] : [],
    cc: [],
    bcc: [],
    subject: /^re:/i.test(subject) ? subject : `Re: ${subject}`,
    body: "",
    in_reply_to: message.message_id || "",
    references: refs,
    thread_id: thread.thread_id || "",
    intent: `Reply to ${message.from || "the sender"} about ${subject || "their email"}`,
  };
}

export function bindMailCard(main, ctx, host) {
  const slot = main.querySelector("[data-mail-slot]");
  if (!slot) return null;
  const api = ctx.api;
  const memory = (ctx.state.mailCards ||= { accounts: [], accountsLoaded: false, ui: { archived: new Set(), lastAction: null }, model: { threads: [], thread: null, draft: null, sentMessage: null, notice: "" } });
  memory.ui.archived = memory.ui.archived || new Set();
  let disposed = false;

  async function ensureAccounts() {
    if (memory.accountsLoaded) return memory.accounts;
    try {
      const reply = await api.mailAccounts();
      memory.accounts = Array.isArray(reply?.accounts) ? reply.accounts : [];
    } catch {
      memory.accounts = [];
    }
    memory.accountsLoaded = true;
    return memory.accounts;
  }

  function paint() {
    if (disposed) return;
    slot.innerHTML = renderMailCard(memory.model, { accounts: memory.accounts, archived: memory.ui.archived, lastAction: memory.ui.lastAction });
  }

  function showNotice(text) {
    memory.model.notice = text;
    paint();
  }

  async function loadThread(accountId, threadId, folder) {
    const reply = await api.mailThread(accountId, threadId, folder || null);
    memory.model.thread = reply.thread || reply;
    return memory.model.thread;
  }

  async function replyAction(accountId, threadId, folder) {
    const thread = await loadThread(accountId, threadId, folder);
    const messages = thread.messages || [];
    const message = messages[messages.length - 1];
    if (!message) throw new Error("This thread has no message to reply to.");
    openComposeModal({
      api,
      accounts: memory.accounts,
      prefill: messagePrefill(thread, message, accountId),
      onSaved: (saved) => { memory.model.draft = saved; memory.model.notice = `Saved draft ${saved.id}.`; paint(); },
      onRequested: async (requested) => {
        memory.model.draft = requested.draft || savedDraft(requested);
        memory.model.notice = `Waiting for your approval (${requested.approval_id}). Review it in the dock; nothing was sent until you approve once.`;
        paint();
        await ctx.refreshAll?.();
      },
    });
  }

  function savedDraft(requested) {
    return requested?.draft || memory.model.draft;
  }

  async function archiveAction(accountId, threadId, folder) {
    const payload = { account_id: accountId, action: "archive", thread_id: threadId };
    if (folder) payload.folder = folder;
    const result = await api.mailAction(payload);
    memory.ui.archived.add(`${accountId}:${threadId}`);
    memory.ui.lastAction = { id: result.action_id, text: `Archived ${(result.affected || []).length} item(s). Undo is available until ${result.expires_at || "the undo window ends"}.` };
    memory.model.notice = "";
    paint();
  }

  async function undoAction(actionId) {
    const result = await api.mailActionUndo(actionId);
    memory.ui.lastAction = null;
    memory.model.notice = `Undid the mailbox action (${(result.affected || []).length} item(s) restored).`;
    paint();
  }

  async function reviewSend(draftId) {
    const requested = await api.mailDraftRequestSend(draftId);
    memory.model.draft = requested.draft || memory.model.draft;
    memory.model.notice = `Waiting for your approval (${requested.approval_id}). Review the From account, recipients, subject, body and attachments in the approval dock; nothing sends until you approve once.`;
    paint();
    await ctx.refreshAll?.();
  }

  async function editDraft(draft) {
    openComposeModal({
      api,
      accounts: memory.accounts,
      draft,
      onSaved: (saved) => { memory.model.draft = saved; memory.model.notice = `Updated draft ${saved.id}.`; paint(); },
      onRequested: async (requested) => {
        memory.model.draft = requested.draft || memory.model.draft;
        memory.model.notice = `Waiting for your approval (${requested.approval_id}).`;
        paint();
        await ctx.refreshAll?.();
      },
    });
  }

  async function handleClick(event) {
    const node = event.target?.closest?.("button, [data-mail-thread]");
    if (!node) return;
    try {
      if (node.dataset.mailUndo) {
        await undoAction(node.dataset.mailUndo);
      } else if (node.dataset.mailRead) {
        await loadThread(node.dataset.account, node.dataset.thread, node.dataset.folder);
        memory.model.notice = "";
        paint();
      } else if (node.dataset.mailReply) {
        await replyAction(node.dataset.account, node.dataset.thread, node.dataset.folder);
      } else if (node.dataset.mailArchive) {
        await archiveAction(node.dataset.account, node.dataset.thread, node.dataset.folder);
      } else if (node.dataset.mailEditDraft) {
        if (memory.model.draft?.id === node.dataset.mailEditDraft) await editDraft(memory.model.draft);
      } else if (node.dataset.mailReviewSend) {
        await reviewSend(node.dataset.mailReviewSend);
      }
    } catch (error) {
      memory.model.notice = error?.message || String(error);
      paint();
    }
  }

  slot.addEventListener("click", handleClick);

  async function update() {
    await ensureAccounts();
    if (disposed) return;
    const next = deriveModel(host.getRecords());
    const previousNotice = memory.model.notice;
    memory.model = { ...next, notice: next.notice || previousNotice };
    if (next.sentMessage) memory.ui.lastAction = null;
    paint();
  }

  function dispose() {
    disposed = true;
    slot.removeEventListener("click", handleClick);
  }

  update().catch((error) => ctx.showError?.(error));
  return { update, dispose };
}
