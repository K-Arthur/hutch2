import test from "node:test";
import assert from "node:assert/strict";
import { renderApprovals } from "../src/shell/views/approvals.js";
import { detailView } from "../src/shell/approval-detail-view.js";
import { permissionDialogHtml } from "../src/shell/approval-permission-dialog.js";
import { inboxCard } from "../src/shell/approval-inbox-view.js";
import { permissionScope, standingRuleFor } from "../src/shell/approval-format.js";

function future(minutes = 5) {
  return new Date(Date.now() + minutes * 60000).toISOString();
}

function card(overrides = {}) {
  return {
    id: "approval-1",
    run_id: "run-1",
    state: "pending",
    action_class: "write",
    action_tool: "file_write",
    target_kind: "path",
    target_value: "notes.txt",
    command: null,
    summary: "path: notes.txt",
    summary_truncated: false,
    requested_at: new Date(Date.now() - 120000).toISOString(),
    expires_at: future(4),
    policy_reason: "park_new_consequential_action",
    decision_id: "decision-1",
    bot_id: "hutch",
    risk: { level: "Medium", reason: "Changes one file on this computer." },
    scope: "notes.txt",
    sensitive: { hidden: 0, note: "No secrets." },
    what: {
      title: "Hutch wants to write notes.txt",
      text: "Write notes.txt inside the workspace.",
      preview: "path: notes.txt",
      preview_full: "path: notes.txt",
      preview_more_chars: 0,
      tool: "file_write",
      missing: false,
    },
    why: { text: "Writing a file is consequential.", reason_code: "park_new_consequential_action", source_record: { type: "policy.decision" } },
    cost: { status: "missing", text: "Not recorded" },
    consequence: { text: "Approve once writes notes.txt exactly once." },
    recommendation: { supported: true, label: "Approve once", reason: "No cost recorded yet.", text: "Hutch recommends Approve once" },
    batching: { low_risk: true, batched: true, text: "Batched for the morning brief" },
    options: ["approve_once", "approve_class", "deny"],
    ...overrides,
  };
}

test("inbox card shows the approved compact hierarchy and never offers barred grants", () => {
  const html = inboxCard(card());
  assert.match(html, /Waiting on you/);
  assert.match(html, /Hutch wants to write notes\.txt/);
  assert.match(html, /Tool file_write · class write · notes\.txt/);
  assert.match(html, /Medium risk/);
  assert.match(html, /Always allow…/);
  assert.match(html, /href="#\/approvals\?approval=approval-1"/);

  const barred = inboxCard(card({ action_class: "delete", action_tool: "shell", target_value: "build output", risk: { level: "High" }, options: ["approve_once", "deny"] }));
  assert.doesNotMatch(barred, /Always allow/);
  assert.match(barred, /one-time only — delete is never remembered/);
  assert.match(barred, /kind="danger"/);
});

test("inbox overview shows waiting count, remembered permissions and waiting guidance", () => {
  const view = { available: true, cards: [card()], settings: { batch_low_risk: true }, regret: { available: true, approved_decisions: 0, undone: 0, label: "0 of 0", definition: "Approvals later undone", window_days: 30, source: "store" } };
  const html = renderApprovals(view, { query: new URLSearchParams("") }, {}, "", false);
  assert.match(html, /1 waiting on you/);
  assert.match(html, /1 request/);
  assert.match(html, /Remembered permissions/);
  assert.match(html, /Waiting now/);
  assert.match(html, /Oldest request arrived/);
  assert.match(html, /Settings · Rules/);
  assert.doesNotMatch(html, /Approvals are not available/);
});

test("detail view renders arguments, hidden sensitive values, and no always-allow for delete", () => {
  const longCommand = "rm -rf ./build/cache " + "x".repeat(320);
  const detail = card({
    action_class: "delete",
    action_tool: "shell",
    target_kind: "command",
    target_value: longCommand,
    command: longCommand,
    summary: "command: rm -rf cache",
    scope: longCommand,
    options: ["approve_once", "deny"],
    sensitive: { hidden: 1, note: "Hutch hides values that look like passwords, tokens or keys." },
    what: {
      title: "Hutch wants to delete build output",
      text: "Delete three build folders inside the workspace.",
      preview: "rm -rf ./build/cache …",
      preview_full: longCommand,
      preview_more_chars: 300,
      tool: "shell",
      missing: false,
    },
  });
  const html = detailView(detail);
  assert.match(html, /What will happen/);
  assert.match(html, /Arguments · long command/);
  assert.match(html, /Show full command/);
  assert.match(html, /Sensitive values hidden · 1/);
  assert.match(html, /Why it parked/);
  assert.match(html, /After you decide/);
  assert.match(html, /Request details/);
  assert.match(html, /Always allow is not offered for delete actions/);
  assert.doesNotMatch(html, /data-decision="approve_class"/);
  assert.match(html, /kind="danger"/);
});

