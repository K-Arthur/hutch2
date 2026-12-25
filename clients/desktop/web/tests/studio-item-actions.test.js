import test from "node:test";
import assert from "node:assert/strict";

import {
  approveAndSchedule,
  dryRunMessage,
  sendToTikTokDrafts,
} from "../src/shell/studio-item-actions.js";

function fakeApi(updated = { state: "draft" }) {
  const calls = [];
  return {
    calls,
    studioItemAction: async (planId, itemId, action, payload) => (calls.push(["action", action, payload]), { ok: action }),
    studioItemUpdate: async (planId, itemId, payload) => (calls.push(["update", payload]), updated),
  };
}
const SLOT = "2026-12-28T17:00:00Z";
const names = (api) => api.calls.map((c) => c[1] && typeof c[1] === "string" ? c[1] : "update");

test("an idea walks draft, submit, schedule and approve in order", async () => {
  const api = fakeApi();
  const state = await approveAndSchedule(api, "p", { item_id: "i", state: "idea" }, SLOT);
  assert.equal(state, "scheduled");
  assert.deepEqual(names(api), ["draft", "submit", "schedule", "approve"]);
  assert.deepEqual(api.calls[2][2], { scheduled_for: SLOT, timezone: "UTC" });
  assert.deepEqual(api.calls[3][2], { approved: true, decided_by: "desktop" });
});

test("each starting state only runs the steps it still needs", async () => {
  for (const [start, expected] of [
    ["draft", ["submit", "schedule", "approve"]],
    ["review", ["schedule", "approve"]],
    ["scheduled", ["approve"]],
    ["missed", ["reschedule", "approve"]],
    ["failed", ["reschedule", "approve"]],
  ]) {
    const api = fakeApi();
    await approveAndSchedule(api, "p", { item_id: "i", state: start }, SLOT);
    assert.deepEqual(names(api), expected, start);
  }
});

test("a failing step stops the chain and the error reaches the caller", async () => {
  const api = fakeApi();
  api.studioItemAction = async (p, i, action) => {
    if (action === "submit") throw new Error("validation_failed");
    return {};
  };
  await assert.rejects(() => approveAndSchedule(api, "p", { item_id: "i", state: "draft" }, SLOT), /validation_failed/);
});

test("Send to TikTok Drafts switches to inbox mode, approves, then publishes now", async () => {
  const api = fakeApi({ state: "draft" });
  const res = await sendToTikTokDrafts(api, "p", { item_id: "i", platform: "tiktok_video", publish_mode: "dry_run", state: "scheduled" }, SLOT);
  assert.deepEqual(api.calls[0], ["update", { publish_mode: "inbox" }]);
  assert.deepEqual(names(api).slice(1), ["submit", "schedule", "approve", "publish"]);
  assert.deepEqual(res, { ok: "publish" });
});

test("an item already in inbox mode is not edited again", async () => {
  const api = fakeApi();
  await sendToTikTokDrafts(api, "p", { item_id: "i", platform: "tiktok_video", publish_mode: "inbox", state: "review" }, SLOT);
  assert.deepEqual(names(api), ["schedule", "approve", "publish"]);
});

test("only TikTok videos can be sent to TikTok Drafts", async () => {
  await assert.rejects(
    () => sendToTikTokDrafts(fakeApi(), "p", { item_id: "i", platform: "youtube_short", state: "draft" }, SLOT),
    /only for TikTok videos/,
  );
});

test("the dry-run message lists the daemon's violations", () => {
  assert.equal(dryRunMessage("i", { valid: true, violations: [] }), "Dry run checked i: passed all checks.");
  assert.equal(
    dryRunMessage("i", { valid: false, violations: [{ code: "title_too_long", message: "title is over 100 characters" }, { code: "thumbnail_missing" }] }),
    "Dry run checked i: title is over 100 characters; thumbnail_missing.",
  );
  assert.equal(dryRunMessage("i", { valid: false, violations: [] }), "Dry run checked i: validation failed.");
});
