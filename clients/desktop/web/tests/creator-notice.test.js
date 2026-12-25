import test from "node:test";
import assert from "node:assert/strict";

import { stashNotice, takeNotice } from "../src/shell/creator-notice.js";

test("a notice stashed before a route refresh is handed to the next controller exactly once", () => {
  const ui = {};
  stashNotice(ui, "Removed 2 silences (3.7 s) applied (revision 2).", "");
  assert.deepEqual(takeNotice(ui), { text: "Removed 2 silences (3.7 s) applied (revision 2).", tone: "" });
  assert.equal(takeNotice(ui), null);
});

test("error tone is kept and a newer notice replaces an older stashed one", () => {
  const ui = {};
  stashNotice(ui, "first", "");
  stashNotice(ui, "second", "error");
  assert.deepEqual(takeNotice(ui), { text: "second", tone: "error" });
});

test("empty text is never stashed", () => {
  const ui = {};
  stashNotice(ui, "", "");
  assert.equal(takeNotice(ui), null);
});
