import { escapeHtml as esc } from "../util.js";
import { assistantFace, sectionTitle } from "../layout.js";

function rosterRow(bot, activeId) {
  const isDefault = bot.id === "default" || bot.default;
  const current = bot.id === activeId ? ' aria-current="page"' : "";
  const status = bot.paused ? '<span class="assistant-paused-pill">Paused</span>' : "";
  const badge = isDefault ? '<hutch-badge tone="neutral">Main</hutch-badge>' : status;
  return `<a class="assistant-row" href="#/assistants/${esc(bot.id)}"${current}>
    ${assistantFace(bot, "md")}
    <span class="assistant-row-main">
      <span class="assistant-row-name">${esc(bot.name)}</span>
      <span class="assistant-row-role">${esc(bot.description || "Assistant")}</span>
    </span>
    ${badge}
  </a>`;
}

function listColumn(bots, activeId) {
  const rows = bots.length
    ? bots.map((bot) => rosterRow(bot, activeId)).join("")
    : '<p class="empty">No assistants configured yet.</p>';
  return `<div class="assistant-list-wrap">
    <div class="assistant-list-head">
      <h1 class="screen-heading">Assistants</h1>
      <hutch-button size="sm" variant="primary" data-action="open-add-assistant">+ Add assistant</hutch-button>
    </div>
    <nav class="assistant-list" aria-label="Assistants">${rows}</nav>
    <div class="assistant-list-foot">
      <a class="assistant-addons-link" href="#/addons">
        <span class="assistant-addons-title">+ Add-ons</span>
        <span class="assistant-addons-sub">Skills, tools, and specialist servers</span>
      </a>
    </div>
  </div>`;
}

function capabilityPills(caps) {
  if (!Array.isArray(caps) || !caps.length) {
    return '<p class="empty">Uses standard workspace tools. Add or adjust rules in Settings.</p>';
  }
  return `<div class="assistant-cap-pills">${caps
    .map((c) => `<hutch-badge tone="neutral">${esc(c)}</hutch-badge>`)
    .join("")}</div>`;
}

function ruleRows(rules) {
  if (!Array.isArray(rules) || !rules.length) {
    return '<p class="empty">No standing rules for this assistant yet. <a href="#/settings/rules">Manage rules</a></p>';
  }
  return `<div class="assistant-rule-list">${rules
    .map((r) => `<div class="assistant-rule-row">
      <hutch-badge tone="${r.effect === "never" ? "danger" : "accent"}">${esc(r.effect || "allow")}</hutch-badge>
      <span class="assistant-rule-label">${esc(r.label || r.action || r.id)}</span>
    </div>`)
    .join("")}</div>`;
}

function modelAndLimitsCard(bot) {
  const model = bot.model || "Workspace default";
  const provider = bot.provider || "Auto-routed";
  const dailyCap = bot.daily_cap_usd != null ? `$${Number(bot.daily_cap_usd).toFixed(2)} / day` : "Global cap";
  const runCap = bot.per_run_cap_usd != null ? `$${Number(bot.per_run_cap_usd).toFixed(2)} / run` : "Default limit";
  return `<div class="limit-grid">
    <div class="limit-row"><span>Model</span><strong>${esc(model)}</strong></div>
    <div class="limit-row"><span>Provider</span><strong>${esc(provider)}</strong></div>
    <div class="limit-row"><span>Daily cap</span><strong>${esc(dailyCap)}</strong></div>
    <div class="limit-row"><span>Per-run cap</span><strong>${esc(runCap)}</strong></div>
  </div>`;
}

function memoryCard(bot) {
  const preview = bot.memory?.preview || "No personal notes recorded yet.";
  const count = bot.memory?.entry_count ?? 0;
  return `<div class="assistant-memory-preview">
    <p class="assistant-memory-text">${esc(preview)}</p>
    <div class="assistant-memory-actions">
      <span class="settings-hint">${count} notes</span>
      <a class="assistant-inline-link" href="#/memory/bot-${esc(bot.id)}">Edit memory</a>
      <button type="button" class="assistant-inline-btn" data-open-bot-memory="${esc(bot.id)}">Open file</button>
    </div>
  </div>`;
}

