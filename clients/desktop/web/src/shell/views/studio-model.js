// Shared labels, filters and selection for the content calendar and queue.

export const PLATFORM_SHORT = {
  youtube_long: "YT",
  youtube_short: "YT",
  instagram_reel: "IG",
  instagram_carousel: "IG",
  instagram_image: "IG",
  tiktok_video: "TT",
  tiktok_carousel: "TT",
  x_post: "X",
  linkedin_post: "LI",
  bluesky_post: "BS",
};

export const PLATFORM_LABELS = {
  youtube_long: "YT Video · 16:9",
  youtube_short: "YT Short · 9:16",
  instagram_reel: "IG Reel · 9:16",
  instagram_carousel: "IG Carousel",
  instagram_image: "IG Image",
  tiktok_video: "TT Video · 9:16",
  tiktok_carousel: "TT Carousel",
  x_post: "X Thread",
  linkedin_post: "LinkedIn Post",
  bluesky_post: "Bluesky Post",
};

export const STATE_LABELS = {
  idea: "Idea",
  draft: "Draft",
  review: "In review",
  scheduled: "Scheduled",
  publishing: "Publishing",
  published: "Published",
  drafted_in_app: "Inbox draft",
  failed: "Failed",
  missed: "Missed",
};

export const STATE_TONES = {
  idea: "neutral",
  draft: "neutral",
  review: "warning",
  scheduled: "primary",
  publishing: "primary",
  published: "success",
  drafted_in_app: "success",
  failed: "error",
  missed: "warning",
};

/**
 * Each chip lists the item states it shows. "Inbox draft" is its own chip: a
 * TikTok inbox draft is not published yet. A post being dispatched counts as
 * Scheduled and a missed slot counts as Failed, so every state has a chip.
 */
export const STATE_FILTERS = [
  { id: "all", label: "All", states: null },
  { id: "idea", label: "Idea", states: ["idea"] },
  { id: "draft", label: "Draft", states: ["draft"] },
  { id: "review", label: "Review", states: ["review"] },
  { id: "scheduled", label: "Scheduled", states: ["scheduled", "publishing"] },
  { id: "published", label: "Published", states: ["published"] },
  { id: "drafted_in_app", label: "Inbox draft", states: ["drafted_in_app"] },
  { id: "failed", label: "Failed", states: ["failed", "missed"] },
];

export const PLATFORM_FILTERS = [
  { id: "all", label: "All platforms", prefixes: null },
  { id: "youtube", label: "YouTube", prefixes: ["youtube_"] },
  { id: "instagram", label: "Instagram", prefixes: ["instagram_"] },
  { id: "tiktok", label: "TikTok", prefixes: ["tiktok_"] },
  { id: "other", label: "Other", prefixes: ["x_", "linkedin_", "bluesky_"] },
];

export function titleOf(item) {
  const copy = item?.copy && typeof item.copy === "object" ? item.copy : {};
  return copy.title || copy.text || copy.description || "Untitled post";
}

function byId(list, id) {
  return list.find((entry) => entry.id === id) || list[0];
}

export function filterItems(items, ui = {}) {
  const state = byId(STATE_FILTERS, ui.stateFilter);
  const platform = byId(PLATFORM_FILTERS, ui.platformFilter);
  return (items || []).filter((item) => {
    const st = item.state || "idea";
    const pl = String(item.platform || "");
    const stateOk = !state.states || state.states.includes(st);
    const platformOk = !platform.prefixes || platform.prefixes.some((prefix) => pl.startsWith(prefix));
    return stateOk && platformOk;
  });
}

export function activePlan(overview, ui = {}) {
  const plans = overview?.plans || [];
  return plans.find((p) => p.plan_id === ui.planId) || plans[0] || null;
}

/** The item the inspector shows: the user's pick, else the first one waiting for approval. */
export function selectedItem(overview, ui = {}) {
  const plan = activePlan(overview, ui);
  if (!plan) return null;
  const filtered = filterItems(plan.items || [], ui);
  return (
    filtered.find((i) => i.item_id === ui.selectedItemId) ||
    plan.items?.find((i) => i.item_id === ui.selectedItemId) ||
    filtered.find((i) => i.state === "scheduled" && i.approval?.state !== "approved") ||
    filtered[0] ||
    null
  );
}
