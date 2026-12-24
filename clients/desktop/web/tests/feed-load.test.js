import test from "node:test";
import assert from "node:assert/strict";
import { renderFeed } from "../src/shell/views/feed.js";

const feed = (over = {}) => ({
  first_run: false,
  instructions: "Rust jobs",
  interests: ["Rust jobs"],
  looked_at: "09:00",
  next_look: "Tomorrow 09:00",
  cost_today: "$0.00",
  cards: [],
  muted_sources: [],
  ...over,
});

test("a feed whose live runs could not be read says so and does not claim it is quiet", () => {
  const html = renderFeed(feed({ runs_error: "The run list could not be read: transcript store is locked" }));
  assert.match(html, /role="alert"[^>]*>[^<]*Can't load live runs[^<]*transcript store is locked/);
  assert.ok(!html.includes("The feed is quiet"));
});

test("with cards and a runs error the cards still show beside the warning", () => {
  const card = { id: "brief-1", type: "facts", kind: "PRIORITY", title: "Pay the invoice", body: "From the brief", actions: [] };
  const html = renderFeed(feed({ runs_error: "The run list could not be read: x", cards: [card] }));
  assert.match(html, /Can't load live runs/);
  assert.match(html, /Pay the invoice/);
});

test("a readable feed has no run warning and an empty one is quiet", () => {
  const html = renderFeed(feed({ runs_error: null }));
  assert.ok(!html.includes("Can't load live runs"));
  assert.match(html, /The feed is quiet/);
});
