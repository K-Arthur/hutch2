import { escapeHtml, icon, stateBadge } from "../util.js";
import { presenceAvatar } from "../presence.js";
import { emptyState } from "../rows.js";

const FILE_BADGES = { shared: ["ready", "Shared"], "needs-you": ["needs-you", "Needs you"], failed: ["failed", "Failed"] };

function lead(result) {
  if (result.kind === "chat" || result.kind === "assistant") {
    return presenceAvatar(result.bot_id || result.id, result.resident || "capsule", "sm", true);
  }
  return `<span class="search-icon">${icon(result.kind === "memory" ? "book" : "file", "sm")}</span>`;
}

function resultRow(result) {
  const badge =
    result.kind === "file"
      ? (() => {
          const [state, word] = FILE_BADGES[result.state] || ["finished", result.state || "File"];
          return stateBadge(state, word);
        })()
      : "";
  return `<a class="search-result" href="${escapeHtml(result.href)}" data-result-id="${escapeHtml(
    result.id,
  )}" data-result-kind="${escapeHtml(result.kind)}">
    <span class="search-lead">${lead(result)}</span>
    <span class="search-main"><span class="search-title">${escapeHtml(
      result.title,
    )}</span><span class="search-subtitle">${escapeHtml(result.subtitle)}</span></span>
    ${badge}<span class="search-chevron">${icon("chevR", "xs")}</span>
  </a>`;
}

function groupPanel(group) {
  if (!group.results?.length) return "";
  return `<hutch-panel><span slot="header" class="panel-title">${escapeHtml(
    group.label,
  )}</span><div class="search-results">${group.results.map(resultRow).join("")}</div></hutch-panel>`;
}

export function searchBody(response, query) {
  const groups = response?.groups || [];
  const byKind = Object.fromEntries(groups.map((group) => [group.kind, group]));
  const total = response?.total || 0;
  if (!query) {
    return emptyState("Search everything", "Start typing to search chats, assistants, files and memory.");
  }
  if (!total) {
    return emptyState("No matches", "Nothing public matches that search. Private chats are never searched.");
  }
  return `<div class="search-layout">
    <div class="search-column">${groupPanel(byKind.chats || {})}${groupPanel(byKind.files || {})}</div>
    <div class="search-column">${groupPanel(byKind.assistants || {})}${groupPanel(byKind.memory || {})}</div>
  </div>`;
}

export function renderSearch(response, query) {
  const total = response?.total || 0;
  return `<div class="search-view">
    <div class="search-header">
      <label class="search-field">${icon("search", "sm")}<input type="search" value="${escapeHtml(
        query,
      )}" placeholder="Search everything" aria-label="Search everything" data-search-input autocomplete="off"></label>
      <div data-search-heading${query ? "" : " hidden"}>
        <h1 class="search-query" tabindex="-1">“<span data-search-query>${escapeHtml(
          query,
        )}</span>” <span class="result-count" data-search-count>${total} ${
          total === 1 ? "result" : "results"
        }</span></h1>
        <p class="search-subtitle">Across chats, assistants, files and memory. Private chats never appear, in any form.</p>
      </div>
      <p class="search-subtitle" data-search-empty-note${query ? " hidden" : ""}>Search chats, assistants, files and memory together. Private chats never appear, in any form.</p>
    </div>
    <div data-search-results>${searchBody(response, query)}</div>
  </div>`;
}
