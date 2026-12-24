import { escapeHtml, icon } from "../util.js";

export const FEED_STARTERS = [
  "Design jobs near me",
  "Free meetups this week",
  "Game tickets under a price",
  "Giveaways I can enter",
];

// Figma 18f. The input bar saves what you type as your first instructions;
// "Write my instructions" opens the full editor (saving anything typed first).
export function renderFeedFirstRun() {
  const chips = FEED_STARTERS.map(
    (starter) =>
      `<button class="feed-chip" type="button" data-feed-starter="${escapeHtml(starter)}">${escapeHtml(starter)}</button>`,
  ).join("");
  return `<div class="feed-first-run" data-feed-first-run>
    <span class="feed-first-tile" aria-hidden="true">${icon("compass", "md")}</span>
    <h1 class="feed-first-title" tabindex="-1">Tell Hutch what to look for</h1>
    <p class="feed-first-copy">Hutch looks for things you care about and offers to do something with each one. Nothing happens until you say Let's do it.</p>
    <div class="feed-first-bar">
      <span class="feed-first-spark" aria-hidden="true">${icon("sparkle", "sm")}</span>
      <textarea class="feed-first-input" rows="1" data-feed-first-text aria-label="What should Hutch look for?" placeholder="Build a feed from what you care about…"></textarea>
      <button class="icon-button" type="button" data-action="feed-first-save" aria-label="Save these as my instructions">${icon("pencil", "sm")}</button>
    </div>
    <div class="feed-first-chips">${chips}</div>
    <hutch-button kind="primary" size="md" data-action="feed-first-write">Write my instructions</hutch-button>
  </div>`;
}
