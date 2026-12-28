// One agent (Figma Q02, Q03, Q05, Q06, Q08, U07): overview, instructions,
// tools, workspace and memory, and delegation. Data: GET /v1/agents/{id};
// edits PATCH /v1/agents/{id}.
import { escapeHtml as esc } from "../util.js";
import { assistantFace } from "../layout.js";
import { agentStatus, originWords } from "./agents.js";

export const TABS = [
  ["overview", "Overview"],
  ["instructions", "Instructions"],
  ["tools", "Tools"],
  ["workspace", "Workspace and memory"],
  ["delegation", "Delegation"],
  ["computer", "Computer access"],
];

function row(label, value) {
  return `<div class="abc-kv"><dt>${esc(label)}</dt><dd>${value}</dd></div>`;
}

function scheduleWords(schedule) {
  if (!schedule || schedule.kind === "manual") return "Runs when asked";
  return `Runs on its own: ${esc(schedule.expression)} (${esc(schedule.timezone)})`;
}

function modelWords(model) {
  if (!model || (!model.model && !model.provider)) return "The default model from your settings";
  const parts = [model.model, model.provider ? `from ${model.provider}` : ""].filter(Boolean);
  const pinned = model.sticky ? ", always this model" : ", your router may fall back";
  return esc(`${parts.join(" ")}${pinned}`);
}

function overview(agent) {
  return `<dl class="abc-kvs">
    ${row("What it does", esc(agent.job_description || ""))}
    ${row("Where it came from", esc(originWords(agent.origin)))}
    ${row("Model", modelWords(agent.model))}
    ${row("Schedule", scheduleWords(agent.schedule))}
    ${row("Tools", esc(String((agent.tools || []).length)))}
    ${row("Delegates to", esc((agent.delegates || []).join(", ") || "Nobody"))}
  </dl>`;
}

function instructions(agent, editable) {
  const disabled = editable ? "" : " disabled";
  return `<form class="abc-form" data-agent-form="instructions">
    <label class="abc-field"><span>Name</span><input name="name" required maxlength="80" value="${esc(agent.name)}"${disabled}></label>
    <label class="abc-field"><span>What it does</span><input name="job_description" required maxlength="200" value="${esc(agent.job_description || "")}"${disabled}></label>
    <label class="abc-field"><span>Instructions</span><textarea name="persona" rows="10"${disabled}>${esc(agent.persona || "")}</textarea></label>
    <p class="abc-note" data-unsaved hidden>You have unsaved changes.</p>
    ${editable ? '<div class="abc-actions"><hutch-button kind="primary" type="submit">Save</hutch-button></div>' : ""}
  </form>`;
}

function toolList(agent, editable) {
  const tools = agent.tools || [];
  const items = tools.length
    ? tools.map((tool) => `<li class="abc-tool"><code>${esc(tool)}</code>${editable ? `<button type="button" class="row-action" data-remove-tool="${esc(tool)}" aria-label="${esc(`Remove ${tool}`)}">Remove</button>` : ""}</li>`).join("")
    : '<li class="abc-note">No tools. It can only talk.</li>';
  const add = editable
    ? `<form class="abc-inline-form" data-agent-form="add-tool"><label class="abc-field"><span>Add a tool or skill</span><input name="tool" required placeholder="read_file or skill.travel"></label><hutch-button kind="secondary" type="submit" size="sm">Add</hutch-button></form>`
    : "";
  return `<p class="abc-note">Every tool still goes through your rules and approvals. Removing a tool takes effect on the agent's next turn.</p>
    <ul class="abc-tools">${items}</ul>${add}`;
}

function workspace(agent, editable) {
  const shared = agent.memory?.shared_with || [];
  const pause = editable
    ? `<hutch-button kind="secondary" size="sm" data-action="agent-pause" data-paused="${agent.paused ? "false" : "true"}">${agent.paused ? "Resume" : "Pause"}</hutch-button>`
    : "";
  return `<dl class="abc-kvs">
    ${row("Workspace folder", `<code class="abc-path">${esc(agent.workspace || "Not set")}</code>`)}
    ${row("Files and commands", "Only inside this folder")}
    ${row("Memory shared with", esc(shared.join(", ") || "Nobody"))}
    ${row("Scheduled work", `${agent.paused ? "Paused" : "Running"} ${pause}`)}
  </dl>`;
}

