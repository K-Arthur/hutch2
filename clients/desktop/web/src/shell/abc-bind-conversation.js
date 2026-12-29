// Bindings for the Conversations index and one conversation: posting,
// @mentions, stopping, members, hand-off, archive, and live records from
// the event stream. A dropped stream resumes from the last conv_seq seen,
// and records are applied by conv_seq so a repeat or late one changes nothing.
import { abcClient, newKey, problemText } from "./abc-api.js";
import { openDialog } from "./abc-dialog.js";
import { renderConversationRows, newConversationForm } from "./views/conversations.js";
import { renderMessage, renderTurns } from "./views/conversation.js";
import { escapeHtml as esc } from "../util.js";
import { bindMentions } from "./abc-mentions.js";

let unlisten = null;

export function stopWatching(api) {
  if (typeof unlisten === "function") unlisten();
  unlisten = null;
  api?.conversationUnwatch?.().catch(() => {});
}

function fail(error) {
  const wrapped = new Error(problemText(error));
  wrapped.userText = problemText(error);
  return wrapped;
}

export function bindConversations(main, ctx) {
  const client = abcClient(ctx.api);
  const list = main.querySelector("[data-conversation-list]");
  let kind = "all";
  let archived = false;
  let query = "";
  const moreSlot = main.querySelector("[data-conversation-more]");
  const showMore = (next) => {
    if (!moreSlot) return;
    moreSlot.innerHTML = next
      ? `<hutch-button kind="secondary" size="sm" data-action="conversations-more" data-cursor="${esc(next)}">Load more</hutch-button>`
      : "";
  };
  const visible = (items) =>
    (items || []).filter((item) => !query || `${item.title} ${item.last_message?.text || ""}`.toLowerCase().includes(query));
  const refresh = async () => {
    const params = new URLSearchParams({ limit: "50", archived: archived ? "true" : "false" });
    if (kind !== "all") params.set("kind", kind);
    try {
      const page = await client.conversations(params.toString());
      if (list) list.innerHTML = renderConversationRows(visible(page.items), ctx.data.agents || []);
      showMore(page.next_cursor);
    } catch (error) {
      ctx.showError(fail(error));
    }
  };
  main.addEventListener("click", async (event) => {
    const button = event.composedPath().find((item) => item?.dataset?.action === "conversations-more");
    if (!button || !list) return;
    const params = new URLSearchParams({
      limit: "50",
      archived: archived ? "true" : "false",
      cursor: button.dataset.cursor || "",
    });
    if (kind !== "all") params.set("kind", kind);
    try {
      const page = await client.conversations(params.toString());
      list.insertAdjacentHTML("beforeend", renderConversationRows(visible(page.items), ctx.data.agents || []));
      showMore(page.next_cursor);
    } catch (error) {
      ctx.showError(fail(error));
    }
  });
  main.querySelectorAll("[data-conversation-kind]").forEach((button) => button.addEventListener("click", () => {
    kind = button.dataset.conversationKind;
    main.querySelectorAll("[data-conversation-kind]").forEach((item) => item.setAttribute("aria-pressed", String(item === button)));
    refresh();
  }));
  main.querySelector("[data-conversation-archived]")?.addEventListener("click", (event) => {
    archived = !archived;
    event.currentTarget.setAttribute("aria-pressed", String(archived));
    refresh();
  });
  main.querySelectorAll('[data-action="conversations-import"]').forEach((button) => button.addEventListener("click", async () => {
    try {
      const report = await ctx.api.conversationsImportDesktop();
      const count = (report.imported || []).length;
      button.textContent = count ? `Brought in ${count} ${count === 1 ? "chat" : "chats"}` : "Nothing new to bring in";
      if (count) await ctx.refreshRoute();
    } catch (error) {
      ctx.showError(fail(error));
    }
  }));
  main.querySelector("[data-conversation-search]")?.addEventListener("input", (event) => {
    query = event.target.value.trim().toLowerCase();
    refresh();
  });
}

