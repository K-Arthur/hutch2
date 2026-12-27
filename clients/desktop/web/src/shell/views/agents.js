// Agents directory (Figma Q01, U01): every agent with its state, and the
// ready-made templates to start from. Data: GET /v1/agents, GET /v1/agent-templates.
import { escapeHtml as esc } from "../util.js";
import { assistantFace } from "../layout.js";

export const FILTERS = [
  ["all", "All"],
  ["active", "Active"],
  ["paused", "Paused"],
  ["archived", "Archived"],
];

export function agentStatus(agent) {
  if (agent.state === "archived") return { tone: "neutral", label: "Archived" };
  if (agent.paused) return { tone: "warning", label: "Paused" };
  return { tone: "success", label: "Ready" };
}

export function originWords(origin) {
  switch (origin?.kind) {
    case "template":
      return `From the ${origin.source} template, version ${origin.version}`;
    case "clone":
      return `Duplicated from ${origin.source}`;
    case "package":
      return `Installed from the bot ${origin.source}, version ${origin.version}`;
    default:
      return "Made by you";
  }
}

export function matches(agent, filter, query) {
  const status = agentStatus(agent).label.toLowerCase();
  const wanted =
    filter === "all"
      ? agent.state !== "archived"
      : filter === "active"
        ? agent.state !== "archived" && !agent.paused
        : filter === "paused"
          ? agent.state !== "archived" && agent.paused
          : agent.state === "archived";
  if (!wanted) return false;
  const text = `${agent.name} ${agent.job_description} ${(agent.tools || []).join(" ")} ${status}`;
  return !query || text.toLowerCase().includes(query.toLowerCase());
}

function card(agent) {
  const status = agentStatus(agent);
  const tools = Array.isArray(agent.tools) ? agent.tools.length : 0;
  const delegates = (agent.delegates || []).length;
  const facts = [
    agent.id === "default" ? "Main agent" : originWords(agent.origin),
    `${tools} ${tools === 1 ? "tool" : "tools"}`,
    delegates ? `delegates to ${delegates}` : "",
  ].filter(Boolean);
  return `<a class="abc-card" href="#/agents/${esc(agent.id)}" data-agent-card="${esc(agent.id)}"
      aria-label="${esc(`${agent.name}, ${status.label}`)}">
    <span class="abc-card-head">${assistantFace(agent, "md")}
      <span class="abc-card-title"><span class="abc-card-name">${esc(agent.name)}</span>
      <span class="abc-card-sub">${esc(agent.job_description || "")}</span></span></span>
    <span class="abc-status abc-status--${status.tone}">${esc(status.label)}</span>
    <span class="abc-card-foot">${esc(facts.join(" · "))}</span>
  </a>`;
}

function templateRow(template) {
  const action = template.added
    ? '<hutch-badge tone="neutral">Added</hutch-badge>'
    : `<hutch-button kind="secondary" size="sm" data-action="agent-from-template" data-template-id="${esc(template.id)}">Use</hutch-button>`;
  return `<li class="abc-template">
    <span class="abc-template-text"><span class="abc-card-name">${esc(template.name)}</span>
    <span class="abc-card-sub">${esc(template.summary || "")}</span></span>${action}
  </li>`;
}

export function renderAgentGrid(agents, filter = "all", query = "") {
  const shown = agents.filter((agent) => matches(agent, filter, query));
  if (!shown.length) {
    return `<p class="abc-empty-inline" role="status">No agents match this filter.</p>`;
  }
  return shown.map(card).join("");
}

function filterBar(agents, filter) {
  return FILTERS.map(([id, label]) => {
    const count = agents.filter((agent) => matches(agent, id, "")).length;
    return `<button type="button" class="abc-filter" data-agent-filter="${id}" aria-pressed="${id === filter}">${esc(label)} <span class="abc-count">${count}</span></button>`;
  }).join("");
}

function emptyState(templates) {
  return `<section class="abc-empty" aria-labelledby="agents-empty-title">
    <h2 id="agents-empty-title" class="abc-empty-title">No agents yet</h2>
    <p class="abc-empty-body">An agent has its own instructions, tools and workspace folder. Start from a template, make one from scratch, or install a bot someone sent you.</p>
    <div class="abc-actions"><hutch-button kind="primary" data-action="open-new-agent">New agent</hutch-button>
    <a class="row-action" href="#/bots">Install a bot</a></div>
    ${templates.length ? `<ul class="abc-templates">${templates.map(templateRow).join("")}</ul>` : ""}
  </section>`;
}

export function renderAgents(agents, templates, error = null) {
  const own = agents.filter((agent) => agent.configured !== false);
  const intro = `<p class="abc-intro">Agents do the work. Each one has its own instructions, tools and workspace. Bots package agents so you can share them, and conversations are where agents work with you and with each other.</p>`;
  const failure = error
    ? `<div class="abc-banner abc-banner--error" role="alert">${esc(error)}</div>`
    : "";
  if (!own.length && !error) {
    return `<div class="abc-page">${intro}${emptyState(templates)}</div>`;
  }
  return `<div class="abc-page">${intro}${failure}
    <div class="abc-toolbar">
      <label class="abc-search"><span class="sr-only">Search agents</span>
      <input type="search" data-agent-search placeholder="Search agents by name, job or tool"></label>
      <div class="abc-filters" role="group" aria-label="Show">${filterBar(agents, "all")}</div>
    </div>
    <h2 class="abc-section-label">Your agents</h2>
    <div class="abc-grid" data-agent-grid aria-live="polite">${renderAgentGrid(agents)}</div>
    ${templates.length ? `<h2 class="abc-section-label">Start from a template</h2>
    <p class="abc-note">A new agent starts with empty memory and its own folder.</p>
    <ul class="abc-templates">${templates.map(templateRow).join("")}</ul>` : ""}
  </div>`;
}
