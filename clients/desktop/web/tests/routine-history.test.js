import test from "node:test";
import assert from "node:assert/strict";
import { renderHistory } from "../src/shell/views/routine-history.js";

const view = {
  items: [
    { when: "2026-12-25T23:00:00Z", started_by: "Schedule", attempt: "2 of 3", note: "provider_timeout", warn: false,
      result: { run: "Retrying", result: null, tone: "warn" } },
    { when: "2026-12-11T23:00:00Z", started_by: "You · Run now", attempt: "1 of 3", warn: true,
      note: "It may have gone through, so Hutch will not try it again by itself.",
      result: { run: "Ran", result: "Result unknown", tone: "warn" } },
  ],
  last_30_days: { runs: 2, succeeded: 0, failed: 0, unknown: 1, skipped: 0 },
};

test("history lists when, who started it, the result and the attempt (Figma AI06)", () => {
  const html = renderHistory(view, new Date("2026-12-28T12:00:00Z"));
  assert.match(html, /role="columnheader">Started by</);
  assert.match(html, /Schedule/);
  assert.match(html, /You · Run now/);
  assert.match(html, /2 of 3/);
  assert.match(html, /<span class="routine-dot" data-tone="warn"><\/span>Result unknown/);
  assert.ok(!html.includes("Ran <span"), "one status indicator only");
  assert.match(html, /data-tone="warn">It may have gone through/);
  assert.match(html, /<dt>Result unknown<\/dt><dd>1<\/dd>/);
});

test("an empty history says how runs appear, and what it shows is escaped", () => {
  assert.match(renderHistory({ items: [] }), /No runs yet/);
  const nasty = { items: [{ ...view.items[0], note: "<img src=x>", started_by: "<b>" }] };
  const html = renderHistory(nasty);
  assert.ok(!html.includes("<img"), html);
  assert.ok(!html.includes("<b>"), html);
});
