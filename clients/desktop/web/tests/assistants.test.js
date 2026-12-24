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

function rulesPage(extra) {
  return renderAssistant({
    assistant: { ...mail, caps: caps(), capabilities: [], standing_rules: [], memory: {}, ...extra },
    recent_chats: [],
  });
}

const rule = (over = {}) => ({
  id: "rule-1",
  label: "write · app: notes",
  state: "active",
  created_at: "2026-12-01T12:00:00Z",
  ...over,
});

test("standing rules are labelled as applying to every assistant", () => {
  const html = rulesPage({ standing_rules: [rule()] });
  assert.match(html, /These rules apply to every assistant, not only Mail/);
  assert.match(html, /write · app: notes/);
  assert.ok(!html.includes("for this assistant yet"));
});

test("a rule shows when it was made and what it does now", () => {
  const html = rulesPage({
    standing_rules: [rule(), rule({ id: "rule-2", state: "revoked" }), rule({ id: "rule-3", state: "exhausted" })],
  });
  assert.match(html, /Made Dec 1/);
  assert.match(html, />Always allow</);
  assert.match(html, />Revoked</);
  assert.match(html, />Used up</);
});

test("no rules says so plainly, and does not claim they belong to this assistant", () => {
  const html = rulesPage({ standing_rules: [] });
  assert.match(html, /No standing rules yet/);
  assert.ok(!html.includes("for this assistant"));
});

test("a rule list that could not be read shows the error, not an empty list", () => {
  const html = rulesPage({ standing_rules: [], standing_rules_error: "Standing rules could not be read: rule store is locked" });
  assert.match(html, /role="alert"[^>]*>[^<]*rule store is locked/);
  assert.ok(!html.includes("No standing rules yet"));
});

function memoryPage(memory) {
  return renderAssistant({
    assistant: { ...mail, caps: caps(), capabilities: [], standing_rules: [], memory },
    recent_chats: [],
  });
}

test("the memory card counts lines, not notes", () => {
  assert.match(memoryPage({ preview: "# Mail", line_count: 3 }), />3 lines</);
  assert.match(memoryPage({ preview: "# Mail", line_count: 1 }), />1 line</);
  assert.ok(!memoryPage({ preview: "# Mail", line_count: 3 }).includes("3 notes"));
});

test("an empty memory still says so", () => {
  const html = memoryPage({ preview: "", line_count: 0 });
  assert.match(html, /No personal notes recorded yet/);
  assert.match(html, />0 lines</);
});

test("a memory file that could not be read shows the error, not an empty memory", () => {
  const html = memoryPage({ preview: "", line_count: 0, error: "cannot read /x/mail.md: invalid UTF-8" });
  assert.match(html, /role="alert"[^>]*>[^<]*cannot read \/x\/mail\.md/);
  assert.ok(!html.includes("No personal notes recorded yet"));
  assert.doesNotMatch(html, /\d+ lines?</, "an unreadable file has no line count, not 0 lines");
});
