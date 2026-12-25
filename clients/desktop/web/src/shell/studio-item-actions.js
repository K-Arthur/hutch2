// Multi-step item actions for the Post Inspector. Each step goes through the
// daemon's policy layer; a failing step stops the chain and the error is the
// daemon's own message.

const ACTION = (api, planId, itemId, action, payload = {}) => api.studioItemAction(planId, itemId, action, payload);

/** Walks an item to "scheduled and approved" and returns the final state. */
export async function approveAndSchedule(api, planId, item, slotIso) {
  const id = item.item_id;
  const slot = { scheduled_for: slotIso, timezone: "UTC" };
  let state = item.state || "draft";
  if (state === "idea") {
    await ACTION(api, planId, id, "draft");
    state = "draft";
  }
  if (state === "draft") {
    await ACTION(api, planId, id, "submit");
    state = "review";
  }
  if (state === "review") {
    await ACTION(api, planId, id, "schedule", slot);
    state = "scheduled";
  } else if (state === "missed" || state === "failed") {
    await ACTION(api, planId, id, "reschedule", slot);
    state = "scheduled";
  }
  if (state === "scheduled") await ACTION(api, planId, id, "approve", { approved: true, decided_by: "desktop" });
  return state;
}

/** Puts a TikTok video in inbox mode, approves it, and uploads it to the TikTok inbox now. */
export async function sendToTikTokDrafts(api, planId, item, slotIso) {
  if (item.platform !== "tiktok_video") throw new Error("Send to TikTok Drafts is only for TikTok videos.");
  let current = item;
  if (item.publish_mode !== "inbox") {
    const updated = await api.studioItemUpdate(planId, item.item_id, { publish_mode: "inbox" });
    current = { ...item, state: updated?.state || "draft" };
  }
  await approveAndSchedule(api, planId, current, slotIso);
  return ACTION(api, planId, item.item_id, "publish");
}

export function dryRunMessage(itemId, result) {
  if (result?.valid) return `Dry run checked ${itemId}: passed all checks.`;
  const reasons = (result?.violations || []).map((v) => v.message || v.code).filter(Boolean);
  return `Dry run checked ${itemId}: ${reasons.length ? reasons.join("; ") : "validation failed"}.`;
}
