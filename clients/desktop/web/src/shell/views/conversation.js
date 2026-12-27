// One conversation (Figma S02, S03, S04, S08, S09, T01, U04, U07): the
// thread, who is answering, the composer with @mentions, and the members
// panel for a group. Data: GET /v1/conversations/{id} and /messages; live
// records arrive as `conversation-event` from the event stream.
import { escapeHtml as esc } from "../util.js";
import { assistantFace } from "../layout.js";
import { kindWords } from "./conversations.js";

function agentOf(agents, id) {
  return agents.find((agent) => agent.id === id) || { id, name: id, face: "capsule" };
}

function time(iso) {
  if (!iso) return "";
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? "" : date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function renderMessage(message, agents, selectable = false) {
  const kind = message.author?.kind || "user";
  const pick = selectable && kind !== "hutch"
    ? `<label class="abc-pick"><input type="checkbox" data-handoff-item value="${esc(message.id)}"><span class="sr-only">Carry this message</span></label>`
    : "";
  if (kind === "hutch") {
    return `<li class="abc-msg abc-msg--note" data-message-id="${esc(message.id)}"><p>${esc(message.text)}</p></li>`;
  }
  if (kind === "user") {
    return `<li class="abc-msg abc-msg--user" data-message-id="${esc(message.id)}">${pick}<p class="abc-msg-text">${esc(message.text)}</p><span class="abc-msg-time">${esc(time(message.created_at))}</span></li>`;
  }
  const who = kind === "agent" ? agentOf(agents, message.author?.id) : { id: "peer", name: message.author?.id || "Outside contact" };
  return `<li class="abc-msg abc-msg--agent" data-message-id="${esc(message.id)}">${pick}
    <div class="abc-msg-head">${kind === "agent" ? assistantFace(who, "xs") : ""}<span class="abc-card-name">${esc(who.name)}</span><span class="abc-msg-time">${esc(time(message.created_at))}</span></div>
    <p class="abc-msg-text">${esc(message.text)}</p></li>`;
}

export function renderTurns(conversation, agents) {
  const turns = conversation.open_turns || [];
  if (!turns.length) return "";
  const rows = turns.map((turn) => {
    const name = agentOf(agents, turn.agent_id).name;
    const words = turn.state === "running" ? `${name} is answering` : `${name} will answer next`;
    return `<li class="abc-turn"><span class="abc-dot abc-dot--${turn.state === "running" ? "busy" : "wait"}" aria-hidden="true"></span>${esc(words)}</li>`;
  }).join("");
  return `<ul class="abc-turns" aria-label="Answering">${rows}</ul>
    <hutch-button kind="secondary" size="sm" data-action="conversation-stop">Stop all</hutch-button>`;
}

function members(conversation, agents) {
  const people = (conversation.participants || []).filter((item) => item.kind === "agent");
  return people.map((item) => {
    const agent = agentOf(agents, item.id);
    const lead = item.role === "lead" ? '<span class="abc-pill abc-pill--lead">Lead</span>' : "";
    const archived = agent.state === "archived" ? '<span class="abc-pill">Archived</span>' : "";
    return `<span class="abc-chip">${assistantFace(agent, "xs")}<span>${esc(agent.name)}</span>${lead}${archived}</span>`;
  }).join("");
}

function membersPanel(conversation, agents) {
  if (conversation.kind !== "group") return "";
  const inside = new Set((conversation.participants || []).filter((p) => p.kind === "agent").map((p) => p.id));
  const rows = [...inside].map((id) => {
    const agent = agentOf(agents, id);
    const isLead = conversation.lead_agent_id === id;
    const actions = isLead
      ? '<span class="abc-note">Lead</span>'
      : `<button type="button" class="row-action" data-member-lead="${esc(id)}">Make lead</button><button type="button" class="row-action" data-member-remove="${esc(id)}">Remove</button>`;
    return `<li class="abc-member">${assistantFace(agent, "xs")}<span class="abc-card-name">${esc(agent.name)}</span>${actions}</li>`;
  }).join("");
  const addable = agents.filter((agent) => !inside.has(agent.id) && agent.state !== "archived" && agent.configured !== false);
  const add = addable.length
    ? `<form class="abc-inline-form" data-member-add><label class="abc-field"><span>Add an agent</span><select name="agent_id">${addable.map((agent) => `<option value="${esc(agent.id)}">${esc(agent.name)}</option>`).join("")}</select></label><hutch-button kind="secondary" size="sm" type="submit">Add</hutch-button></form>`
    : "";
  const rule = conversation.mention_rule === "mentions_only";
  return `<aside class="abc-side" aria-labelledby="members-title"><h2 id="members-title" class="abc-section-label">Members</h2>
    <ul class="abc-members">${rows}</ul>${add}
    <fieldset class="abc-radios"><legend>A message with no @mention goes to</legend>
      <label class="abc-check"><input type="radio" name="mention_rule" value="lead" data-mention-rule${rule ? "" : " checked"}> The lead</label>
      <label class="abc-check"><input type="radio" name="mention_rule" value="mentions_only" data-mention-rule${rule ? " checked" : ""}> Nobody</label>
    </fieldset>
    <p class="abc-note">Agents can hand the turn to each other for at most 3 rounds, then they wait for you. An agent's message never approves anything.</p>
  </aside>`;
}

function composer(conversation, agents) {
  if (conversation.archived) {
    return `<div class="abc-banner" role="status">This conversation is archived. <button type="button" class="row-action" data-action="conversation-restore">Restore it</button> to post.</div>`;
  }
  const group = conversation.kind === "group";
  const options = (conversation.participants || []).filter((p) => p.kind === "agent").map((p) => {
    const agent = agentOf(agents, p.id);
    return `<li role="option" tabindex="-1" data-mention-option="${esc(agent.id)}">@${esc(agent.id)} <span class="abc-card-sub">${esc(agent.name)}</span></li>`;
  }).join("");
  return `<form class="abc-composer" data-conversation-composer>
    <label class="sr-only" for="abc-composer-text">Message</label>
    <textarea id="abc-composer-text" name="text" rows="3" maxlength="32768" required placeholder="${group ? "Message the group, or @mention an agent" : "Message"}" aria-describedby="abc-composer-help"${group ? ' aria-autocomplete="list" aria-controls="abc-mentions"' : ""}></textarea>
    ${group ? `<ul id="abc-mentions" class="abc-mentions" role="listbox" aria-label="Mention an agent" hidden>${options}</ul>` : ""}
    <p id="abc-composer-help" class="abc-note">${group ? "Type @ to pick who answers." : ""}</p>
    <div class="abc-actions"><hutch-button kind="secondary" size="sm" data-action="conversation-handoff">Hand off</hutch-button><hutch-button kind="primary" type="submit">Send</hutch-button></div>
    <div data-composer-error role="alert"></div>
  </form>`;
}

export function renderConversation(conversation, messages, agents, error = null) {
  const parent = conversation.parent_id
    ? `<p class="abc-note">A job handed off from <a href="#/conversations/${esc(conversation.parent_id)}">its parent conversation</a>.</p>`
    : "";
  const failure = error ? `<div class="abc-banner abc-banner--error" role="alert">${esc(error)}</div>` : "";
  const list = messages.length
    ? messages.map((message) => renderMessage(message, agents)).join("")
    : '<li class="abc-msg abc-msg--note"><p>No messages yet.</p></li>';
  return `<div class="abc-thread-layout" data-conversation-id="${esc(conversation.id)}" data-conv-seq="${esc(String(conversation.conv_seq || 0))}">
    <div class="abc-thread-col">
      <div class="abc-thread-head"><span class="abc-pill">${esc(kindWords(conversation.kind))}</span>${members(conversation, agents)}
      <button type="button" class="row-action" data-action="conversation-archive">${conversation.archived ? "Restore" : "Archive"}</button></div>
      ${parent}<div data-connection-note role="status"></div>${failure}
      <ol class="abc-thread" data-thread aria-live="polite" aria-label="Messages">${list}</ol>
      <div class="abc-turn-bar" data-turns>${renderTurns(conversation, agents)}</div>
      ${composer(conversation, agents)}
    </div>
    ${membersPanel(conversation, agents)}
  </div>`;
}