export async function openNewConversation(ctx, preset = {}) {
  const client = abcClient(ctx.api);
  const key = newKey("conv");
  let agents = ctx.state?.data?.agents;
  if (!Array.isArray(agents)) {
    try {
      agents = await client.agents("active");
    } catch (error) {
      ctx.showError(fail(error));
      return;
    }
  }
  const card = openDialog({
    title: "New conversation",
    body: newConversationForm(agents, preset),
    confirm: "Start",
    onConfirm: async (dialog) => {
      const form = dialog.querySelector("[data-new-conversation]");
      const data = new FormData(form);
      const group = data.get("kind") === "group";
      const title = String(data.get("title") || "").trim() || undefined;
      const body = group
        ? { kind: "group", lead_agent_id: data.get("agent_id"), member_ids: data.getAll("members").filter((id) => id !== data.get("agent_id")), mention_rule: data.get("mention_rule"), title }
        : { kind: "dm", agent_id: data.get("agent_id"), title };
      try {
        const created = await client.createConversation(body, key);
        ctx.navigate(`#/conversations/${encodeURIComponent(created.id)}`);
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
  card.querySelectorAll('input[name="kind"]').forEach((radio) => radio.addEventListener("change", () => {
    const group = card.querySelector('input[name="kind"]:checked').value === "group";
    card.querySelectorAll("[data-group-only]").forEach((item) => { item.hidden = !group; });
    card.querySelector("[data-lead-label]").textContent = group ? "Lead agent" : "Agent";
  }));
}

function applyRecord(view, record, ctx) {
  const seq = record?.payload?.conv_seq || 0;
  if (seq <= view.seq) return false;
  view.seq = seq;
  const thread = view.main.querySelector("[data-thread]");
  if (record.type === "message.posted" && thread) {
    const payload = record.payload;
    const message = { id: payload.message_id, author: payload.author, text: (payload.content || []).map((block) => block.text || "").join(""), created_at: record.occurred_at };
    if (!thread.querySelector(`[data-message-id="${CSS.escape(message.id)}"]`)) {
      thread.insertAdjacentHTML("beforeend", renderMessage(message, ctx.data.agents || []));
      thread.lastElementChild?.scrollIntoView?.({ block: "end" });
    }
  }
  return record.type.startsWith("turn.") || record.type.startsWith("participant.") || record.type === "conversation.updated";
}

async function refreshTurns(view, ctx, client) {
  try {
    const fresh = await client.conversation(view.id);
    const turns = view.main.querySelector("[data-turns]");
    if (turns) turns.innerHTML = renderTurns(fresh, ctx.data.agents || []);
    bindStop(view.main, client, view.id);
  } catch {
    // The next record or reconnect redraws the turns.
  }
}

function watch(view, ctx, client) {
  stopWatching(ctx.api);
  const note = view.main.querySelector("[data-connection-note]");
  ctx.api.onConversationEvent((event) => {
    if (event.conversation_id !== view.id || !view.main.isConnected) return;
    if (event.event === "disconnected") {
      if (note) note.innerHTML = '<div class="abc-banner">The engine is not answering. Messages you send wait in the queue; nothing is lost.</div>';
      return;
    }
    if (note) note.textContent = "";
    if (applyRecord(view, event.data, ctx)) {
      const type = event.data?.type || "";
      if (type.startsWith("participant.") || type === "conversation.updated" || type === "conversation.archived") {
        ctx.refreshRoute();
      } else {
        refreshTurns(view, ctx, client);
      }
    }
  }).then((stop) => { unlisten = stop; });
  ctx.api.conversationWatch(view.id, view.seq).catch((error) => ctx.showError(fail(error)));
}

function bindStop(main, client, id) {
  main.querySelector('[data-action="conversation-stop"]')?.addEventListener("click", async () => {
    try {
      await client.cancel(id);
    } catch (error) {
      main.querySelector("[data-composer-error]").textContent = problemText(error);
    }
  });
}

function bindComposer(view, ctx, client) {
  const form = view.main.querySelector("[data-conversation-composer]");
  if (!form) return;
  const area = form.querySelector("textarea");
  let key = newKey("msg");
  bindMentions(form, area);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = area.value.trim();
    if (!text) return;
    const error = form.querySelector("[data-composer-error]");
    error.textContent = "";
    try {
      await client.post(view.id, text, key);
      area.value = "";
      key = newKey("msg");
      refreshTurns(view, ctx, client);
    } catch (problem) {
      error.textContent = `${problemText(problem)} Your message is still here; press Send to try again.`;
    }
  });
  area.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing && !form.querySelector(".abc-mentions:not([hidden])")) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
}

export function bindConversation(main, ctx) {
  const conversation = ctx.data?.conversation;
  if (!conversation) return;
  const client = abcClient(ctx.api);
  const root = main.querySelector("[data-conversation-id]");
  const view = { id: conversation.id, main, seq: Number(root?.dataset.convSeq || 0) };
  bindComposer(view, ctx, client);
  bindStop(main, client, view.id);
  import("./abc-bind-members.js").then(({ bindMembers }) => bindMembers(main, ctx, client, conversation));
  watch(view, ctx, client);
  const thread = main.querySelector("[data-thread]");
  if (thread) thread.scrollTop = thread.scrollHeight;
}
