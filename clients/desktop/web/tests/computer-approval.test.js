import test from "node:test";
import assert from "node:assert/strict";
import { approvalCardHtml } from "../src/shell/approval-view.js";
import { renderApprovals } from "../src/shell/views/approvals.js";
import { inboxCard } from "../src/shell/approval-inbox-view.js";
import { detailView } from "../src/shell/approval-detail-view.js";
import { computerOptions } from "../src/shell/approval-computer-view.js";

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

function newComputerCard(overrides = {}) {
  return {
    id: "hutch-approval-ah02",
    run_id: "run-ah02",
    state: "pending",
    kind: "computer",
    action_class: "network",
    action_tool: "hutch.computer_click",
    bot_id: "research",
    target_kind: "url",
    target_value: "https://shop.example.com/item/42",
    options: ["approve_once", "allow_run", "deny"],
    requested_at: "2026-12-29T10:00:00Z",
    expires_at: "2026-12-29T10:30:00Z",
    bot_id: "research",
    what: { title: 'click button "Add to cart"', text: 'click button "Add to cart"' },
    why: { text: "A click on this site needs your answer." },
    consequence: { text: "Hutch clicks once and records a receipt." },
    cost: { status: "unknown", text: "Unknown" },
    recommendation: { supported: false, reason: "No recommendation" },
    risk: { level: "Medium", reason: "Makes a network request." },
    scope: "https://shop.example.com/item/42",
    computer: {
      sentence: "Click “Add to cart” on shop.example.com",
      class: "network",
      actor: "Research",
      intent: "check if the oak desk is in stock and put it in the cart",
      target: { role: "button", name: "Add to cart", url: "https://shop.example.com/item/42" },
      box: { x: 10, y: 20, width: 80, height: 22 },
      screenshot: {
        artifact_id: "shot-ah02",
        sha256: "a".repeat(64),
        bytes: 2048,
        width: 1280,
        height: 633,
        mime: "image/png",
        expires_at: "2027-01-05T10:00:00Z",
        redacted: true,
        data_uri: "data:image/png;base64,iVBORw0KGgo=",
      },
    },
    ...overrides,
  };
}

test("AH02/AH03 computer inbox shows the picture, target and allow_run without always-allow", () => {
  const card = newComputerCard();
  const html = inboxCard(card);
  assert.match(html, /data-kind="computer"/);
  assert.match(html, /src="data:image\/png;base64,iVBORw0KGgo="/);
  assert.match(html, /alt="Screenshot of https:\/\/shop\.example\.com\/item\/42 with the Add to cart button outlined"/);
  assert.match(html, /Click “Add to cart” on shop\.example\.com/);
  assert.match(html, /button “Add to cart” · shop\.example\.com\/item\/42/);
  assert.match(html, /data-decision="approve_once"[^>]*>Allow once</);
  assert.match(html, /data-decision="allow_run"[^>]*>Allow on this site for this run</);
  assert.match(html, /data-decision="deny"[^>]*>Deny</);
  assert.doesNotMatch(html, /Always allow/);
  assert.deepEqual(computerOptions(card).map((o) => o.decision), ["approve_once", "allow_run", "deny"]);
});

test("AH02/AH03 computer detail keeps the picture and explains the run-only grant", () => {
  const html = detailView(newComputerCard());
  assert.match(html, /src="data:image\/png;base64,iVBORw0KGgo="/);
  assert.match(html, /data-computer-sentence/);
  assert.match(html, /data-decision="allow_run"/);
  assert.match(html, /approval-computer-sections/);
  assert.match(html, /Details/);
  assert.match(html, /For this run only/);
  assert.match(html, /one site for this run/);
  assert.doesNotMatch(html, /data-decision="approve_class"/);
  assert.doesNotMatch(html, /Always allow…/);
});

test("AH03 approvals rail lists run grants with End and what is never allowed", () => {
  const view = {
    available: true,
    cards: [newComputerCard()],
    grants: [
      { run_id: "run-ah02", bot_id: "research", action_class: "network", domain: "shop.example.com", granted_at: "2026-12-29T10:01:00Z" },
    ],
    settings: { batch_low_risk: true },
    regret: { available: true, approved_decisions: 0, undone: 0, label: "0 of 0 approved decisions later undone (0%)", note: "no undo records yet", definition: "Approvals later undone (regret rate)", window_days: 30, source: "transcript store" },
  };
  const html = renderApprovals(view, { query: new Map() }, {}, "", false);
  assert.match(html, /data-computer-grants/);
  assert.match(html, /data-grant-end="run-ah02"/);
  assert.match(html, /research · shop\.example\.com/);
  assert.match(html, /data-computer-never/);
  assert.match(html, /Pay, sign, delete/);
  assert.match(html, /Password fields/);
  assert.doesNotMatch(html, /Remembered permissions/);
  assert.doesNotMatch(html, /Waiting now/);
});

test("new computer cards never show private pictures and escape hostile targets", () => {
  const privateCard = newComputerCard({
    private: true,
    computer: { ...newComputerCard().computer, screenshot: { ...newComputerCard().computer.screenshot, data_uri: "data:image/png;base64,PRIVATE" } },
  });
  const privateHtml = inboxCard(privateCard);
  assert.match(privateHtml, /Private run · no image kept/);
  assert.doesNotMatch(privateHtml, /PRIVATE/);
  const noShot = newComputerCard({ computer: { ...newComputerCard().computer, screenshot: null } });
  assert.match(inboxCard(noShot), /No picture was kept for this step\./);
  const evil = newComputerCard({
    computer: {
      ...newComputerCard().computer,
      sentence: "<script>alert(1)</script>",
      target: { role: "button", name: '<img src=x onerror=alert(1)>', url: "https://shop.example.com/" },
    },
  });
  const html = inboxCard(evil);
  assert.doesNotMatch(html, /<script>alert/);
  assert.doesNotMatch(html, /<img src=x/);
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
});

test("upload and download computer actions use their own labels and no standing rule", () => {
  const upload = newComputerCard({ action_class: "send", options: ["approve_once", "deny"], computer: { ...newComputerCard().computer, class: "send" } });
  const uploadHtml = inboxCard(upload);
  assert.match(uploadHtml, /data-decision="approve_once"[^>]*>Send once</);
  assert.doesNotMatch(uploadHtml, /allow_run/);
  assert.doesNotMatch(uploadHtml, /approve_class/);
  const download = newComputerCard({ action_class: "write", action_tool: "hutch.computer_download", options: ["approve_once", "deny"], computer: { ...newComputerCard().computer, class: "write" } });
  const downloadHtml = inboxCard(download);
  assert.match(downloadHtml, /wants to download a file/);
  assert.doesNotMatch(downloadHtml, /allow_run/);
});

