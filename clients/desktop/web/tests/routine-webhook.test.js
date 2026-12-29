import test from "node:test";
import assert from "node:assert/strict";
import { renderWebhook } from "../src/shell/views/routine-webhook.js";
import { renderRoutines } from "../src/shell/views/routines.js";

const view = {
  bot_id: "research", path: "/orders", address: "http://127.0.0.1:7421/hooks/orders",
  token_set: true, token_created_at: "2026-12-27T10:00:00Z",
  deliveries: [
    { at: "2026-12-28T09:12:40Z", outcome: "Accepted", tone: "ok", bytes: 1229, key: true },
    { at: "2026-12-28T08:03:02Z", outcome: "Too large", tone: "bad", bytes: 217088, key: false },
  ],
};
const now = new Date("2026-12-28T12:00:00Z");

test("the panel shows the address, how to call it and the last deliveries (Figma AI05)", () => {
  const html = renderWebhook(view, { assistantName: "Research", now });
  assert.match(html, /http:\/\/127\.0\.0\.1:7421\/hooks\/orders/);
  assert.match(html, /POST \/hooks\/orders/);
  assert.match(html, /X-Hutch-Hook-Token: &lt;token&gt;  \(header only\)/);
  assert.match(html, /Local only/);
  assert.match(html, /with key · 1\.2 KB/);
  assert.match(html, /no key · 212\.0 KB/);
  assert.match(html, /data-tone="bad"><\/span>Too large/);
  assert.match(html, /cannot show it again/);
  const changed = renderWebhook({ ...view, deliveries: [{ at: view.deliveries[0].at, outcome: "Token made", tone: "quiet", change: true }] }, { now });
  assert.match(changed, /from this app/);
  assert.ok(!changed.includes("no key"));
  assert.ok(!html.includes("data-webhook-token"), "no token is shown unless one was just made");
});

test("a just-made token is shown once with a warning, and rotating or removing asks twice", () => {
  const made = renderWebhook(view, { issued: { token: "hk_once" }, now });
  assert.match(made, /Copy the token now/);
  assert.match(made, /data-webhook-token>hk_once</);
  const first = renderWebhook(view, { now });
  assert.match(first, /data-webhook-ask="issue">Rotate token/);
  assert.ok(!first.includes('data-webhook-act="issue"'));
  assert.match(renderWebhook(view, { confirming: "issue", now }), /data-webhook-act="issue">Make a new token<\/hutch-button><span class="modal-note">The old token stops working at once/);
  assert.match(renderWebhook(view, { confirming: "revoke", now }), /data-webhook-act="revoke">Remove the token/);
  assert.match(renderWebhook({ ...view, token_set: false }, { now }), /every call to this address is refused/);
});

test("what the panel shows is escaped", () => {
  const html = renderWebhook({ ...view, address: "<img src=x>", deliveries: [{ ...view.deliveries[0], outcome: "<b>x</b>" }] },
    { assistantName: "<script>", issued: { token: "<i>t</i>" }, now });
  for (const bad of ["<img", "<b>", "<script>", "<i>"]) assert.ok(!html.includes(bad), bad);
});

test("a webhook trigger row opens its panel; other trigger rows do not", () => {
  const rows = [
    { id: "bot-trigger-research-0", source: "trigger", name: "Research (webhook trigger)", assistant_id: "research",
      assistant_name: "Research", hook_path: "/orders", schedule: "When something posts to /hooks/orders", enabled: true, status: "Active" },
    { id: "bot-trigger-research-1", source: "trigger", name: "Research (file trigger)", assistant_id: "research",
      assistant_name: "Research", hook_path: null, schedule: "When file fires", enabled: true, status: "Active" },
  ];
  const html = renderRoutines(rows, [{ id: "research", name: "Research" }], now);
  assert.match(html, /data-webhook-bot="research" data-webhook-path="\/orders"/);
  assert.equal((html.match(/data-webhook-bot=/g) || []).length, 1);
});
