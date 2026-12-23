import test from "node:test";
import assert from "node:assert/strict";
import { flushPendingHydration } from "../src/shell/hydration.js";

const tick = () => new Promise((resolve) => setImmediate(resolve));

function rootStub() {
  const briefSlot = { innerHTML: "" };
  const composer = {
    cap: "",
    writes: 0,
    getAttribute(name) {
      return name === "cap" ? this.cap : null;
    },
    setAttribute(name, value) {
      if (name === "cap") {
        this.cap = value;
        this.writes += 1;
      }
    },
  };
  return {
    briefSlot,
    composer,
    root: {
      querySelector(selector) {
        if (selector === "[data-brief-slot]") return briefSlot;
        if (selector === "hutch-composer") return composer;
        return null;
      },
    },
  };
}

function deferred() {
  let resolve;
  const promise = new Promise((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

test("pending hydration does not apply old chat reads after navigating to another chat", async () => {
  const stub = rootStub();
  const brief = deferred();
  const capsView = deferred();
  const approvals = deferred();
  const state = {
    route: { name: "chat" },
    data: { chat: { summary: { id: "main" } }, brief: null, approvals: null },
    daemon: { connection: "connected", state: "running" },
    composerUi: {},
    pendingHydration: {
      brief: brief.promise,
      capsView: capsView.promise,
      approvals: approvals.promise,
    },
  };
  flushPendingHydration(state, stub.root);
  state.route = { name: "chat", id: "job-2" };
  state.data = { chat: { summary: { id: "job-2" } }, brief: null, approvals: "current" };
  brief.resolve({
    status: "ready",
    brief: {
      brief_id: "brief-1",
      summary: "stale main brief",
      priorities: [],
      overnight_changes: [],
      waiting_approvals: [],
      standing_rules: { line_id: "rule-1", kind: "chat", text: "standing" },
    },
  });
  capsView.resolve({ available: true, caps: { per_run_usd: 0.5 } });
  approvals.resolve({ available: true, cards: [{ id: "ap-1" }] });
  await tick();
  await tick();
  assert.equal(stub.briefSlot.innerHTML, "");
  assert.equal(state.data.brief, null);
  assert.equal(state.data.approvals, "current");
  assert.equal(stub.composer.writes, 0);
});
