import test from "node:test";
import assert from "node:assert/strict";

import { loadCreatorSettings, loadStudioScreen } from "../src/shell/screens-studio.js";
import { loadScreen } from "../src/shell/screens.js";

const OVERVIEW = {
  plans: [
    {
      plan_id: "plan_1",
      campaign: { name: "Launch" },
      items: [
        { item_id: "a", platform: "youtube_short", state: "draft", copy: { title: "A" } },
        { item_id: "b", platform: "tiktok_video", state: "scheduled", approval: { state: "pending" }, copy: { title: "B" } },
      ],
    },
  ],
  workflows: [],
};

function api(overrides = {}) {
  const calls = [];
  const base = {
    studioView: async () => OVERVIEW,
    studioPreflight: async (planId, itemId) => (calls.push(["preflight", planId, itemId]), { item_id: itemId, blocked: false, summary: { pass: 1, warn: 0, fail: 0 }, checks: [{ id: "duration", label: "Duration", status: "pass", detail: "0:10" }] }),
    studioSettingsGet: async () => (calls.push(["settings"]), { tiktok_inbox_default: true }),
  };
  return { calls, api: { ...base, ...overrides } };
}

test("the studio screen fetches pre-flight for the post the inspector will show", async () => {
  const { calls, api: a } = api();
  const screen = await loadStudioScreen(a, { studioUi: {} });
  assert.deepEqual(calls.find((c) => c[0] === "preflight"), ["preflight", "plan_1", "b"], "the scheduled post waiting for approval is selected");
  assert.match(screen.html, /PRE-FLIGHT · 1 CHECKS/);
  assert.match(screen.html, /default to Inbox Draft/);
  assert.equal(screen.data.preflight.report.item_id, "b");
});

test("a picked item gets its own pre-flight", async () => {
  const { calls, api: a } = api();
  await loadStudioScreen(a, { studioUi: { selectedItemId: "a" } });
  assert.deepEqual(calls.find((c) => c[0] === "preflight"), ["preflight", "plan_1", "a"]);
});

test("a pre-flight failure is shown in the inspector instead of hiding the post", async () => {
  const { api: a } = api({ studioPreflight: async () => { throw new Error("preflight route failed"); } });
  const screen = await loadStudioScreen(a, { studioUi: {} });
  assert.match(screen.html, /PRE-FLIGHT UNAVAILABLE/);
  assert.match(screen.html, /preflight route failed/);
});

test("no plan means no pre-flight request", async () => {
  const { calls, api: a } = api({ studioView: async () => ({ plans: [], workflows: [] }) });
  await loadStudioScreen(a, { studioUi: {} });
  assert.equal(calls.some((c) => c[0] === "preflight"), false);
});

test("routing the studio screen goes through the lazy loader", async () => {
  const { api: a } = api();
  const screen = await loadScreen({ name: "studio", query: new URLSearchParams() }, { studioUi: {} }, a);
  assert.match(screen.html, /Content calendar &amp; social queue/);
});

test("creator settings load accounts, apps, staging and defaults and name any failure", async () => {
  const a = {
    studioAccountsList: async () => [{ account_id: "y", platform: "youtube" }],
    mediaStatus: async () => ({ available: true }),
    mediaCapabilities: async () => ({ hardware: ["nvenc"] }),
    studioOauthApps: async () => ({ apps: [{ platform: "youtube", configured: true }] }),
    studioStagingGet: async () => { throw new Error("staging route down"); },
    studioSettingsGet: async () => ({ tiktok_inbox_default: false }),
  };
  const extras = await loadCreatorSettings(a);
  assert.equal(extras.accounts.length, 1);
  assert.equal(extras.apps[0].platform, "youtube");
  assert.equal(extras.staging, undefined);
  assert.deepEqual(extras.settings, { tiktok_inbox_default: false });
  assert.deepEqual(extras.errors, { staging: "staging route down" });
});
