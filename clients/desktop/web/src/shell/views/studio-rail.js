import { escapeHtml } from "../util.js";
import { PLATFORM_LABELS, PLATFORM_SHORT, STATE_LABELS, titleOf } from "./studio-model.js";

const e = escapeHtml;
const RAIL_ROWS = 6;

function kindOf(platform) {
  return (PLATFORM_LABELS[platform] || "").split(" · ")[0].replace(/^(YT|IG|TT|LinkedIn|Bluesky|X)\s*/, "") || "Post";
}

function upcomingHtml(plan, items, selectedId) {
  const sorted = items
    .slice()
    .sort((a, b) => String(a.scheduled_for || "9999").localeCompare(String(b.scheduled_for || "9999")))
    .slice(0, RAIL_ROWS);
  const rows = sorted
    .map(
      (item) => `<button type="button" class="studio-queue-row${item.item_id === selectedId ? " is-selected" : ""}" data-studio-select-item="${e(item.item_id)}" data-plan-id="${e(plan.plan_id)}">
        <span class="studio-queue-top">
          <span class="studio-mono">${e(PLATFORM_SHORT[item.platform] || "•")} · ${e(kindOf(item.platform))}</span>
          <span class="studio-queue-state" data-state="${e(item.state || "idea")}">${e((STATE_LABELS[item.state] || item.state || "Idea").toLowerCase())}</span>
        </span>
        <span class="studio-queue-title">${e(titleOf(item))}</span>
      </button>`,
    )
    .join("");
  return `<section class="studio-panel studio-queue">
    <span class="studio-overline">UPCOMING QUEUE (${items.length})</span>
    <div class="studio-queue-list">${rows || '<p class="studio-note">No posts match these filters.</p>'}</div>
  </section>`;
}

function deliveryNote(settings) {
  if (!settings) return "The TikTok delivery default could not be loaded. Check it in Creator & Social settings.";
  return settings.tiktok_inbox_default !== false
    ? "New TikTok posts default to Inbox Draft: the video lands in your TikTok inbox and you publish it in the app. Switch to Direct Post in Platform settings."
    : "New TikTok posts default to Dry run until you choose Inbox Draft or Direct Post in Platform settings. Inbox Draft never posts publicly without you.";
}

/** Right rail of the content calendar: the queue, the publish gate and TikTok delivery. */
export function renderStudioRail(plan, items, selectedId, settings) {
  const queue = plan ? upcomingHtml(plan, items, selectedId) : "";
  return `${queue}
    <section class="studio-panel studio-gate">
      <span class="studio-overline" data-tone="warning">PUBLISH GATE</span>
      <p class="studio-note">Dry Run validates specs with zero network writes. Any copy, media or slot edit clears approval and reverts the item to draft.</p>
    </section>
    <section class="studio-panel studio-delivery">
      <span class="studio-overline">TIKTOK DELIVERY</span>
      <p class="studio-note" data-tiktok-delivery>${e(deliveryNote(settings))}</p>
      <a class="row-action" href="#/settings/creator">Open Creator &amp; Social settings</a>
    </section>`;
}