test("permission dialog shows one-time versus seven-day scope semantics", () => {
  const html = permissionDialogHtml(card());
  assert.match(html, /Allow future writes on notes\.txt\?/);
  assert.match(html, /Only this request/);
  assert.match(html, /Allow future writes on notes\.txt/);
  assert.match(html, /Maximum uses[\s\S]*100/);
  assert.match(html, /Stays one-time/);
  assert.match(html, /Pay, sign, delete and new sends can never be remembered/);
  assert.match(html, /data-dialog-decision="approve_once"/);
  assert.match(html, /data-dialog-decision="approve_class"/);

  const execute = card({ action_class: "execute", action_tool: "shell", target_kind: "command", target_value: "rm -rf cache", scope: "rm -rf cache", options: ["approve_once", "approve_class", "deny"] });
  const classDialog = permissionDialogHtml(execute);
  assert.match(classDialog, /Allow future execute actions\?/);
  assert.match(classDialog, /any execute action on this computer/);
  assert.doesNotMatch(classDialog, /rm -rf cache only/);
});

test("standing rule payload matches the scope the dialog shows", () => {
  const write = card();
  assert.deepEqual(permissionScope(write), { kind: "path", value: "notes.txt", label: "notes.txt" });
  const rule = standingRuleFor(write, Date.parse("2026-12-28T00:00:00Z"));
  assert.equal(rule.action_class, "write");
  assert.equal(rule.scope_kind, "path");
  assert.equal(rule.scope_value, "notes.txt");
  assert.equal(rule.max_uses, 100);
  assert.equal(rule.expires_at, "2027-01-04T00:00:00.000Z");

  const execute = card({ action_class: "execute", target_kind: "command", target_value: "rm -rf cache" });
  assert.equal(permissionScope(execute).kind, "action_class");
  assert.equal(standingRuleFor(execute).scope_kind, "action_class");
  assert.equal(standingRuleFor(execute).scope_value, "execute");

  const network = card({ action_class: "network", target_kind: "url", target_value: "https://example.test/status" });
  assert.deepEqual(permissionScope(network), { kind: "domain", value: "example.test", label: "example.test" });

  assert.equal(standingRuleFor(card({ action_class: "" })), null);
  const blankPath = card({ action_class: "write", target_kind: "path", target_value: "  " });
  assert.deepEqual(permissionScope(blankPath), { kind: "action_class", value: "write", label: "any write action" });
  assert.equal(standingRuleFor(blankPath).scope_kind, "action_class");
  assert.equal(standingRuleFor(blankPath).scope_value, "write");
  const blocked = permissionDialogHtml(card({ action_class: "" }));
  assert.match(blocked, /Future permission not available for this request/);
  assert.match(blocked, /data-dialog-decision="approve_class" disabled/);
});

test("settled rows and error states use real state words without inventing a decision", () => {
  const approved = card({ state: "approved", decision: "approve_once", decided_by: "telegram", decided_at: new Date().toISOString() });
  const html = renderApprovals(
    { available: true, cards: [approved], settings: { batch_low_risk: true }, regret: { available: true, approved_decisions: 1, undone: 0, label: "0 of 1", definition: "Approvals later undone", window_days: 30, source: "store" } },
    { query: new URLSearchParams("") },
    {},
    "",
    false,
  );
  assert.match(html, /All caught up/);
  assert.match(html, /Approved once on Telegram at/);
  assert.match(html, /executed once/);

  const offline = renderApprovals(null, { query: new URLSearchParams("") }, {}, "channel_unavailable: daemon not reachable", false);
  assert.match(offline, /Cannot reach the engine/);
  assert.match(offline, /Disconnected/);
  assert.match(offline, /data-approvals-retry/);

  const unavailable = renderApprovals(null, { query: new URLSearchParams("") }, {}, "policy.json is missing", false);
  assert.match(unavailable, /Approvals are not available/);
  assert.match(unavailable, /Open Settings/);
});
