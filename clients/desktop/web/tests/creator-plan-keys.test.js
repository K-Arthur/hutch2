import assert from "node:assert/strict";
import test from "node:test";

import { keyIntent } from "../src/shell/creator-plan-keys.js";

const card = { onPlanCard: true, planPhase: "needs_you", draftFirst: true, tag: "ARTICLE" };

test("Enter on a plan that needs you approves the draft, Ctrl or Cmd+Enter approves and renders, Escape rejects", () => {
  assert.deepEqual(keyIntent({ ...card, key: "Enter" }), { type: "plan", action: "approve-draft" });
  assert.deepEqual(keyIntent({ ...card, key: "Enter", ctrl: true }), { type: "plan", action: "approve-render" });
  assert.deepEqual(keyIntent({ ...card, key: "Enter", meta: true }), { type: "plan", action: "approve-render" });
  assert.deepEqual(keyIntent({ ...card, key: "Escape" }), { type: "plan", action: "reject" });
});

test("with draft-first off, plain Enter approves and renders", () => {
  assert.deepEqual(keyIntent({ ...card, draftFirst: false, key: "Enter" }), { type: "plan", action: "approve-render" });
});

test("plan shortcuts never fire from a field, a button, outside the card, or on a plan that is already decided", () => {
  assert.equal(keyIntent({ ...card, key: "Enter", tag: "TEXTAREA" }), null);
  assert.equal(keyIntent({ ...card, key: "Enter", tag: "BUTTON" }), null, "Enter on a focused button presses that button");
  assert.equal(keyIntent({ ...card, key: "Enter", tag: "HUTCH-BUTTON" }), null);
  assert.equal(keyIntent({ ...card, key: "Enter", onPlanCard: false }), null);
  assert.equal(keyIntent({ ...card, key: "Enter", planPhase: "approved" }), null);
  assert.equal(keyIntent({ ...card, key: "Escape", planPhase: "rejected" }), null);
});

test("an open overlay owns the keyboard: Escape closes it, Tab stays inside, plan shortcuts are off", () => {
  for (const overlay of ["qc", "revise", "queue"]) {
    assert.deepEqual(keyIntent({ ...card, overlay, key: "Escape" }), { type: "close-overlay", overlay });
    assert.deepEqual(keyIntent({ ...card, overlay, key: "Tab" }), { type: "trap", back: false });
    assert.deepEqual(keyIntent({ ...card, overlay, key: "Tab", shift: true }), { type: "trap", back: true });
  }
  for (const overlay of ["revise", "queue"]) {
    assert.equal(keyIntent({ ...card, overlay, key: "Enter" }), null, "Enter must not approve the plan behind a dialog");
  }
  assert.deepEqual(keyIntent({ ...card, overlay: "qc", key: "Enter" }), { type: "inspector", action: "confirm" });
});

test("Escape closes an open overlay even when focus has fallen back to the page", () => {
  assert.deepEqual(keyIntent({ overlay: "qc", key: "Escape", tag: "BODY", onPlanCard: false }), { type: "close-overlay", overlay: "qc" });
});

test("the frame inspector keys step through findings and decide, but not while typing a note or on a button", () => {
  const base = { overlay: "qc", tag: "DIV" };
  assert.deepEqual(keyIntent({ ...base, key: "[" }), { type: "inspector", action: "previous" });
  assert.deepEqual(keyIntent({ ...base, key: "]" }), { type: "inspector", action: "next" });
  assert.deepEqual(keyIntent({ ...base, key: "d" }), { type: "inspector", action: "dismiss" });
  assert.deepEqual(keyIntent({ ...base, key: "Enter" }), { type: "inspector", action: "confirm" });
  assert.equal(keyIntent({ ...base, tag: "TEXTAREA", key: "d" }), null);
  assert.equal(keyIntent({ ...base, tag: "BUTTON", key: "Enter" }), null);
  assert.equal(keyIntent({ overlay: "revise", tag: "DIV", key: "d" }), null, "inspector keys belong to the inspector");
});

test("the NLE menu takes 1, 2, 3 and A, and Escape closes it", () => {
  const menu = { menuOpen: true, tag: "BUTTON" };
  assert.deepEqual(keyIntent({ ...menu, key: "1" }), { type: "export", format: "fcpxml" });
  assert.deepEqual(keyIntent({ ...menu, key: "2" }), { type: "export", format: "xmeml" });
  assert.deepEqual(keyIntent({ ...menu, key: "3" }), { type: "export", format: "otio" });
  assert.deepEqual(keyIntent({ ...menu, key: "a" }), { type: "export", format: "all" });
  assert.deepEqual(keyIntent({ ...menu, key: "Escape" }), { type: "menu-close" });
  assert.equal(keyIntent({ ...menu, key: "x" }), null);
});
