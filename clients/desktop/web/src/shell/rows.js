import { escapeHtml, icon, stateMark, splitPipe } from "./util.js";
import {
  presenceAvatar,
  presenceBadge,
  presenceFor,
  presenceLabel,
  presenceMarkSlot,
} from "./presence.js";

function rowAttributes(chat, surface, pinned) {
  const botId = chat.assistant_id || "";
  const state = presenceFor(botId).state || "unavailable";
  const base = `data-chat-id="${escapeHtml(chat.id)}" data-presence-bot="${escapeHtml(
    botId,
  )}" data-presence="${escapeHtml(state)}" data-presence-surface="${escapeHtml(surface)}"`;
  if (pinned) return base;
  return `${base} data-presence-aria="chat" data-chat-title="${escapeHtml(
    chat.title,
  )}" data-assistant-name="${escapeHtml(chat.assistant_name || "")}"`;
}

export function chatRow(chat, { current = false, folded = false, variant = "sidebar" } = {}) {
  const pinned = chat.kind === "main";
  const botId = chat.assistant_id || "";
  const label = pinned
    ? "Hutch, main chat"
    : `${chat.title}, ${chat.assistant_name}, ${presenceLabel(botId)}`;
  const currentAttr = current ? ' aria-current="page"' : "";
  if (variant === "activity") {
    return `<a class="activity-row" href="${escapeHtml(chat.href)}" ${rowAttributes(
      chat,
      "activity-list",
      false,
    )}${currentAttr} aria-label="${escapeHtml(label)}">
      ${presenceAvatar(botId, chat.resident, "sm", true, chat.assistant_name)}
      <span class="activity-main">
        <span class="activity-title">${escapeHtml(chat.title)}</span>
        <span class="activity-detail">${escapeHtml(chat.detail || chat.summary)}</span>
      </span>
      <span class="activity-meta">${chat.elapsed ? `<span>${escapeHtml(chat.elapsed)}</span>` : ""}${
        chat.cost ? `<span>${escapeHtml(chat.cost)}</span>` : ""
      }</span>
      ${presenceBadge(botId)}
      <span class="row-action">Open</span>
    </a>`;
  }
  const state = pinned ? `<span class="chat-row-meta">Main chat</span>` : presenceMarkSlot(botId);
  return `<a class="chat-row${pinned ? " pinned" : ""}" href="${escapeHtml(
    chat.href,
  )}" ${rowAttributes(chat, "chat-list", pinned)}${currentAttr} aria-label="${escapeHtml(label)}">
    ${presenceAvatar(botId, chat.resident, "sm", true, chat.assistant_name)}
    <span class="chat-row-title">${escapeHtml(chat.title)}</span>
    ${folded ? "" : state}
  </a>`;
}

function originLabel(channel) {
  if (!channel) return "";
  if (channel === "telegram") return "Telegram";
  if (channel === "email") return "Email";
  return channel.charAt(0).toUpperCase() + channel.slice(1);
}

