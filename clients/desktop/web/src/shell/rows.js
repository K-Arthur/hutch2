import { avatar, escapeHtml, icon, stateBadge, stateMark, stateWord, splitPipe } from "./util.js";

const AVATAR_STATES = {
  "needs-you": "waiting",
  running: "working",
  failed: "blocked",
  finished: "idle",
  ready: "idle",
};

export function avatarState(state) {
  return AVATAR_STATES[state] || "idle";
}

export function chatRow(chat, { current = false, folded = false, variant = "sidebar" } = {}) {
  const pinned = chat.kind === "main";
  const label = pinned
    ? "Hutch, main chat"
    : `${chat.title}, ${chat.assistant_name}, ${stateWord(chat.state)}`;
  const currentAttr = current ? ' aria-current="page"' : "";
  const state = pinned ? `<span class="chat-row-meta">Main chat</span>` : stateMark(chat.state);
  if (variant === "activity") {
    return `<a class="activity-row" href="${escapeHtml(chat.href)}" data-chat-id="${escapeHtml(chat.id)}"${currentAttr} aria-label="${escapeHtml(label)}">
      ${avatar(chat.resident, avatarState(chat.state), "sm", true)}
      <span class="activity-main">
        <span class="activity-title">${escapeHtml(chat.title)}</span>
        <span class="activity-detail">${escapeHtml(chat.detail || chat.summary)}</span>
      </span>
      <span class="activity-meta">${chat.elapsed ? `<span>${escapeHtml(chat.elapsed)}</span>` : ""}${
        chat.cost ? `<span>${escapeHtml(chat.cost)}</span>` : ""
      }</span>
      ${stateBadge(chat.state)}
      <span class="row-action">Open</span>
    </a>`;
  }
  return `<a class="chat-row${pinned ? " pinned" : ""}" href="${escapeHtml(chat.href)}" data-chat-id="${escapeHtml(
    chat.id,
  )}"${currentAttr} aria-label="${escapeHtml(label)}">
    ${avatar(chat.resident, avatarState(chat.state), "sm", true)}
    <span class="chat-row-title">${escapeHtml(chat.title)}</span>
    ${folded ? "" : state}
  </a>`;
}

export function jobLinkCard(chat, daemon) {
  if (!chat) return "";
  const down = ["stopped", "crashed", "unreachable"].includes(daemon?.state);
  const paused = down && chat.state === "running";
  const displayState = paused ? "finished" : chat.state;
  const detail = paused ? "Paused where it stopped. It carries on if you restart." : chat.detail || chat.summary;
  return `<article class="job-link" data-job-link data-chat-id="${escapeHtml(chat.id)}">
    ${avatar(chat.resident, avatarState(chat.state), "md", true)}
    <div class="job-link-main">
      <div class="job-link-head">
        <span class="job-link-assistant">${escapeHtml(chat.assistant_name)}</span>
        ${stateBadge(displayState, paused ? "Stopped" : undefined)}
      </div>
      <a class="job-link-title" href="${escapeHtml(chat.href)}">${escapeHtml(chat.title)}</a>
      <span class="job-link-detail">${escapeHtml(detail)}</span>
    </div>
    <div class="job-link-side">
      ${chat.elapsed ? `<span>${escapeHtml(chat.elapsed)}</span>` : ""}
      ${chat.cost ? `<span>${escapeHtml(chat.cost)}</span>` : ""}
      <a class="row-action" href="${escapeHtml(chat.href)}">Open chat</a>
    </div>
  </article>`;
}

export function engineBadge(daemon) {
  return `<span class="engine-badge" data-daemon-state="${escapeHtml(daemon?.state || "stopped")}" data-engine-badge>
    <span class="engine-shape" aria-hidden="true"></span>
    <span data-engine-word>${escapeHtml(daemon?.word || "Engine stopped")}</span>
  </span>`;
}

export function needsPanel(items) {
  if (!Array.isArray(items) || items.length === 0) return "";
  const rows = items
    .map(
      (item) => `<div class="needs-row">
        ${icon("alert", "sm")}
        <div class="needs-main">
          <span class="needs-title">${escapeHtml(item.title)}</span>
          <span class="needs-subtitle">${escapeHtml(item.subtitle)}</span>
        </div>
        <a class="row-action" href="#/chat/${escapeHtml(item.chat_id)}">Review</a>
      </div>`,
    )
    .join("");
  return `<section class="needs-panel" aria-label="Needs you">
    <div class="needs-head">${stateMark("needs-you", "Needs you")}<span>Needs you</span><span class="needs-count">${items.length}</span></div>
    ${rows}
  </section>`;
}

export function statusLine(line) {
  const parts = splitPipe(line);
  if (parts.length === 0) return "";
  const icons = ["check", "coins", "clock"];
  return `<div class="status-line">${parts
    .map(
      (part, index) =>
        `<span class="status-item">${icon(icons[index] || "info", "sm")}<span>${escapeHtml(part)}</span></span>`,
    )
    .join("")}</div>`;
}

export function feedCard(item) {
  const facts = Array.isArray(item.facts) && item.facts.length
    ? `<div class="feed-facts" slot="details">${item.facts
        .map(
          (fact) =>
            `<div class="feed-fact"><span>${escapeHtml(fact.label)}</span><span>${escapeHtml(fact.value)}</span></div>`,
        )
        .join("")}</div>`
    : "";
  const actions = Array.isArray(item.actions) && item.actions.length
    ? `<div class="actions" slot="actions">${item.actions
        .map((action) =>
          action.href
            ? `<a class="row-action" href="${escapeHtml(action.href)}">${escapeHtml(action.label)}</a>`
            : `<span class="row-action disabled" aria-disabled="true" title="Arrives with S2.10">${escapeHtml(
                action.label,
              )}</span>`,
        )
        .join("")}</div>`
    : "";
  return `<hutch-feed-card type="${escapeHtml(item.type)}" kind="${escapeHtml(item.kind)}" time="${escapeHtml(
    item.time,
  )}" title="${escapeHtml(item.title)}" body="${escapeHtml(item.body)}" source="${escapeHtml(
    item.source,
  )}">${facts}${actions}</hutch-feed-card>`;
}

export function updateCard(update) {
  const href = update.file_id
    ? `#/files/${encodeURIComponent(update.file_id)}`
    : update.chat_id
      ? `#/chat/${encodeURIComponent(update.chat_id)}`
      : "";
  const action = href
    ? `<a class="row-action" href="${escapeHtml(href)}">${escapeHtml(update.action || "Open")}</a>`
    : "";
  return `<hutch-update-card kind="${escapeHtml(update.kind)}" time="${escapeHtml(update.time)}" title="${escapeHtml(
    update.title,
  )}" body="${escapeHtml(update.body)}" source="${escapeHtml(update.source)}" cost="${escapeHtml(
    update.receipt || "",
  )}">${action ? `<div slot="actions" class="actions">${action}</div>` : ""}</hutch-update-card>`;
}

export function emptyState(title, body) {
  return `<div class="empty"><div>${icon("sparkle", "lg")}</div><h2>${escapeHtml(title)}</h2><p>${escapeHtml(
    body,
  )}</p></div>`;
}

export function pageHeader(title, subtitle = "", actions = "") {
  return `<header class="view-header">
    <div><h1 class="view-title" tabindex="-1">${escapeHtml(title)}</h1>${
      subtitle ? `<p class="view-subtitle">${escapeHtml(subtitle)}</p>` : ""
    }</div>${actions ? `<div class="view-actions">${actions}</div>` : ""}
  </header>`;
}
