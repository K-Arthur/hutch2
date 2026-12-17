import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const M = require("../web/models.js");

const ISO = "2026-12-17T09:52:00.000Z";

test("bot states derive only from real runs", () => {
  const bots = [
    { id: "research", name: "Research", face: "drop", job_description: "Reads" },
    { id: "default", name: "Hutch", face: "capsule", job_description: "Main" },
    { id: "mail", name: "Mail", face: "bean", job_description: "Email" },
  ];
  const runs = [
    { id: "run-1", bot_id: "research", state: "waiting_approval", terminal: false },
    { id: "run-2", bot_id: "mail", state: "running", terminal: false },
    { id: "run-3", bot_id: "mail", state: "completed", terminal: true },
  ];
  const rows = M.buildBotRows(bots, runs);
  assert.deepEqual(rows.map((row) => row.id), ["default", "mail", "research"]);
  assert.equal(rows[0].stateLabel, "Ready");
  assert.equal(rows[1].stateLabel, "Running");
  assert.equal(rows[2].stateLabel, "Needs you");
  assert.equal(rows[2].state, "needs_you");
  assert.ok(rows.every((row) => row.stateLabel !== "Paused"));
});

test("run states map to the four activity groups", () => {
  const runs = [
    { id: "a", state: "waiting_approval", terminal: false, bot_id: "default" },
    { id: "b", state: "running", terminal: false, bot_id: "default" },
    { id: "c", state: "failed", terminal: true, bot_id: "default" },
    { id: "d", state: "interrupted", terminal: true, bot_id: "default" },
    { id: "e", state: "completed", terminal: true, bot_id: "default" },
    { id: "f", state: "cancelled", terminal: true, bot_id: "default" },
  ];
  assert.equal(M.runStatus("waiting_approval").key, "needs_you");
  assert.equal(M.runStatus("cancelling").key, "running");
  assert.equal(M.runStatus("interrupted").key, "failed");
  assert.equal(M.runStatus("cancelled").label, "Stopped");
  const groups = M.taskGroups(runs);
  assert.equal(groups.needs_you.items.length, 1);
  assert.equal(groups.running.items.length, 1);
  assert.equal(groups.failed.items.length, 2);
  assert.equal(groups.finished.items.length, 2);
});

test("chat history is runs for the bot in creation order", () => {
  const runs = [
    { id: "b", bot_id: "default", created_at: "2026-12-17T10:00:00Z", prompt: "second" },
    { id: "x", bot_id: "mail", created_at: "2026-12-17T09:00:00Z", prompt: "other" },
    { id: "a", bot_id: "default", created_at: "2026-12-17T09:00:00Z", prompt: "first" },
  ];
  assert.deepEqual(M.runsForBot(runs, "default").map((run) => run.id), ["a", "b"]);
  assert.equal(M.runTitle({ id: "run-123", prompt: "Find me standing desks under $600 and compare their warranties." }),
    "Find me standing desks under $600 and compare their war…");
});

test("steps follow tool records and the needs-you gate", () => {
  const events = [
    { type: "tool.proposed", run_seq: 2, payload: { tool_call_id: "c1", tool_name: "web_search", status: "running" } },
    { type: "tool.executed", run_seq: 3, payload: {
      tool_call_id: "c1", tool_name: "web_search", status: "completed",
      started_at: ISO, ended_at: "2026-12-17T09:52:02.100Z",
    } },
    { type: "tool.proposed", run_seq: 4, payload: { tool_call_id: "c2", tool_name: "read_page", status: "running" } },
  ];
  const running = M.buildSteps(events, "running");
  assert.equal(running[0].status, "done");
  assert.equal(running[0].detail, "2.1s");
  assert.equal(running[1].status, "running");
  const parked = M.buildSteps(events, "waiting_approval");
  assert.equal(parked[1].status, "waiting");
  assert.equal(parked[1].detail, "waiting for your approval");
  const noStep = M.buildSteps([], "waiting_approval");
  assert.equal(noStep[0].status, "waiting");
  assert.equal(noStep[0].label, "Waiting for your approval");
});

test("watch state applies live records and needs-you state", () => {
  const detail = {
    run: { id: "run-1", state: "running", terminal: false, prompt: "Compare desks", bot_id: "research",
      created_at: ISO, started_at: ISO, cost: { known: true, amount_usd: 0.01 } },
    events: [
      { type: "run.started", run_seq: 1, payload: { prompt: "Compare desks" } },
      { type: "tool.proposed", run_seq: 2, payload: { tool_call_id: "c1", tool_name: "web_search" } },
    ],
  };
  let watch = M.watchFromDetail(detail);
  assert.equal(watch.lastSeq, 2);
  watch = M.applyRecord(watch, {
    type: "budget.tick", run_seq: 3, payload: { run_total_usd: 0.31 },
  });
  assert.equal(watch.lastSeq, 3);
  assert.equal(M.costLabel(watch.run), "$0.01");
  assert.equal(watch.cost.amount_usd, 0.31);
  watch = M.applyRecord(watch, {
    type: "tool.executed", run_seq: 4, payload: { tool_call_id: "c1", tool_name: "web_search", status: "completed" },
  });
  assert.equal(watch.steps[0].status, "done");
  watch = M.applyState(watch, { state: "waiting_approval", terminal: false, pending_approval_id: "ap-1" });
  assert.equal(watch.status.key, "needs_you");
  assert.equal(watch.steps[0].status, "done");
  assert.equal(watch.steps[watch.steps.length - 1].status, "waiting");
  assert.equal(watch.pendingApprovalId, "ap-1");
  watch = M.applyRecord(watch, {
    type: "run.ended", run_seq: 5, payload: { content: "Three desks fit your room." },
  });
  assert.equal(watch.content, "Three desks fit your room.");
  watch = M.applyState(watch, { state: "completed", terminal: true, pending_approval_id: null });
  assert.equal(watch.status.key, "finished");
  assert.equal(watch.terminal, true);
});

test("cost and time labels stay honest when unknown", () => {
  assert.equal(M.costLabel({ cost: { known: false, amount_usd: null } }), "Cost unknown");
  assert.equal(M.costLabel({ cost: { known: true, amount_usd: 0.00042 } }), "$0.0004");
  assert.equal(M.costLabel({ cost: { known: true, amount_usd: 1.84 } }), "$1.84");
  assert.equal(M.elapsedLabel({ started_at: ISO, ended_at: "2026-12-17T09:58:10.000Z" }), "6:10");
  assert.equal(M.modelLabel({ model: "gpt-5", provider: "openai" }), "gpt-5 via openai");
  assert.equal(M.modelLabel({}), "Default routing");
  assert.equal(M.residentForFace("Mail"), "bean");
  assert.ok(M.residentColor("code").startsWith("#"));
});
