import test from "node:test";
import assert from "node:assert/strict";
import { buildConversation, buildCommands, parsePlanSteps, runStatus } from "../src/shell/coding-events.js";
import { changesPayload, checksSummary, parsePatch } from "../src/shell/coding-diff.js";
import { codingClient, codingProblemText } from "../src/shell/coding-api.js";
import { parseHash, navForRoute } from "../src/shell/router.js";
import { renderNewSession } from "../src/shell/views/coding-new.js";

test("coding routes parse and map to the Code navigation", () => {
  assert.equal(parseHash("#/code").name, "code");
  assert.equal(parseHash("#/code/new?workspace=ws-1").name, "code-new");
  assert.equal(parseHash("#/code/sessions/cs-1?tab=changes").name, "code-session");
  assert.equal(parseHash("#/code/sessions/cs-1?tab=changes").id, "cs-1");
  assert.equal(navForRoute({ name: "code-session" }), "code");
});

test("conversation reads real tool, approval and streaming records", () => {
  const detail = {
    run: { id: "r1", prompt: "Fix it", state: "completed", terminal: true, created_at: "2026-12-28T00:00:00Z" },
    events: [
      { store_seq: 2, type: "tool.proposed", payload: { tool_call_id: "t1", tool_name: "shell", raw_input: { command: "cargo test" }, proposed_at: "2026-12-28T00:00:01Z" } },
      { store_seq: 3, type: "approval.requested", payload: { approval_id: "a1", action: { class: "execute", tool: "shell" }, target: { value: "cargo test" }, summary: "cargo test", options: [] } },
      { store_seq: 4, type: "approval.decided", payload: { approval_id: "a1", decision: "approve_once" } },
      { store_seq: 5, type: "tool.executed", payload: { tool_call_id: "t1", tool_name: "shell", status: "completed", started_at: "2026-12-28T00:00:01Z", ended_at: "2026-12-28T00:00:02Z", result: { output: "ok" }, receipt: { outcome: "executed" } } },
      { store_seq: 6, type: "run.ended", payload: { content: "All fixed.", stop_reason: "end_turn", ended_at: "2026-12-28T00:00:03Z" } },
    ],
    unmapped: [{ seq: 1, raw: { event: "assistant_delta", text: "Working" } }],
  };
  const conversation = buildConversation(detail);
  assert.equal(conversation.items[0].kind, "user");
  const tool = conversation.items.find((item) => item.kind === "tool");
  assert.equal(tool.status, "completed");
  assert.equal(tool.output, "ok");
  const approval = conversation.items.find((item) => item.kind === "approval");
  assert.equal(approval.state, "approved");
  assert.equal(conversation.assistantText, "All fixed.");
  assert.equal(buildCommands(conversation)[0].command, "cargo test");
  assert.equal(runStatus(detail).word, "Done");
});

test("plan steps and checks come only from real records", () => {
  const session = { mode: "plan" };
  const steps = parsePlanSteps({ assistantText: "Plan:\n1. Read tests\n2. Fix upload\n", planUpdates: [] }, session);
  assert.deepEqual(steps.map((step) => step.text), ["Read tests", "Fix upload"]);
  assert.equal(parsePlanSteps({ assistantText: "Plan:\n1. X", planUpdates: [] }, { mode: "build" }).length, 0);
  const checks = checksSummary({ passed: false, results: [{ passed: true, kind: "test", command: ["cargo", "test"] }, { passed: false, kind: "lint" }] });
  assert.equal(checks.passed, 1);
  assert.equal(checks.failed, 1);
  assert.equal(checks.allPassed, false);
});

test("diff parsing numbers real hunks and conflict guard flags outside edits", () => {
  const lines = parsePatch("@@ -1,2 +1,2 @@\n context\n-old\n+new\n");
  assert.deepEqual(lines.map((line) => line.kind), ["hunk", "context", "remove", "add"]);
  assert.equal(lines[2].oldNo, 2);
  assert.equal(lines[3].newNo, 2);
  const changes = changesPayload({ is_repo: true, files: [{ path: "a.ts", change: "modified", added: 1, removed: 1, patch: "@@ -1 +1 @@\n-a\n+b", outside_change: true }], outside_edits: true });
  assert.equal(changes.files[0].glyph, "~");
  assert.equal(changes.outsideEdits, true);
});

test("the coding client sends encoded ids and keeps an idempotency key on writes", async () => {
  const calls = [];
  const client = codingClient({ abcRequest: async (...args) => { calls.push(args); return {}; } });
  await client.sendMessage("cs/1", "hi");
  await client.session("cs 2");
  await client.setTrust("ws-1", true);
  assert.equal(calls[0][0], "POST");
  assert.equal(calls[0][1], "/v1/coding/sessions/cs%2F1/messages");
  assert.deepEqual(calls[0][2], { prompt: "hi" });
  assert.ok(calls[0][3].startsWith("code-"));
  assert.equal(calls[1][3], null);
  assert.equal(calls[2][1], "/v1/coding/workspaces/ws-1/trust");
  assert.match(codingProblemText({ code: "engine_auth_required" }), /sign-in or plan key/);
});

test("new session maps Command Code native modes to build and plan only", () => {
  const workspace = {
    id: "ws-1",
    name: "hutch",
    path: "/home/example/hutch",
    trusted: false,
    git: { is_repo: true, branch: "main", clean: true },
  };
  const engine = {
    id: "command_code",
    display_name: "Command Code",
    installed: true,
    authenticated: true,
    status: "ready",
    version: "1.100.3",
    auth_modes: [{ id: "external", available: true, note: "Uses your login" }],
  };
  const html = renderNewSession({
    workspaces: [workspace],
    workspace,
    engines: [engine],
    selectedEngine: engine,
    sessionOptions: {
      modes: [{ id: "default" }, { id: "plan" }, { id: "auto-accept" }, { id: "bypass" }],
      config_options: [],
    },
    authMode: "external",
    modelSource: "engine_native",
    model: "",
    mode: "build",
    effort: "",
  });
  const modeSelect = /<select data-coding-select="mode">([\s\S]*?)<\/select>/.exec(html);
  assert.ok(modeSelect, "mode select exists");
  assert.equal(modeSelect[1], '<option value="build" selected>build</option><option value="plan">plan</option>');
});
