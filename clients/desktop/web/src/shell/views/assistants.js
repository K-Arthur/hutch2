import { avatar, escapeHtml, stateBadge, stateWord } from "../util.js";
import { chatRow, emptyState } from "../rows.js";

function assistantRow(assistant, current) {
  return `<a class="assistant-row" href="${escapeHtml(assistant.href)}"${
    current ? ' aria-current="page"' : ""
  } aria-label="${escapeHtml(`${assistant.name}, ${assistant.status}`)}">
    ${avatar(assistant.resident, assistant.state, "md", true)}
    <span class="assistant-row-main">
      <span class="assistant-row-name">${escapeHtml(assistant.name)}</span>
      <span class="assistant-row-role">${escapeHtml(assistant.role)}</span>
    </span>
    ${stateBadge(assistant.state, assistant.status || stateWord(assistant.state))}
  </a>`;
}

function limitRow(label, value) {
  return `<div class="limit-row"><span>${escapeHtml(label)}</span><span>${escapeHtml(value)}</span></div>`;
}

export function renderAssistantPage(view, { headingLevel = "h1" } = {}) {
  const summary = view.summary;
  const heading = headingLevel === "h2" ? "h2" : "h1";
  const chats = view.chats?.length
    ? view.chats.map((chat) => chatRow(chat, { variant: "activity" })).join("")
    : `<p class="muted">No chats with ${escapeHtml(summary.name)} yet.</p>`;
  return `<div class="assistant-page">
    <header class="assistant-hero">
      ${avatar(summary.resident, summary.state, "hero", false, summary.name)}
      <div class="assistant-hero-main">
        <div class="assistant-title-row"><${heading} class="assistant-name" tabindex="-1">${escapeHtml(
          summary.name,
        )}</${heading}>${stateBadge(summary.state, summary.status || stateWord(summary.state))}</div>
        <p class="assistant-description">${escapeHtml(view.description)}</p>
      </div>
      <hutch-button kind="primary" data-action="chat-with" data-assistant-id="${escapeHtml(
        summary.id,
      )}">Chat with ${escapeHtml(summary.name)}</hutch-button>
    </header>
    <hutch-panel>
      <span slot="header" class="panel-title">Chats</span>
      <div class="assistant-chats">${chats}</div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Model and limits</span>
      ${limitRow("Model", view.model)}
      ${limitRow("Falls back to", view.fallback)}
    </hutch-panel>
  </div>`;
}

export function renderAssistants(list, preview) {
  if (!list?.length) {
    return emptyState("No assistants yet", "Assistants appear here once the roster is available.");
  }
  const rows = list
    .map((assistant) => assistantRow(assistant, preview?.summary?.id === assistant.id))
    .join("");
  return `<div class="assistants-layout">
    <nav class="assistant-list" aria-label="Assistants">${rows}</nav>
    <div class="assistant-detail">${
      preview
        ? renderAssistantPage(preview)
        : emptyState("Choose an assistant", "Its chats and its Chat with action appear here.")
    }</div>
  </div>`;
}

export function renderAssistant(view) {
  return `<div class="assistants-layout">
    <div class="assistant-single">${renderAssistantPage(view)}</div>
  </div>`;
}
