import test from "node:test";
import assert from "node:assert/strict";
import {
  modelSupportsPersistent,
  renderModelPopover,
} from "../src/shell/composer-popovers.js";
import { buildTimeline } from "../src/shell/run-timeline.js";
import { runView } from "../src/shell/run-view.js";
import { buildReceipts } from "../src/shell/run-receipts.js";

const capable = {
  id: "gpt-5.1",
  execution_modes: ["standard", "persistent"],
  persistent: true,
  supports_persistent: true,
  responses_api: { supported: true, streaming: true, tools: true },
};

const plain = {
  id: "gpt-4.1",
  execution_modes: ["standard"],
  persistent: false,
  supports_persistent: false,
  responses_api: null,
};

function catalog(models, details) {
  return {
    providers: [
      {
        id: "openai",
        name: "OpenAI",
        configured: true,
        selected: true,
        models,
        model_details: details,
      },
    ],
    local: { ollama: { models: [] }, lmstudio: { models: [] } },
  };
}

test("model popover exposes Persistent only on capable Responses API models", () => {
  assert.equal(modelSupportsPersistent(catalog(["gpt-5.1"], [capable]), "openai", "gpt-5.1"), true);
  assert.equal(modelSupportsPersistent(catalog(["gpt-4.1"], [plain]), "openai", "gpt-4.1"), false);

  const html = renderModelPopover(catalog(["gpt-5.1", "gpt-4.1"], [capable, plain]), {
    selectedModel: "gpt-5.1",
    selectedProvider: "openai",
    persistent: true,
  });
  assert.match(html, /data-persistent-badge/);
  assert.match(html, /data-pick-model="gpt-5.1"[^>]*data-persistent-supported="true"/);
  assert.match(html, /data-pick-model="gpt-4.1"[^>]*data-persistent-supported="false"/);
  assert.match(html, /data-persistent-toggle/);
  assert.match(html, /data-pick-persistent="true" aria-pressed="true"/);
  assert.match(html, /data-pick-persistent="false" aria-pressed="false"/);

  const unsupported = renderModelPopover(catalog(["gpt-4.1"], [plain]), {
    selectedModel: "gpt-4.1",
    selectedProvider: "openai",
    persistent: true,
  });
  assert.match(unsupported, /data-persistent-unavailable/);
  assert.match(unsupported, /does not support Persistent mode/);
  assert.equal(unsupported.includes("data-persistent-toggle"), false);
});

test("timeline and receipts render persistent steps and verification results", () => {
  const events = [
    {
      run_seq: 1,
      store_seq: 1,
      type: "run.started",
      occurred_at: "2026-12-23T00:00:00Z",
      payload: { execution_mode: "persistent", model: "gpt-5.1", provider: "openai" },
    },
    {
      run_seq: 2,
      store_seq: 2,
      type: "persistent.step",
      occurred_at: "2026-12-23T00:00:01Z",
      payload: { turn: 1, completed: true, state_chaining: "previous_response_id", store: true },
    },
    {
      run_seq: 3,
      store_seq: 3,
      type: "verification.check",
      occurred_at: "2026-12-23T00:00:02Z",
      payload: { attempt: 1, step: 1, passed: false, basis: "deterministic", summary: "0 of 1 checks passed" },
    },
    {
      run_seq: 4,
      store_seq: 4,
      type: "run.ended",
      occurred_at: "2026-12-23T00:00:03Z",
      payload: {
        stop_reason: "end_turn",
        content: "Finished, not verified",
        content_matches: true,
        terminal: true,
        verification: { required: true, verified: false, basis: "deterministic", attempts: 1, checks_passed: 0, checks_failed: 1 },
        persistent_steps: 1,
      },
    },
  ];
  const items = buildTimeline({
    prompt: "Do it",
    records: events,
    toolCalls: [],
    terminal: true,
  });
  assert.ok(items.some((item) => item.event === "persistent-step"));
  assert.ok(items.some((item) => item.event === "verification-check"));

  const receipts = buildReceipts({
    run: {
      id: "run-1",
      state: "completed",
      terminal: true,
      execution_mode: "persistent",
      verification: { required: true, verified: false, basis: "deterministic", attempts: 1, checks_passed: 0, checks_failed: 1 },
      persistent_state: { steps: 1 },
      cost: { known: false, amount_usd: null, basis: "unknown" },
    },
    events,
    unmapped: [],
    tool_calls: [],
  });
  assert.equal(receipts.summary.executionMode, "persistent");
  assert.equal(receipts.summary.verification.verified, false);
  assert.equal(receipts.summary.persistentSteps, 1);
  assert.ok(receipts.items.some((item) => item.kind === "persistent-step"));
  assert.ok(receipts.items.some((item) => item.kind === "verification-check"));
});

test("run view shows persistent step, verification state and stop control", () => {
  let html = "";
  runView.bind({
    api: { unsubscribeRun: async () => {} },
    chat: { summary: { id: "main" } },
    assistant: { name: "Hutch", resident: "capsule" },
    onUpdate: (next) => {
      html = next;
    },
  });
  runView.applyDetail({
    run: {
      id: "run-1",
      state: "running",
      terminal: false,
      prompt: "Do it",
      execution_mode: "persistent",
      cost: { known: false, amount_usd: null, basis: "unknown" },
    },
    events: [
      {
        run_seq: 1,
        store_seq: 1,
        type: "run.started",
        payload: { execution_mode: "persistent" },
      },
      {
        run_seq: 2,
        store_seq: 2,
        type: "persistent.step",
        payload: { turn: 1, completed: true },
      },
      {
        run_seq: 3,
        store_seq: 3,
        type: "verification.check",
        payload: { attempt: 1, passed: false, basis: "deterministic", summary: "failed" },
      },
    ],
    unmapped: [],
    tool_calls: [],
  });
  assert.match(html, /data-execution-mode="persistent"/);
  assert.match(html, /data-run-mode="persistent"/);
  assert.match(html, /data-persistent-status/);
  assert.match(html, /data-persistent-step="1"/);
  assert.match(html, /Step 1 · verification failed/);
  assert.match(html, /data-action="stop-run"/);

  runView.applyDetail({
    run: {
      id: "run-1",
      state: "completed",
      terminal: true,
      prompt: "Do it",
      execution_mode: "persistent",
      stop_reason: "end_turn",
      verification: { required: true, verified: true, basis: "deterministic", attempts: 2, checks_passed: 1, checks_failed: 0 },
      cost: { known: true, amount_usd: 0.01, basis: "hutch_computed" },
    },
    events: [
      {
        run_seq: 1,
        store_seq: 1,
        type: "run.started",
        payload: { execution_mode: "persistent" },
      },
      {
        run_seq: 2,
        store_seq: 2,
        type: "run.ended",
        payload: {
          stop_reason: "end_turn",
          content: "done",
          content_matches: true,
          terminal: true,
          verification: { required: true, verified: true, basis: "deterministic", attempts: 2, checks_passed: 1, checks_failed: 0 },
          persistent_steps: 2,
        },
      },
    ],
    unmapped: [],
    tool_calls: [],
  });
  assert.match(html, /Finished and verified\./);
  assert.match(html, /Verified/);
});
