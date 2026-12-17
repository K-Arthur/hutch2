import { escapeHtml, icon } from "../util.js";
import { emptyState, feedCard } from "../rows.js";
import { batchedFeedCards } from "../approval-view.js";

function whatLooksForPanel(interests) {
  const body = interests?.length
    ? interests.map((line) => `<p class="rail-copy">– ${escapeHtml(line)}</p>`).join("")
    : `<p class="rail-copy">No feed instructions yet.</p>`;
  return `<hutch-panel>
    <span slot="header" class="rail-title">WHAT HUTCH LOOKS FOR</span>
    <a slot="header" class="text-link" href="#/feed/instructions">Edit</a>
    ${body}
  </hutch-panel>`;
}

function schedulePanel(feed) {
  return `<hutch-panel>
    <span slot="header" class="rail-title">SCHEDULE AND SPEND</span>
    <div class="rail-row"><span>Looks</span><span>${escapeHtml(feed?.looked_at || "Not run yet")}</span></div>
    <div class="rail-row"><span>Next look</span><span>${escapeHtml(feed?.next_look || "Not scheduled")}</span></div>
    <div class="rail-row"><span>Today</span><span>${escapeHtml(feed?.cost_today || "Not recorded")}</span></div>
  </hutch-panel>`;
}

function mutedPanel(mutedSources) {
  if (!mutedSources?.length) return "";
  const rows = mutedSources
    .map(
      (src) => `<div class="rail-row">
        <span>${escapeHtml(src)}</span>
        <button class="text-link" type="button" data-unmute-source="${escapeHtml(src)}">Show again</button>
      </div>`,
    )
    .join("");
  return `<hutch-panel><span slot="header" class="rail-title">STOPPED SHOWING</span>${rows}</hutch-panel>`;
}

function whyPanel(card) {
  if (!card) return "";
  return `<hutch-panel data-why-panel>
    <span slot="header" class="rail-title">WHY THIS</span>
    <button slot="header" class="icon-button" type="button" data-close-why aria-label="Close">✕</button>
    <p class="rail-copy"><strong>${escapeHtml(card.title)}</strong></p>
    <p class="rail-copy">${escapeHtml(card.why || "Matched from your morning brief or active workspace runs.")}</p>
    ${card.source ? `<div class="rail-row"><span>Source</span><span>${escapeHtml(card.source)}</span></div>` : ""}
    <div class="actions">
      ${card.source ? `<button class="row-action" type="button" data-mute-source="${escapeHtml(card.source)}">Stop showing this source</button>` : ""}
    </div>
  </hutch-panel>`;
}

function firstRunFeed() {
  return `<div class="view-narrow" data-feed-first-run>
    <h1 class="view-title" tabindex="-1">Tell Hutch what to look for</h1>
    <p class="view-subtitle">Your feed stays quiet until you say what matters — jobs, grants, releases, prices, or watched folders. You control every source.</p>
    <hutch-panel>
      <span slot="header" class="panel-title">Feed instructions</span>
      <textarea class="feed-first-input" rows="6" data-feed-first-text placeholder="Example:&#10;- Rust or local-first engineering roles&#10;- New releases of packages I depend on"></textarea>
      <div class="actions">
        <hutch-button kind="primary" size="md" data-action="save-first-feed">Save instructions</hutch-button>
      </div>
    </hutch-panel>
  </div>`;
}

export function renderFeed(feed, approvals = null, ui = {}) {
  if (feed?.first_run) return firstRunFeed();
  const instruction = `<div class="instruction-bar">
    ${icon("sparkle", "sm")}
    <span class="instruction-text">${escapeHtml(feed?.instructions || "Feed instructions")}</span>
    <a class="icon-button" href="#/feed/instructions" aria-label="Edit instructions">${icon("pencil", "sm")}</a>
  </div>`;
  const subline = `<div class="feed-subline">Looked at ${escapeHtml(
    feed?.looked_at || "Not run yet",
  )} <span class="dot-sep">·</span> Next look ${escapeHtml(feed?.next_look || "Not scheduled")} <span class="dot-sep">·</span> ${escapeHtml(
    feed?.cost_today || "Not recorded",
  )}</div>`;
  const cards = [...batchedFeedCards(approvals), ...(feed?.cards || [])];
  const whyCard = ui.whyCardId ? cards.find((c) => c.id === ui.whyCardId) : null;
  const mainBody = cards.length
    ? `<div class="feed-cards">${cards.map(feedCard).join("")}</div>`
    : emptyState("The feed is quiet", "Nothing new was found for your instructions this look. The next look is on the schedule above.");
  return `<div class="feed-layout" data-feed-view>
    <div class="feed-main">${instruction}${subline}${mainBody}</div>
    <aside class="feed-rail" aria-label="Feed context">
      ${whyPanel(whyCard)}
      ${whatLooksForPanel(feed?.interests)}
      ${schedulePanel(feed)}
      ${mutedPanel(feed?.muted_sources)}
    </aside>
  </div>`;
}
