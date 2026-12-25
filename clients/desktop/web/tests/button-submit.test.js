import test from "node:test";
import assert from "node:assert/strict";

import { forwardFormAction } from "../src/components/button-submit.js";

function host({ type, disabled = false, loading = false, form = {} } = {}) {
  return {
    getAttribute: (name) => (name === "type" ? type ?? null : null),
    hasAttribute: (name) => (name === "disabled" ? disabled : name === "loading" ? loading : false),
    closest: (selector) => (selector === "form" ? form : null),
  };
}

test("a submit hutch-button submits its light-DOM form, since its inner button is trapped in the shadow root", () => {
  let submitted = 0;
  const form = { requestSubmit: () => { submitted += 1; }, reset() { throw new Error("no reset"); } };
  assert.equal(forwardFormAction(host({ type: "submit", form }), { defaultPrevented: false }), true);
  assert.equal(submitted, 1);
});

test("a reset hutch-button resets the form", () => {
  let resets = 0;
  const form = { requestSubmit() { throw new Error("no submit"); }, reset: () => { resets += 1; } };
  assert.equal(forwardFormAction(host({ type: "reset", form }), { defaultPrevented: false }), true);
  assert.equal(resets, 1);
});

test("plain, disabled, loading, prevented or form-less buttons do nothing", () => {
  const form = { requestSubmit() { throw new Error("must not submit"); }, reset() { throw new Error("must not reset"); } };
  assert.equal(forwardFormAction(host({ form }), { defaultPrevented: false }), false);
  assert.equal(forwardFormAction(host({ type: "button", form }), { defaultPrevented: false }), false);
  assert.equal(forwardFormAction(host({ type: "submit", disabled: true, form }), { defaultPrevented: false }), false);
  assert.equal(forwardFormAction(host({ type: "submit", loading: true, form }), { defaultPrevented: false }), false);
  assert.equal(forwardFormAction(host({ type: "submit", form }), { defaultPrevented: true }), false);
  assert.equal(forwardFormAction(host({ type: "submit", form: null }), { defaultPrevented: false }), false);
});
