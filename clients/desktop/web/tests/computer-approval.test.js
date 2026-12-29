import test from "node:test";
import assert from "node:assert/strict";
import { approvalCardHtml } from "../src/shell/approval-view.js";
import { renderApprovals } from "../src/shell/views/approvals.js";

function computerCard(overrides = {}) {
  return {
    id: "ap-picture-1",
    run_id: "run-1",
    state: "pending",
    kind: "computer",
    action_class: "network",
    action_tool: "hutch.computer_click",
    bot_id: "research",
    target_kind: "url",
    target_value: "https://shop.example.com/item/42",
    options: ["approve_once", "allow_run", "deny"],
    requested_at: "2026-12-28T14:02:00Z",
    expires_at: "2026-12-28T14:32:00Z",
    computer: {
      sentence: "Click “Add to cart” on shop.example.com",
      class: "network",
      actor: "Research",
      intent: "check if the oak desk is in stock and put it in the cart",
      target: { role: "button", name: "Add to cart", url: "https://shop.example.com/item/42" },
      box: { x: 10, y: 20, width: 80, height: 22 },
      screenshot: {
        artifact_id: "shot-1-1",
        sha256: "a".repeat(64),
        bytes: 1024,
        width: 1280,
        height: 720,
        mime: "image/png",
        expires_at: "2027-01-04T14:02:00Z",
        redacted: true,
        data_uri: "data:image/png;base64,iVBORw0KGgo=",
      },
    },
    ...overrides,
  };
}

test("a computer approval renders its redacted picture, target and actions", () => {
  const html = approvalCardHtml(computerCard());
  assert.match(html, /data-kind="computer"/);
  assert.match(html, /hutch-computer-approval-card/);
  assert.match(html, /src="data:image\/png;base64,iVBORw0KGgo="/);
  assert.match(html, /alt="Screenshot of https:\/\/shop\.example\.com\/item\/42 with the Add to cart button outlined"/);
  assert.match(html, /Click “Add to cart” on shop\.example\.com/);
  assert.match(html, /button “Add to cart” · https:\/\/shop\.example\.com\/item\/42/);
  assert.match(html, /intent="check if the oak desk is in stock and put it in the cart"/);
  assert.match(html, /&quot;decision&quot;:&quot;allow_run&quot;/);
  assert.match(html, /Allow on this site for this run/);
});

test("a computer approval without a picture says so and never shows private pictures", () => {
  const noShot = computerCard({ computer: { ...computerCard().computer, screenshot: null } });
  assert.match(approvalCardHtml(noShot), /No picture was kept for this step\./);
  const privateCard = computerCard({ private: true, computer: { ...computerCard().computer, screenshot: null } });
  assert.match(approvalCardHtml(privateCard, "", false, false, true), /Private run · no image kept/);
});

test("a hostile page target is escaped in the computer card", () => {
  const evil = computerCard({
    computer: {
      ...computerCard().computer,
      target: { role: "button", name: '<img src=x onerror=alert(1)>', url: "https://shop.example.com/" },
      sentence: "<script>alert(1)</script>",
    },
  });
  const html = approvalCardHtml(evil);
  assert.doesNotMatch(html, /<script>alert/);
  assert.doesNotMatch(html, /<img src=x/);
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
});

test("the approvals rail lists active run grants and what is never allowed", () => {
  const view = {
    available: true,
    cards: [computerCard()],
    grants: [{ run_id: "run-1", bot_id: "research", action_class: "network", domain: "shop.example.com", granted_at: "2026-12-28T14:02:00Z" }],
    settings: { batch_low_risk: true },
    regret: { available: false, reason: "none" },
  };
  const html = renderApprovals(view, { query: new Map() }, {}, "", false);
  assert.match(html, /data-computer-grants/);
  assert.match(html, /research · shop\.example\.com/);
  assert.match(html, /data-grant-end="run-1"/);
  assert.match(html, /data-computer-never/);
  assert.match(html, /Pay, sign, delete/);
});
