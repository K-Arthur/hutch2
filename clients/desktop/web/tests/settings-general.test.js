import test from "node:test";
import assert from "node:assert/strict";
import { renderGeneralTab } from "../src/shell/views/settings-general.js";

const INFO = { onboarding: { completed: true } };

test("General offers no update controls that the build cannot honour", () => {
  const html = renderGeneralTab({ general: {} }, 29, INFO, {});
  assert.doesNotMatch(html, /general\.auto_updates/);
  assert.doesNotMatch(html, /Check now/);
  assert.doesNotMatch(html, /Install updates by themselves/);
  assert.match(html, /Updates are manual/);
});

test("General renders no disabled-looking switches or buttons in its update section", () => {
  const html = renderGeneralTab({ general: {} }, 29, INFO, {});
  const updates = html.slice(html.indexOf("Updates"), html.indexOf("Keyboard shortcuts"));
  assert.doesNotMatch(updates, /\bdisabled\b/);
  assert.doesNotMatch(updates, /role="switch"/);
});
