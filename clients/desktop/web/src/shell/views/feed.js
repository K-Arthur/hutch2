import { escapeHtml, icon } from "../util.js";
import { emptyState, feedCard } from "../rows.js";
import { batchedFeedCards } from "../approval-view.js";

function railPanel(panel) {
  let content = "";
  if (Array.isArray(panel.items)) {
    content = panel.items
      .map((item) => {
        const [label, value] = String(item).split("|");
        return `<div class="rail-row"><span>${escapeHtml(label)}</span><span>${escapeHtml(value || "")}</span></div>`;
      })
      .join("");
  } else {
    content = String(panel.text || "")
      .split("\n")
      .filter(Boolean)
      .map((line) => `<p class="rail-copy">${escapeHtml(line)}</p>`)
      .join("");
  }
  return `<hutch-panel><span slot="header" class="rail-title">${escapeHtml(panel.title)}</span>${content}</hutch-panel>`;
}

export function renderFeed(feed, approvals = null) {
  const instruction = `<div class="instruction-bar">
    ${icon("sparkle", "sm")}
    <span class="instruction-text">${escapeHtml(feed?.instructions || "")}</span>
    <button class="icon-button" type="button" disabled title="Feed instructions arrive with S2.10" aria-label="Edit instructions, arrives with S2.10">${icon(
      "pencil",
      "sm",
    )}</button>
  </div>`;
  const subline = `<div class="feed-subline">Looked at ${escapeHtml(
    feed?.looked_at || "",
  )} <span class="dot-sep">·</span> Next look ${escapeHtml(feed?.next_look || "")} <span class="dot-sep">·</span> ${escapeHtml(
    feed?.cost_today || "",
  )} today</div>`;
  const cards = [...batchedFeedCards(approvals), ...(feed?.cards || [])];
  if (!cards.length) {
    return `<div class="view-narrow">${instruction}${subline}${emptyState(
      "The feed is quiet",
      "Nothing new was found for your instructions this look. The next look is on the schedule above.",
    )}</div>`;
  }
  return `<div class="feed-layout">
    <div class="feed-main">
      ${instruction}${subline}
      <div class="feed-cards">${cards.map(feedCard).join("")}</div>
    </div>
    <aside class="feed-rail" aria-label="Feed context">${(feed.rail || []).map(railPanel).join("")}</aside>
  </div>`;
}
