import test from "node:test";
import assert from "node:assert/strict";

import { bindCreatorSettings } from "../src/shell/settings-creator-bind.js";

function setup({ apps = [], staging, api = {} } = {}) {
  const handlers = {};
  const notice = { textContent: "", dataset: {}, hidden: true };
  const fields = {
    endpoint: { value: " https://acct.r2.example " },
    bucket: { value: "hutch-staging" },
    region: { value: "auto" },
    key_prefix: { value: "staged/" },
  };
  const root = {
    addEventListener: (type, fn) => (handlers[type] = fn),
    querySelector(selector) {
      if (selector === "[data-creator-settings-notice]") return notice;
      const match = /data-staging-field="(\w+)"/.exec(selector);
      return match ? fields[match[1]] : null;
    },
  };
  const main = { querySelector: (selector) => (selector === "[data-creator-settings]" ? root : null) };
  const calls = [];
  const record = (name, result = {}) => async (...args) => (calls.push([name, ...args]), typeof result === "function" ? result(...args) : result);
  const ctx = {
    state: { settingsUi: {} },
    data: { creator: { apps, staging } },
    refreshRoute: async () => calls.push(["refresh"]),
    api: {
      studioOauthStart: record("start", { attempt_id: "a1", status: "pending", seconds_left: 300 }),
      studioAccountRefresh: record("refreshAccount"),
      studioAccountDisconnect: record("disconnect", {}),
      studioStagingPut: record("stagingPut"),
      studioStagingTest: record("stagingTest", { ok: true }),
      studioStagingDelete: record("stagingDelete"),
      studioSettingsPut: record("settingsPut"),
      ...api,
    },
  };
  bindCreatorSettings(main, ctx);
  const click = (dataset, extra = {}) =>
    handlers.click({ composedPath: () => [{ dataset, ...extra }] });
  return { ctx, calls, notice, click, change: (name) => handlers.change({ target: { closest: (sel) => (sel === "[data-staging-field]" ? { dataset: { stagingField: name } } : null) } }), ui: () => ctx.state.settingsUi.creator };
}

const CONFIGURED = [{ platform: "tiktok", configured: true }];

test("Connect on a platform with saved credentials starts the sign-in", async () => {
  const t = setup({ apps: CONFIGURED });
  await t.click({ creatorConnect: "tiktok" });
  assert.deepEqual(t.calls[0], ["start", "tiktok", {}]);
});

test("Disconnect reports whether the platform confirmed the revoke", async () => {
  const cases = [
    [{ revoke: { attempted: true, revoked: true } }, /told to revoke access/],
    [{ revoke: { attempted: true, revoked: false, error: "401 from provider" } }, /did not confirm revocation \(401 from provider\)/],
    [{ revoke: { attempted: false } }, /removed stored tokens/],
  ];
  for (const [result, expected] of cases) {
    const t = setup({ api: { studioAccountDisconnect: async () => result } });
    await t.click({ creatorAccountDisconnect: "yt_1" });
    assert.match(t.ui().notice, expected);
  }
});

test("a failing call shows the error in place and does not redraw", async () => {
  const t = setup({ api: { studioAccountRefresh: async () => { throw new Error("token endpoint said no"); } } });
  await t.click({ creatorAccountRefresh: "yt_1" });
  assert.equal(t.notice.textContent, "token endpoint said no");
  assert.equal(t.notice.dataset.tone, "error");
  assert.equal(t.notice.hidden, false);
  assert.equal(t.calls.some((c) => c[0] === "refresh"), false);
});

test("switching the staging tier only redraws; it never deletes anything", async () => {
  const t = setup({ staging: { configured: true } });
  await t.click({ creatorStagingTier: "export" });
  assert.equal(t.ui().stagingTier, "export");
  assert.deepEqual(t.calls, [["refresh"]]);
});

test("Remove staging deletes the saved settings and key, then shows the Export tier", async () => {
  const t = setup({ staging: { configured: true } });
  await t.click({ creatorStagingRemove: "" });
  assert.deepEqual(t.calls[0], ["stagingDelete"]);
  assert.equal(t.ui().stagingTier, "export");
  assert.match(t.ui().notice, /Removed staging settings and the access key/);
});

test("Test staging reports success and failure honestly", async () => {
  const ok = setup({ staging: { configured: true } });
  await ok.click({ creatorStagingTest: "" });
  assert.match(ok.ui().notice, /Staging test passed/);
  const bad = setup({ api: { studioStagingTest: async () => ({ ok: false, message: "403 Forbidden" }) } });
  await bad.click({ creatorStagingTest: "" });
  assert.match(bad.ui().notice, /Staging test failed: 403 Forbidden/);
});

test("editing a staging field saves the trimmed values when staging is configured", async () => {
  const t = setup({ staging: { configured: true } });
  await t.change("endpoint");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(t.calls[0], ["stagingPut", { tier: "s3", endpoint: "https://acct.r2.example", bucket: "hutch-staging", region: "auto", key_prefix: "staged/" }]);
  assert.equal(t.notice.textContent, "Saved staging settings.");
});

test("editing a staging field before any key exists saves nothing", async () => {
  const t = setup({ staging: { configured: false } });
  await t.change("bucket");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(t.calls, []);
});

test("the Inbox Draft toggle writes the setting and flips in place", async () => {
  const attrs = { "aria-checked": "true" };
  const node = { getAttribute: (name) => attrs[name], setAttribute: (name, value) => (attrs[name] = value) };
  const t = setup();
  await t.click({ creatorSetting: "tiktok_inbox_default" }, node);
  assert.deepEqual(t.calls[0], ["settingsPut", { tiktok_inbox_default: false }]);
  assert.equal(attrs["aria-checked"], "false");
  assert.match(t.notice.textContent, /start as a Dry run/);
});
