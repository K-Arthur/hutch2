import test from "node:test";
import assert from "node:assert/strict";
import { renderRoutineRun } from "../src/shell/views/routine-run.js";

const assistants = [{ id: "research", name: "Research" }];

function detail(overrides = {}) {
  return {
    routine: {
      id: "grant-digest", name: "Grant calls digest", agent: "research", enabled: true,
      steps: [
        { kind: "agent_turn", instruction: "Open grants.example.org" },
        { kind: "agent_turn", instruction: "Summarise what changed" },
        { kind: "notify" },
      ],
    },
    firing: {
      firing: "routine:grant-digest:1", when: "2026-12-25T16:00:00Z", started_by: "Schedule",
      attempt: "2 of 3", attempt_number: 2, max_attempts: 3, run_id: "run-2",
      waiting_for_you: true, approval_id: "appr-1",
      result: { run: "Waiting for you", result: null, tone: "warn", at: "2026-12-25T16:00:00Z", detail: "approval parked" },
      steps: [
        { index: 0, kind: "agent_turn", label: "Ask", status: "done", run_id: "run-1" },
        { index: 1, kind: "agent_turn", label: "Ask", status: "waiting_for_you", approval_id: "appr-1", started_at: "2026-12-25T16:01:00Z" },
        { index: 2, kind: "notify", label: "Notify", status: "queued" },
      ],
      attempts: [],
    },
    approval: {
      id: "appr-1", summary: "open grants.example.org", requested_at: "2026-12-25T16:01:00Z",
      expires_at: "2026-12-25T16:31:00Z",
    },
    run_detail: {
      run: { id: "run-2", terminal: false, cost: { known: true, amount_usd: 0.04 } },
      events: [
        { type: "run.started", occurred_at: "2026-12-25T16:00:02Z", payload: { bot_id: "research", model: "m" } },
        { type: "tool.proposed", occurred_at: "2026-12-25T16:00:05Z", payload: { tool_name: "web_fetch", summary: "read web grants.example.org" } },
        { type: "approval.requested", occurred_at: "2026-12-25T16:01:03Z", payload: { summary: "open grants.example.org" } },
        { type: "tool.executed", occurred_at: "2026-12-25T16:02:00Z", payload: { tool_name: "web_fetch", status: "completed" } },
      ],
    },
    ...overrides,
  };
}

test("a run detail shows its steps, waiting approval, log, facts and controls (Figma AQ07)", () => {
  const html = renderRoutineRun(detail(), assistants);
  assert.match(html, /Routines<\/a> \/ <button[^>]*>Grant calls digest<\/button> \/ Run/);
  assert.match(html, /data-step-status="done"/);
  assert.match(html, /data-step-status="waiting_for_you"/);
  assert.match(html, /Waiting for you/);
  assert.match(html, /Review approval/);
  assert.match(html, /open grants\.example\.org/);
  assert.match(html, /tool\.proposed · read web grants\.example\.org/);
  assert.match(html, /Cost so far<\/span><span>\$0\.04<\/span>/);
  assert.match(html, /data-cancel-routine-run="run-2"/);
  assert.match(html, /data-toggle-routine-run="off"/);
  assert.match(html, /Never retried|never retried/);
  assert.match(html, /data-open-step-run="run-1"/);
  assert.ok(!html.includes("undefined"));
});

test("a failed or unknown run never promises a retry and escapes its log", () => {
  const failed = detail({
    firing: {
      ...detail().firing, waiting_for_you: false, approval_id: null,
      result: { run: "Failed", result: null, tone: "bad", detail: "<b>boom</b>" },
      steps: [{ index: 0, kind: "agent_turn", label: "Ask", status: "failed", detail: "<b>boom</b>" }],
    },
    approval: null,
    run_detail: { run: { id: "run-2", terminal: true, cost: { known: false } }, events: [{ type: "run.ended", occurred_at: "2026-12-25T16:00:03Z", payload: { stop_reason: "error" } }] },
  });
  const html = renderRoutineRun(failed, assistants);
  assert.match(html, /never retried by itself/);
  assert.match(html, /Result unknown|must not promise|never retried/i);
  assert.ok(!html.includes("<b>boom</b>"));
  assert.match(html, /Cost unknown/);
  assert.ok(!html.includes("data-cancel-routine-run"));
});