export function jobLinkCard(chat, daemon) {
  if (!chat) return "";
  const botId = chat.assistant_id || "";
  const state = presenceFor(botId).state || "unavailable";
  const detail = chat.detail || chat.summary;
  const origin = chat.origin_channel
    ? `<span class="job-link-origin" data-origin-channel="${escapeHtml(
        chat.origin_channel,
      )}">via ${escapeHtml(originLabel(chat.origin_channel))}</span>`
    : "";
  return `<article class="job-link" data-job-link data-chat-id="${escapeHtml(
    chat.id,
  )}" data-presence-bot="${escapeHtml(botId)}" data-presence="${escapeHtml(state)}">
    ${presenceAvatar(botId, chat.resident, "md", true, chat.assistant_name)}
    <div class="job-link-main">
      <div class="job-link-head">
        <span class="job-link-assistant">${escapeHtml(chat.assistant_name)}</span>
        ${presenceBadge(botId)}
        ${origin}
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
  const connection =
    daemon?.connection || (daemon?.channel === false ? "disconnected" : daemon?.channel === true ? "connected" : "connecting");
  const state = daemon?.state || connection;
  return `<span class="engine-badge" data-daemon-state="${escapeHtml(state)}" data-engine-connection="${escapeHtml(
    connection,
  )}" data-engine-badge>
    <span class="engine-shape" aria-hidden="true"></span>
    <span data-engine-word>${escapeHtml(daemon?.word || "Connecting to daemon")}</span>
  </span>`;
}

export function needsPanel(items) {
  if (!Array.isArray(items) || items.length === 0) return "";
  const rows = items
    .map((item) => {
      const href = item.href || (item.approval_id
        ? `#/approvals?approval=${encodeURIComponent(item.approval_id)}`
        : `#/chat/${encodeURIComponent(item.chat_id || "main")}`);
      return `<div class="needs-row" data-needs-id="${escapeHtml(item.id || item.approval_id || "")}">
        ${icon("alert", "sm")}
        <div class="needs-main">
          <span class="needs-title">${escapeHtml(item.title)}</span>
          <span class="needs-subtitle">${escapeHtml(item.subtitle)}</span>
        </div>
        <a class="row-action" href="${escapeHtml(href)}">Review</a>
      </div>`;
    })
    .join("");
  return `<section class="needs-panel" data-needs-panel aria-label="Needs you">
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
  const list = Array.isArray(item.actions) ? [...item.actions] : [];
  if (!list.some((action) => action.action === "dismiss")) {
    list.push({ label: "Not now", action: "dismiss" });
  }
  const actions = `<div class="actions" slot="actions">${list
    .map((action) =>
      action.href
        ? `<a class="row-action" href="${escapeHtml(action.href)}">${escapeHtml(action.label)}</a>`
        : `<button class="row-action${action.action === "start" ? " is-primary" : ""}" type="button" data-feed-action="${escapeHtml(
            action.action || "discuss",
          )}" data-feed-card-id="${escapeHtml(item.id || "")}">${escapeHtml(action.label)}</button>`,
    )
    .join("")}</div>`;
  return `<hutch-feed-card data-feed-id="${escapeHtml(item.id || "")}" type="${escapeHtml(item.type)}" kind="${escapeHtml(item.kind)}" time="${escapeHtml(
    item.time || "",
  )}" title="${escapeHtml(item.title)}" body="${escapeHtml(item.body)}" source="${escapeHtml(
    item.source || "",
  )}"${item.why ? ` why="${escapeHtml(item.why)}"` : ""}>${facts}${actions}</hutch-feed-card>`;
}

export function updateCard(update) {
  const actionsList = Array.isArray(update.actions) && update.actions.length
    ? update.actions
    : update.file_id || update.chat_id
      ? [{ label: update.action || "Open", href: update.file_id ? `#/files/${encodeURIComponent(update.file_id)}` : `#/chat/${encodeURIComponent(update.chat_id)}` }]
      : [];
  const actionsHtml = actionsList
    .map((act) => `<a class="row-action" href="${escapeHtml(act.href || "#")}">${escapeHtml(act.label)}</a>`)
    .join("");
  const retry = update.kind === "failed" && update.prompt
    ? `<button class="row-action" type="button" data-update-retry data-prompt="${escapeHtml(update.prompt)}" data-bot-id="${escapeHtml(update.bot_id || "default")}">Retry</button>`
    : "";
  return `<hutch-update-card kind="${escapeHtml(update.kind)}" time="${escapeHtml(update.time || "")}" title="${escapeHtml(
    update.title,
  )}" body="${escapeHtml(update.body)}" source="${escapeHtml(update.source || "")}" cost="${escapeHtml(
    update.receipt || "",
  )}">${actionsHtml || retry ? `<div slot="actions" class="actions">${retry}${actionsHtml}</div>` : ""}</hutch-update-card>`;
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
