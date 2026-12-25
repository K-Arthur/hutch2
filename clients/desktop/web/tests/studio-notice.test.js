import test from "node:test";
import assert from "node:assert/strict";

import { itemLabel, setStudioNotice } from "../src/shell/studio-notice.js";

function element() {
  return { textContent: "", dataset: {} };
}

test("a notice set after a route refresh lands in the live view, not the detached old one", () => {
  const stale = element();
  const live = element();
  const detachedMain = { isConnected: false, querySelector: () => stale };
  const doc = { querySelector: (selector) => (selector === "[data-studio-notice]" ? live : null) };
  setStudioNotice(detachedMain, "Approved & scheduled Behind the build.", "", doc);
  assert.equal(live.textContent, "Approved & scheduled Behind the build.");
  assert.equal(stale.textContent, "", "the detached element is left alone");
});

test("a connected main is used directly and the tone is applied", () => {
  const inside = element();
  const main = { isConnected: true, querySelector: () => inside };
  setStudioNotice(main, "Approve is blocked.", "error", { querySelector: () => null });
  assert.equal(inside.textContent, "Approve is blocked.");
  assert.equal(inside.dataset.tone, "error");
});

test("a missing notice element is not an error", () => {
  assert.doesNotThrow(() => setStudioNotice({ isConnected: false, querySelector: () => null }, "x", "", { querySelector: () => null }));
});

test("messages name the post by its title or text, never a raw item id", () => {
  assert.equal(itemLabel({ item_id: "item_1_2", copy: { title: "Behind the build" } }), "Behind the build");
  assert.equal(itemLabel({ item_id: "item_1_3", copy: { text: "5 lessons from v1" } }), "5 lessons from v1");
  assert.equal(itemLabel({ item_id: "item_1_4", copy: {} }), "this post");
  assert.equal(itemLabel(null), "this post");
});
