import test from "node:test";
import assert from "node:assert/strict";

import { createConnectFlow } from "../src/shell/settings-creator-oauth.js";

function rig({ statuses = [], onPage = true } = {}) {
  const calls = [];
  const timers = [];
  const repaints = [];
  const queue = [...statuses];
  const ctx = {
    state: { settingsUi: {} },
    refreshRoute: async () => calls.push("refresh"),
    api: {
      studioOauthStart: async (platform, payload) => (calls.push(["start", platform, payload]), { attempt_id: "att_1", platform, status: "pending", seconds_left: 300, redirect_uri: "http://127.0.0.1:49152/callback", authorize_url: "https://p.example/auth", browser_opened: true }),
      studioOauthStatus: async (id) => {
        calls.push(["status", id]);
        const next = queue.shift();
        if (next instanceof Error) throw next;
        return next;
      },
      studioOauthCancel: async (id) => (calls.push(["cancel", id]), { attempt_id: id, status: "cancelled" }),
    },
  };
  const state = { onPage };
  const flow = createConnectFlow(ctx, {
    schedule: (fn, ms) => (timers.push({ fn, ms }), timers.length),
    clear: (id) => {
      const timer = timers[id - 1];
      if (timer) timer.cleared = true;
    },
    onPage: () => state.onPage,
    repaint: (platform, attempt) => repaints.push([platform, attempt.status, attempt.seconds_left]),
  });
  const run = async () => {
    const timer = timers.filter((t) => !t.cleared && !t.ran).pop();
    timer.ran = true;
    await timer.fn();
  };
  return { ctx, flow, calls, timers, repaints, run, state, ui: () => ctx.state.settingsUi.creator };
}

test("with no sign-in open nothing is scheduled", () => {
  const r = rig();
  r.flow.resume();
  assert.equal(r.timers.length, 0);
});

test("starting a sign-in stores the attempt, redraws the card and starts polling on the next render", async () => {
  const r = rig();
  const attempt = await r.flow.start("tiktok");
  assert.equal(attempt.attempt_id, "att_1");
  assert.deepEqual(r.calls[0], ["start", "tiktok", {}]);
  assert.equal(r.ui().attempts.tiktok.status, "pending");
  assert.equal(r.ui().notice, "");
  assert.equal(r.timers.length, 0, "polling begins when the re-rendered page resumes");
  r.flow.resume();
  assert.equal(r.timers.length, 1);
  assert.equal(r.timers[0].ms, 1500);
});

test("each poll repaints the countdown and schedules exactly one more", async () => {
  const r = rig({ statuses: [{ attempt_id: "att_1", status: "pending", seconds_left: 290 }, { attempt_id: "att_1", status: "pending", seconds_left: 288 }] });
  await r.flow.start("tiktok");
  r.flow.resume();
  await r.run();
  assert.deepEqual(r.repaints, [["tiktok", "pending", 290]]);
  assert.equal(r.timers.filter((t) => !t.ran && !t.cleared).length, 1);
  await r.run();
  assert.deepEqual(r.repaints.at(-1), ["tiktok", "pending", 288]);
  assert.equal(r.ui().attempts.tiktok.authorize_url, "https://p.example/auth", "the link survives status updates");
});

test("a connected sign-in clears the attempt, says so and redraws", async () => {
  const r = rig({ statuses: [{ attempt_id: "att_1", status: "connected", account_id: "tt_abc", label: "@hutch.studio" }] });
  await r.flow.start("tiktok");
  r.flow.resume();
  await r.run();
  assert.equal(r.ui().attempts.tiktok, undefined);
  assert.equal(r.ui().notice, "Connected @hutch.studio (tiktok).");
  assert.equal(r.timers.filter((t) => !t.ran && !t.cleared).length, 0, "polling stops");
});

test("a failed sign-in reports the daemon's reason", async () => {
  const r = rig({ statuses: [{ attempt_id: "att_1", status: "failed", error: { code: "access_denied", message: "You declined the request" } }] });
  await r.flow.start("youtube");
  r.flow.resume();
  await r.run();
  assert.equal(r.ui().notice, "YouTube sign-in failed: You declined the request");
});

test("a timed-out sign-in says so", async () => {
  const r = rig({ statuses: [{ attempt_id: "att_1", status: "expired" }] });
  await r.flow.start("instagram");
  r.flow.resume();
  await r.run();
  assert.match(r.ui().notice, /Instagram sign-in timed out/);
});

test("losing the daemon mid sign-in is reported, not retried forever", async () => {
  const r = rig({ statuses: [new Error("daemon offline")] });
  await r.flow.start("tiktok");
  r.flow.resume();
  await r.run();
  assert.match(r.ui().notice, /Lost track of the TikTok sign-in: daemon offline/);
  assert.equal(r.ui().attempts.tiktok, undefined);
  assert.equal(r.timers.filter((t) => !t.ran && !t.cleared).length, 0);
});

test("cancel asks the daemon to stop the attempt and clears the banner", async () => {
  const r = rig();
  await r.flow.start("tiktok");
  await r.flow.cancel("tiktok");
  assert.deepEqual(r.calls.find((c) => c[0] === "cancel"), ["cancel", "att_1"]);
  assert.equal(r.ui().attempts.tiktok, undefined);
  assert.equal(r.ui().notice, "TikTok sign-in cancelled.");
});

test("leaving Creator & Social stops polling but keeps the attempt for when the user returns", async () => {
  const r = rig({ statuses: [{ attempt_id: "att_1", status: "pending", seconds_left: 200 }] });
  await r.flow.start("tiktok");
  r.flow.resume();
  r.state.onPage = false;
  await r.run();
  assert.equal(r.calls.filter((c) => c[0] === "status").length, 0, "no request is made off the page");
  assert.equal(r.timers.filter((t) => !t.ran && !t.cleared).length, 0);
  assert.equal(r.ui().attempts.tiktok.status, "pending");
});

test("a browser that did not open is explained in the notice", async () => {
  const r = rig();
  r.ctx.api.studioOauthStart = async () => ({ attempt_id: "a", status: "pending", seconds_left: 300, browser_opened: false, browser_error: "no browser found", authorize_url: "https://p.example/x" });
  await r.flow.start("youtube");
  assert.match(r.ui().notice, /could not be opened automatically \(no browser found\)/);
});

test("creating a new flow disposes the previous one so only one set of timers is live", async () => {
  const r = rig();
  await r.flow.start("tiktok");
  r.flow.resume();
  const second = createConnectFlow(r.ctx, { schedule: () => 99, clear: () => {}, onPage: () => true, repaint: () => {} });
  assert.ok(r.timers[0].cleared, "the old flow's timer was cleared");
  second.dispose();
});
