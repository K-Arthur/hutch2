// Conversations index and the new-conversation form (Figma S01, S10, U09).
// Data: GET /v1/conversations; create POST /v1/conversations.
import { escapeHtml as esc } from "../util.js";

const KIND_WORDS = { dm: "Direct", group: "Group", job: "Job", routine: "Routine", channel: "Outside contact" };

export function kindWords(kind) {
  return KIND_WORDS[kind] || kind;
}

function agentName(agents, id) {
  return agents.find((agent) => agent.id === id)?.name || id;
}

export function memberNames(conversation, agents) {
  return (conversation.participants || [])
    .filter((item) => item.kind === "agent")
    .map((item) => agentName(agents, item.id));
}

function preview(conversation) {
  const text = conversation.last_message?.text || "";
  return text.length > 120 ? `${text.slice(0, 117)}...` : text;
}

function busy(conversation) {
  const turns = conversation.open_turns || [];
  const running = turns.filter((turn) => turn.state === "running").length;
  const queued = turns.length - running;
  return [running ? `${running} answering` : "", queued ? `${queued} waiting` : ""].filter(Boolean).join(", ");
}

function row(conversation, agents) {
  const names = memberNames(conversation, agents).join(", ");
  const state = busy(conversation);
  return `<li><a class="abc-conv-row" href="#/conversations/${esc(conversation.id)}">
    <span class="abc-conv-main"><span class="abc-card-name">${esc(conversation.title)}</span>
    <span class="abc-card-sub">${esc(preview(conversation) || "No messages yet")}</span></span>
    <span class="abc-conv-meta"><span class="abc-pill">${esc(kindWords(conversation.kind))}</span>
    <span class="abc-card-sub">${esc(names)}</span>${state ? `<span class="abc-status abc-status--success">${esc(state)}</span>` : ""}</span>
  </a></li>`;
}

export function renderConversationRows(items, agents) {
  if (!items.length) return '<li class="abc-empty-inline" role="status">No conversations match.</li>';
  return items.map((item) => row(item, agents)).join("");
}

export function renderConversations(list, agents, error = null) {
  const items = list?.items || [];
  const failure = error ? `<div class="abc-banner abc-banner--error" role="alert">${esc(error)}</div>` : "";
  if (!items.length && !error) {
    return `<div class="abc-page"><section class="abc-empty" aria-labelledby="conv-empty-title">
      <h2 id="conv-empty-title" class="abc-empty-title">No conversations yet</h2>
      <p class="abc-empty-body">Talk with one agent, or bring a few together in a group where you mention who should answer.</p>
      <div class="abc-actions"><hutch-button kind="primary" data-action="open-new-conversation">New conversation</hutch-button>
      <a class="row-action" href="#/chat/main">Open your main chat</a>
      <button type="button" class="row-action" data-action="conversations-import">Bring in earlier chats</button></div>
    </section></div>`;
  }
  const more = list?.next_cursor
    ? `<hutch-button kind="secondary" size="sm" data-action="conversations-more" data-cursor="${esc(list.next_cursor)}">Load more</hutch-button>`
    : "";
  return `<div class="abc-page">${failure}
    <div class="abc-toolbar">
      <label class="abc-search"><span class="sr-only">Search conversations</span>
      <input type="search" data-conversation-search placeholder="Search by title, agent or message"></label>
      <div class="abc-filters" role="group" aria-label="Show">
        ${["all", "dm", "group", "job"].map((kind) => `<button type="button" class="abc-filter" data-conversation-kind="${kind}" aria-pressed="${kind === "all"}">${kind === "all" ? "All" : esc(kindWords(kind))}</button>`).join("")}
        <button type="button" class="abc-filter" data-conversation-archived aria-pressed="false">Archived</button>
      </div>
    </div>
    <p class="abc-note">Chats from before conversations stay in your chat list. <button type="button" class="row-action" data-action="conversations-import">Bring them in as conversations</button></p>
    <ul class="abc-conv-list" data-conversation-list aria-live="polite">${renderConversationRows(items, agents)}</ul>
    <div data-conversation-more>${more}</div>
  </div>`;
}

export function newConversationForm(agents, preset = {}) {
  const active = agents.filter((agent) => agent.state !== "archived");
  const options = active.map((agent) => `<option value="${esc(agent.id)}"${agent.id === preset.agent ? " selected" : ""}>${esc(agent.name)}</option>`).join("");
  const members = active.map((agent) => `<label class="abc-check"><input type="checkbox" name="members" value="${esc(agent.id)}"> ${esc(agent.name)}</label>`).join("");
  return `<form class="abc-form" data-new-conversation>
    <fieldset class="abc-radios"><legend>Kind</legend>
      <label class="abc-check"><input type="radio" name="kind" value="dm" checked> Direct, with one agent</label>
      <label class="abc-check"><input type="radio" name="kind" value="group"> Group, 2 to 8 agents with a lead</label>
    </fieldset>
    <label class="abc-field"><span>Title</span><input name="title" maxlength="120" placeholder="New chat"></label>
    <label class="abc-field"><span data-lead-label>Agent</span><select name="agent_id" required>${options}</select></label>
    <fieldset class="abc-checks" data-group-only hidden><legend>Other agents in the group</legend>${members}</fieldset>
    <fieldset class="abc-radios" data-group-only hidden><legend>Who answers a message with no @mention</legend>
      <label class="abc-check"><input type="radio" name="mention_rule" value="lead" checked> The lead</label>
      <label class="abc-check"><input type="radio" name="mention_rule" value="mentions_only"> Nobody; only mentioned agents answer</label>
    </fieldset>
    <p class="abc-note">For a private chat that is never saved, use Private chat from the sidebar. It holds one agent and no group.</p>
    <div data-form-error role="alert"></div>
  </form>`;
}
