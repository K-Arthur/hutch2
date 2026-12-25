import test from "node:test";
import assert from "node:assert/strict";

import {
  PLATFORM_FILTERS,
  STATE_FILTERS,
  STATE_LABELS,
  filterItems,
  selectedItem,
} from "../src/shell/views/studio-model.js";

const item = (id, platform, state, extra = {}) => ({ item_id: id, platform, state, ...extra });
const ITEMS = [
  item("a", "youtube_short", "scheduled"),
  item("b", "instagram_reel", "review"),
  item("c", "tiktok_video", "drafted_in_app"),
  item("d", "tiktok_video", "published"),
  item("e", "youtube_long", "failed"),
  item("f", "x_post", "missed"),
  item("g", "bluesky_post", "publishing"),
  item("h", "youtube_short", "idea"),
];

test("the state chips are the eight in the design and every state has one", () => {
  assert.deepEqual(
    STATE_FILTERS.map((f) => f.label),
    ["All", "Idea", "Draft", "Review", "Scheduled", "Published", "Inbox draft", "Failed"],
  );
  const covered = new Set(STATE_FILTERS.flatMap((f) => f.states || []));
  for (const state of Object.keys(STATE_LABELS)) assert.ok(covered.has(state), `${state} has a chip`);
});

test("Inbox draft is its own filter and is not folded into Published", () => {
  const inbox = filterItems(ITEMS, { stateFilter: "drafted_in_app" }).map((i) => i.item_id);
  assert.deepEqual(inbox, ["c"]);
  const published = filterItems(ITEMS, { stateFilter: "published" }).map((i) => i.item_id);
  assert.deepEqual(published, ["d"]);
});

test("Failed also shows missed slots and Scheduled shows posts being published", () => {
  assert.deepEqual(filterItems(ITEMS, { stateFilter: "failed" }).map((i) => i.item_id), ["e", "f"]);
  assert.deepEqual(filterItems(ITEMS, { stateFilter: "scheduled" }).map((i) => i.item_id), ["a", "g"]);
});

test("platform chips are All platforms, YouTube, Instagram, TikTok and Other", () => {
  assert.deepEqual(
    PLATFORM_FILTERS.map((f) => f.label),
    ["All platforms", "YouTube", "Instagram", "TikTok", "Other"],
  );
  assert.deepEqual(filterItems(ITEMS, { platformFilter: "youtube" }).map((i) => i.item_id), ["a", "e", "h"]);
  assert.deepEqual(filterItems(ITEMS, { platformFilter: "tiktok" }).map((i) => i.item_id), ["c", "d"]);
  assert.deepEqual(filterItems(ITEMS, { platformFilter: "other" }).map((i) => i.item_id), ["f", "g"]);
});

test("state and platform filters combine and unknown ids fall back to All", () => {
  assert.deepEqual(filterItems(ITEMS, { stateFilter: "published", platformFilter: "tiktok" }).map((i) => i.item_id), ["d"]);
  assert.equal(filterItems(ITEMS, { stateFilter: "nope", platformFilter: "nope" }).length, ITEMS.length);
});

test("the inspector shows the picked item, else the first slot waiting for approval", () => {
  const overview = { plans: [{ plan_id: "p", items: ITEMS }] };
  assert.equal(selectedItem(overview, { selectedItemId: "d" }).item_id, "d");
  assert.equal(selectedItem(overview, {}).item_id, "a");
  assert.equal(selectedItem({ plans: [] }, {}), null);
  assert.equal(selectedItem(overview, { stateFilter: "published" }).item_id, "d");
});
