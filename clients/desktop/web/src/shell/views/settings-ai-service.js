import { escapeHtml } from "../util.js";

// The top and bottom of Settings > AI service (Figma AL07): which AI Hutch
// uses now, in plain words, and an Advanced list where the technical names
// live. Everything shown comes from the live model catalog and daemon state.

const LOCAL_KINDS = new Set(["ollama", "lmstudio", "local"]);

function localModels(catalog) {
  const local = catalog?.local || {};
  return [...(local.ollama?.models || []), ...(local.lmstudio?.models || [])]
    .map((item) => item.id || item.name)
    .filter(Boolean);
}

function serviceRow({ icon, name, note, state = "", action }) {
  const badge = state
    ? `<span class="ai-service-state" data-ai-state="${escapeHtml(state)}">${escapeHtml(
        state === "in-use" ? "In use" : "Ready",
      )}</span>`
    : "";
  return `<div class="setting-row ai-service-row">
    <span class="ai-service-icon" aria-hidden="true"><hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon></span>
    <div class="setting-copy"><span class="setting-name">${escapeHtml(name)}</span><span class="setting-note">${escapeHtml(note)}</span></div>
    ${badge}
    ${action}
  </div>`;
}

function rowState(providers, match) {
  const found = providers.filter(match);
  if (found.some((provider) => provider.selected)) return "in-use";
  if (found.some((provider) => provider.status === "connected")) return "ready";
  return "";
}

function link(href, label) {
  return `<a class="row-action" href="${escapeHtml(href)}">${escapeHtml(label)}</a>`;
}

export function renderAiServiceNow(catalog) {
  const providers = Array.isArray(catalog?.providers) ? catalog.providers : [];
  const models = localModels(catalog);
  const localNote = models.length
    ? `${models.slice(0, 3).join(", ")} · free · nothing leaves this computer`
    : "Free, and nothing leaves this computer. Needs the free Ollama app.";
  const paid = providers.filter((p) => p.configured && !LOCAL_KINDS.has(p.kind) && p.id !== "groq");
  const paidNote = paid.length
    ? `${paid.map((p) => p.name || p.id).join(", ")} · you pay them directly`
    : "OpenAI, Anthropic, Google, OpenRouter and more · you pay them directly";
  return `<hutch-panel data-ai-service-now>
    <span slot="header" class="panel-title">What Hutch uses now</span>
    ${serviceRow({
      icon: "cpu",
      name: "AI on this computer",
      note: localNote,
      state: rowState(providers, (p) => LOCAL_KINDS.has(p.kind)),
      action: link("#/onboarding", models.length ? "Change" : "Set up"),
    })}
    ${serviceRow({
      icon: "cloud",
      name: "Free AI account",
      note: "Groq · free with daily limits · chats go to Groq",
      state: rowState(providers, (p) => p.id === "groq"),
      action: link("#/settings/connections", "Set up"),
    })}
    ${serviceRow({
      icon: "key",
      name: "An AI service you pay for",
      note: paidNote,
      state: rowState(providers, (p) => paid.includes(p)),
      action: link("#/settings/connections", paid.length ? "Manage" : "Add"),
    })}
  </hutch-panel>`;
}

function advancedRow(icon, name, note, href) {
  return `<a class="setting-row ai-advanced-row" href="${escapeHtml(href)}">
    <span class="ai-service-icon" aria-hidden="true"><hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon></span>
    <div class="setting-copy"><span class="setting-name">${escapeHtml(name)}</span><span class="setting-note mono">${escapeHtml(note)}</span></div>
    <hutch-icon name="chevR" size="sm" aria-hidden="true"></hutch-icon>
  </a>`;
}

export function renderAiServiceAdvanced(daemon) {
  const state = daemon?.word || "state unknown";
  const pid = daemon?.pid ? ` · process ${daemon.pid}` : "";
  return `<hutch-panel data-ai-service-advanced>
    <span slot="header" class="panel-title">Advanced</span>
    <p class="settings-hint">Technical names live here.</p>
    ${advancedRow("route", "Providers and routing", "Which provider and model each job uses, keys and per-assistant models", "#/settings/connections")}
    ${advancedRow("server", "Engine", `ZeroClaw, checked against its pinned hash before every start · ${state}`, "#/settings/general")}
    ${advancedRow("terminal", "Background service", `hutch-daemon${pid}`, "#/settings/general")}
    ${advancedRow("plug", "MCP servers", "The technical view of connections: servers, tools and scopes", "#/addons")}
  </hutch-panel>`;
}