function delegation(agent, agents, editable) {
  const chosen = new Set(agent.delegates || []);
  const others = agents.filter((item) => item.id !== agent.id && item.configured !== false && item.state !== "archived");
  if (!others.length) return '<p class="abc-note">There are no other active agents to hand sub-tasks to.</p>';
  const boxes = others.map((item) => `<label class="abc-check"><input type="checkbox" name="delegates" value="${esc(item.id)}"${chosen.has(item.id) ? " checked" : ""}${editable ? "" : " disabled"}> ${esc(item.name)}</label>`).join("");
  return `<form class="abc-form" data-agent-form="delegates">
    <p class="abc-note">This agent can hand a sub-task to up to 3 of these inside its own turn. A delegate never gets a tool this agent doesn't have, and Hutch checks every hand-off.</p>
    <fieldset class="abc-checks"><legend>Can delegate to</legend>${boxes}</fieldset>
    ${editable ? '<div class="abc-actions"><hutch-button kind="primary" type="submit">Save</hutch-button></div>' : ""}
  </form>`;
}

/** Whether the person can change this agent. */
export function agentEditable(agent) {
  return agent.state !== "archived" && agent.configured !== false;
}

function tabBody(tab, agent, agents, computer) {
  const editable = agentEditable(agent);
  switch (tab) {
    case "computer":
      return computer || '<p class="abc-note">Reading computer access…</p>';
    case "instructions":
      return instructions(agent, editable);
    case "tools":
      return toolList(agent, editable);
    case "workspace":
      return workspace(agent, editable);
    case "delegation":
      return delegation(agent, agents, editable);
    default:
      return overview(agent);
  }
}

function header(agent) {
  const status = agentStatus(agent);
  const archived = agent.state === "archived";
  const main = agent.id === "default";
  const actions = [
    archived ? "" : `<hutch-button kind="secondary" size="sm" data-action="agent-start-chat">New conversation</hutch-button>`,
    agent.configured === false ? "" : `<hutch-button kind="secondary" size="sm" data-action="agent-duplicate">Duplicate</hutch-button>`,
    main ? "" : `<hutch-button kind="secondary" size="sm" data-action="${archived ? "agent-restore" : "agent-archive"}">${archived ? "Restore" : "Archive"}</hutch-button>`,
  ].join("");
  return `<header class="abc-detail-head">${assistantFace(agent, "lg")}
    <div class="abc-card-title"><h1 class="screen-heading">${esc(agent.name)}</h1>
    <span class="abc-status abc-status--${status.tone}">${esc(status.label)}</span></div>
    <div class="abc-actions">${actions}</div></header>`;
}

export function renderAgent(agent, agents, tab = "overview", error = null, computer = "") {
  const current = TABS.some(([id]) => id === tab) ? tab : "overview";
  const tabs = TABS.map(([id, label]) => `<a role="tab" class="abc-tab" href="#/agents/${esc(agent.id)}?tab=${id}" aria-selected="${id === current}"${id === current ? ' aria-current="page"' : ""}>${esc(label)}</a>`).join("");
  const archived = agent.state === "archived"
    ? '<div class="abc-banner" role="status">This agent is archived. Its messages stay, but it can\'t answer or run on a schedule until you restore it.</div>'
    : "";
  const failure = error ? `<div class="abc-banner abc-banner--error" role="alert" data-agent-error>${esc(error)}</div>` : '<div data-agent-error role="alert"></div>';
  return `<div class="abc-page" data-agent-id="${esc(agent.id)}">
    <p><a class="row-action" href="#/agents">All agents</a></p>
    ${header(agent)}${archived}${failure}
    <nav class="abc-tabs" role="tablist" aria-label="Agent sections">${tabs}</nav>
    <section class="abc-tab-body" role="tabpanel">${tabBody(current, agent, agents, computer)}</section>
  </div>`;
}
