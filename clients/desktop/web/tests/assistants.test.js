import test from "node:test";
import assert from "node:assert/strict";
import { renderAssistant, renderAssistants } from "../src/shell/views/assistants.js";

const mail = { id: "mail", name: "Mail", resident: "bean", description: "Email" };
const code = { id: "code", name: "Code", resident: "hex", description: "Code" };

function rowFor(html, id) {
  const start = html.indexOf(`href="#/assistants/${id}"`);
  assert.notEqual(start, -1, `no roster row for ${id}`);
  return html.slice(start, html.indexOf("</a>", start));
}

test("a paused assistant is marked Paused in the roster, a running one is not", () => {
  const html = renderAssistants([{ ...mail, paused: true }, code], null);
  assert.match(rowFor(html, "mail"), /<hutch-badge[^>]*tone="warning"[^>]*>Paused<\/hutch-badge>/);
  assert.ok(!rowFor(html, "code").includes("Paused"));
});

test("the roster row's accessible name says the assistant is paused", () => {
  const html = renderAssistants([{ ...mail, paused: true }, code], null);
  assert.match(rowFor(html, "mail"), /aria-label="Mail, paused, /);
  assert.ok(!/aria-label="Code, paused/.test(html));
});

const caps = (over = {}) => ({
  scope: "all_assistants",
  available: true,
  unavailable_reason: null,
  per_run_usd: 1.5,
  per_day_usd: 5,
  ...over,
});

function page(assistantCaps) {
  return renderAssistant({
    assistant: { ...mail, caps: assistantCaps, capabilities: [], standing_rules: [], memory: {} },
    recent_chats: [],
  });
}

function limitRow(html, label) {
  const match = html.match(new RegExp(`<span>${label}</span><strong>([^<]*)</strong>`));
  assert.ok(match, `no "${label}" row`);
  return match[1];
}

test("the limits card shows the caps in force and says they cover every assistant", () => {
  const html = page(caps());
  assert.equal(limitRow(html, "Daily cap"), "$5.00 / day");
  assert.equal(limitRow(html, "Per-run cap"), "$1.50 / run");
  assert.match(html, /apply to every assistant together/);
  assert.match(html, /href="#\/spend"/);
});

test("a cap that is not set says so instead of naming a default", () => {
  const html = page(caps({ per_day_usd: null, per_run_usd: null }));
  assert.equal(limitRow(html, "Daily cap"), "No cap set");
  assert.equal(limitRow(html, "Per-run cap"), "No cap set");
  assert.ok(!html.includes("Global cap") && !html.includes("Default limit"));
});

test("when the caps cannot be read the card says why and shows no amounts", () => {
  const html = page(caps({ available: false, per_day_usd: null, per_run_usd: null, unavailable_reason: "policy.json is missing" }));
  assert.equal(limitRow(html, "Daily cap"), "Unavailable");
  assert.equal(limitRow(html, "Per-run cap"), "Unavailable");
  assert.match(html, /policy\.json is missing/);
});

test("a view with no caps at all is shown as unavailable, never as a default", () => {
  const html = page(undefined);
  assert.equal(limitRow(html, "Daily cap"), "Unavailable");
  assert.match(html, /were not loaded/);
});
