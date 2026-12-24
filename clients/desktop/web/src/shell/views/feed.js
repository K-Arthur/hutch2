import { escapeHtml, icon } from "../util.js";
import { emptyState, feedCard } from "../rows.js";
import { batchedFeedCards } from "../approval-view.js";
import { renderFeedFirstRun } from "./feed-first-run.js";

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
    <div class="rail-row"><span>Recorded today</span><span>${escapeHtml(feed?.cost_today || "Not recorded")}</span></div>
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

// "Looked at Not run yet" is not a sentence: say so plainly when no look happened.
function lookedPhrase(lookedAt) {
  const value = String(lookedAt || "").trim();
  return !value || value === "Not run yet" ? "Not looked yet" : `Looked at ${escapeHtml(value)}`;
}

function feedColumn(label, tone, cards) {
  if (!cards.length) return "";
  return `<section class="feed-column" data-feed-column="${tone}">
    <h2 class="feed-column-head is-${tone}">${label} · ${cards.length}</h2>
    <div class="feed-cards">${cards.map(feedCard).join("")}</div>
  </section>`;
}

export function feedColumns(cards) {
  const needsYou = cards.filter((card) => card.type === "waiting");
  const fresh = cards.filter((card) => card.type !== "waiting");
  return `<div class="feed-columns">${feedColumn("NEEDS YOU", "needs", needsYou)}${feedColumn("NEW FOR YOU", "new", fresh)}</div>`;
}

export function renderFeed(feed, approvals = null, ui = {}) {
  if (feed?.first_run) return renderFeedFirstRun();
  const instruction = `<div class="instruction-bar">
    ${icon("sparkle", "sm")}
    <span class="instruction-text">${escapeHtml(feed?.instructions || "Feed instructions")}</span>
    <a class="icon-button" href="#/feed/instructions" aria-label="Edit instructions">${icon("pencil", "sm")}</a>
  </div>`;
  const subline = `<div class="feed-subline">${lookedPhrase(
    feed?.looked_at,
  )} <span class="dot-sep">·</span> Next look ${escapeHtml(feed?.next_look || "Not scheduled")} <span class="dot-sep">·</span> ${escapeHtml(
    feed?.cost_today || "Not recorded",
  )}</div>`;
  const cards = [...batchedFeedCards(approvals), ...(feed?.cards || [])];
  const whyCard = ui.whyCardId ? cards.find((c) => c.id === ui.whyCardId) : null;
  const mainBody = cards.length
    ? feedColumns(cards)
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