function recentChatsSection(recent) {
  if (!Array.isArray(recent) || !recent.length) {
    return '<p class="empty">No recent conversations with this assistant yet.</p>';
  }
  return `<div class="assistant-chats">${recent
    .map((chat) => `<a class="activity-row" href="#/chat/${esc(chat.id)}">
      <span class="activity-main">
        <span class="activity-title">${esc(chat.title)}</span>
        <span class="activity-detail">${esc(chat.preview || "")}</span>
      </span>
      <span class="activity-meta">${esc(chat.updated_label || "")}</span>
    </a>`)
    .join("")}</div>`;
}

export function assistantDetail(view) {
  const bot = view.assistant;
  const isDefault = bot.id === "default" || bot.default;
  const chatAction = isDefault
    ? `<a class="assistant-primary-link" href="#/chat">Open main chat</a>`
    : `<a class="assistant-primary-link" href="#/chat?assistant=${esc(bot.id)}">Chat with ${esc(bot.name)}</a>`;
  const pauseLabel = bot.paused ? "Resume" : "Pause";
  const pauseBtn = isDefault
    ? ""
    : `<hutch-button size="sm" variant="ghost" data-action="toggle-pause-assistant" data-bot-id="${esc(bot.id)}" data-paused="${bot.paused ? "true" : "false"}">${pauseLabel}</hutch-button>`;
  const statusBadge = bot.paused
    ? '<hutch-badge tone="warning">Paused</hutch-badge>'
    : (isDefault ? '<hutch-badge tone="neutral">Main</hutch-badge>' : '<hutch-badge tone="success">Active</hutch-badge>');

  return `<div class="assistant-page" data-bot-id="${esc(bot.id)}">
    <div class="assistant-hero">
      ${assistantFace(bot, "lg")}
      <div class="assistant-hero-main">
        <div class="assistant-title-row">
          <h2 class="assistant-name">${esc(bot.name)}</h2>
          ${statusBadge}
        </div>
        <p class="assistant-description">${esc(bot.description || "")}</p>
        <div class="assistant-hero-actions">
          ${chatAction}
          <hutch-button size="sm" variant="secondary" data-action="open-edit-assistant" data-bot-id="${esc(bot.id)}">Edit</hutch-button>
          ${pauseBtn}
        </div>
      </div>
    </div>

    ${sectionTitle(`What ${bot.name} can use`)}
    <hutch-panel>${capabilityPills(bot.capabilities)}</hutch-panel>

    ${sectionTitle("Standing rules")}
    <hutch-panel>${ruleRows(bot.standing_rules)}</hutch-panel>

    ${sectionTitle("Model and limits")}
    <hutch-panel>${modelAndLimitsCard(bot)}</hutch-panel>

    ${sectionTitle("Memory")}
    <hutch-panel>${memoryCard(bot)}</hutch-panel>

    ${sectionTitle("Recent work")}
    <hutch-panel>${recentChatsSection(view.recent_chats)}</hutch-panel>
  </div>`;
}

export function renderAssistants(list, selected) {
  const bots = Array.isArray(list) ? list : [];
  const activeId = selected?.assistant?.id || bots[0]?.id || "default";
  const detail = selected ? assistantDetail(selected) : '<p class="empty">Select an assistant to inspect its configuration.</p>';
  return `<div class="assistants-layout">
    <aside class="assistant-rail">${listColumn(bots, activeId)}</aside>
    <section class="assistant-detail">${detail}</section>
  </div>`;
}

export function renderAssistant(view, list = null) {
  if (Array.isArray(list) && list.length) {
    return renderAssistants(list, view);
  }
  return `<div class="assistant-single">${assistantDetail(view)}</div>`;
}
