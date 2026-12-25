import test from "node:test";
import assert from "node:assert/strict";

import { renderSettings } from "../src/shell/views/settings.js";
import { renderCreatorTab } from "../src/shell/views/settings-creator.js";
import { loadScreen } from "../src/shell/screens.js";

test("renders Settings > Creator & Social with token health and safety defaults", () => {
  const html = renderCreatorTab(
    {
      creator: {
        accounts: [
          {
            account_id: "acct_yt",
            platform: "youtube",
            handle: "@hutchstudio",
            expiry_state: "valid",
            access_expires_at: "2027-01-20T00:00:00Z",
          },
          {
            account_id: "acct_ig",
            platform: "instagram",
            handle: "@hutch.ig",
            expiry_state: "expiring",
          },
          {
            account_id: "acct_tt",
            platform: "tiktok",
            handle: "@hutch.tt",
            expiry_state: "reauth_required",
          },
        ],
        capabilities: { hardware_candidates: ["nvenc", "vaapi"], cpu_candidates: ["libx264"] },
      },
    },
    {
      creator: {
        require_approval: true,
        missed_schedule: "grace_window",
        hw_encoding: "nvenc",
      },
    },
    {},
  );
  assert.match(html, /data-platform-card="youtube"/);
  assert.match(html, /data-platform-card="instagram"/);
  assert.match(html, /data-platform-card="tiktok"/);
  assert.match(html, /@hutchstudio/);
  assert.match(html, /Token expiring/);
  assert.match(html, /Needs reconnect/);
  assert.match(html, /data-creator-account-refresh="acct_yt"/);
  assert.match(html, /data-creator-account-disconnect="acct_tt"/);
  assert.match(html, /data-pref-toggle="creator\.require_approval"/);
  assert.match(html, /data-pref-input="creator\.missed_schedule"/);
  assert.match(html, /data-pref-input="creator\.hw_encoding"/);
  assert.match(html, /NVENC \(NVIDIA\), VAAPI/);
});

test("Settings shell includes Creator & Social tab without leaking secret fields", () => {
  const html = renderSettings({}, {}, "dark", { keychain_service: "hutch" }, {}, "", {
    tab: "creator",
    preferences: { creator: { require_approval: true, missed_schedule: "prompt", hw_encoding: "auto" } },
    creator: { accounts: [], capabilities: { hardware_candidates: [] } },
  });
  assert.match(html, /href="#\/settings\/creator"/);
  assert.match(html, /Creator &amp; Social/);
  assert.doesNotMatch(html, /access_token/);
});

test("loadScreen for settings/general does not call creator/media APIs (zero idle bloat)", async () => {
  const calls = [];
  const api = new Proxy(
    {},
    {
      get(_target, prop) {
        return async () => {
          calls.push(String(prop));
          if (prop === "standingRulesList") return [];
          if (prop === "pairingList") return { phones: [] };
          if (prop === "voiceModels") return { models: [], jobs: [] };
          if (prop === "voiceDevices") return { input: [], output: [], selected: {} };
          return {};
        };
      },
    },
  );
  await loadScreen(
    { name: "settings", tab: "general", query: new URLSearchParams() },
    { info: {}, daemon: {}, theme: "dark", preferences: {}, assistants: [] },
    api,
  );
  assert.ok(!calls.includes("studioAccountsList"));
  assert.ok(!calls.includes("mediaStatus"));
  assert.ok(!calls.includes("mediaCapabilities"));
});
