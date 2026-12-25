import test from "node:test";
import assert from "node:assert/strict";

import {
  PLATFORMS,
  connectionStatus,
  formatRemaining,
  groupAccounts,
  stagingChips,
  tokenHealth,
} from "../src/shell/settings-creator-model.js";

const NOW = Date.parse("2026-12-24T12:00:00Z");
const at = (seconds) => new Date(NOW + seconds * 1000).toISOString().replace(/\.\d{3}Z$/, "Z");

test("durations read as minutes, hours or days", () => {
  assert.equal(formatRemaining(54 * 60_000), "54 min");
  assert.equal(formatRemaining(60_000), "1 min");
  assert.equal(formatRemaining(5 * 3_600_000), "5 h");
  assert.equal(formatRemaining(2 * 86_400_000), "2 days");
  assert.equal(formatRemaining(86_400_000 * 59), "59 days");
  assert.equal(formatRemaining(30_000), "under a minute");
});

test("accounts group into the three platform cards plus everything else", () => {
  const accounts = [
    { account_id: "y1", platform: "youtube" },
    { account_id: "y2", platform: "youtube" },
    { account_id: "b1", platform: "bluesky" },
    { account_id: "t1", platform: "tiktok" },
  ];
  const grouped = groupAccounts(accounts);
  assert.deepEqual(PLATFORMS, ["youtube", "instagram", "tiktok"]);
  assert.equal(grouped.byPlatform.youtube.account_id, "y1");
  assert.equal(grouped.byPlatform.instagram, null);
  assert.deepEqual(grouped.extras.map((a) => a.account_id), ["y2", "b1"]);
});

test("a YouTube access token shows time left against its hour and auto-refresh", () => {
  const health = tokenHealth(
    { platform: "youtube", expiry_state: "valid", token_present: true, access_expires_at: at(54 * 60) },
    NOW,
  );
  assert.equal(health.access.label, "expires in 54 min · auto-refresh");
  assert.equal(health.access.tone, "success");
  assert.ok(Math.abs(health.access.fraction - 0.9) < 0.001);
  assert.equal(health.refresh.label, "no expiry recorded");
});

test("an expiring Instagram token warns and says it refreshes in place", () => {
  const health = tokenHealth(
    { platform: "instagram", expiry_state: "expiring", token_present: true, access_expires_at: at(2 * 86_400) },
    NOW,
  );
  assert.equal(health.access.label, "expires in 2 days");
  assert.equal(health.access.tone, "warning");
  assert.ok(health.access.fraction < 0.05);
  assert.equal(health.refresh.label, "refreshes in place");
});

test("TikTok shows the refresh token's days left", () => {
  const health = tokenHealth(
    { platform: "tiktok", expiry_state: "valid", token_present: true, access_expires_at: at(20 * 3600), refresh_expires_at: at(300 * 86_400) },
    NOW,
  );
  assert.equal(health.refresh.label, "300 days left");
  assert.ok(health.refresh.fraction > 0.8 && health.refresh.fraction < 0.85);
  assert.equal(health.refresh.tone, "success");
});

test("an expired or reauth-required token is an error with an empty meter", () => {
  const expired = tokenHealth({ platform: "youtube", expiry_state: "expired", token_present: true, access_expires_at: at(-60) }, NOW);
  assert.equal(expired.access.label, "expired");
  assert.equal(expired.access.tone, "error");
  assert.equal(expired.access.fraction, 0);
  const reauth = tokenHealth({ platform: "tiktok", expiry_state: "reauth_required", token_present: true, access_expires_at: at(3600) }, NOW);
  assert.equal(reauth.access.tone, "error");
  assert.match(reauth.access.label, /sign in again/);
});

test("a platform with no stored token has no health to show", () => {
  assert.equal(tokenHealth({ platform: "youtube", expiry_state: "not_stored", token_present: false }, NOW), null);
  assert.equal(tokenHealth(null, NOW), null);
});

test("the connection status follows the token state and any open sign-in", () => {
  assert.deepEqual(connectionStatus(null, null), { key: "none", tone: "neutral", label: "Not connected" });
  assert.equal(connectionStatus({ expiry_state: "valid" }, null).label, "Connected");
  assert.equal(connectionStatus({ expiry_state: "expiring" }, null).label, "Token expiring");
  assert.equal(connectionStatus({ expiry_state: "expired" }, null).label, "Needs reconnect");
  assert.equal(connectionStatus({ expiry_state: "reauth_required" }, null).label, "Needs reconnect");
  assert.equal(connectionStatus({ expiry_state: "not_stored" }, null).label, "Needs reconnect");
  const waiting = connectionStatus({ expiry_state: "valid" }, { status: "pending" });
  assert.deepEqual(waiting, { key: "connecting", tone: "primary", label: "Waiting for browser" });
  assert.equal(connectionStatus(null, { status: "exchanging" }).label, "Finishing sign-in");
  assert.equal(connectionStatus({ expiry_state: "valid" }, { status: "cancelled" }).label, "Connected", "a finished attempt no longer overrides the account");
});

test("staging chips report the key and the last test", () => {
  assert.deepEqual(stagingChips({ configured: false }), []);
  const chips = stagingChips({
    configured: true,
    key_present: true,
    access_key_id_masked: "AKIA…MPLE",
    last_test: { ok: true, at: "2026-12-24T10:12:30Z", message: "ok" },
  });
  assert.deepEqual(chips, [
    { tone: "success", text: "access key in OS keychain · AKIA…MPLE" },
    { tone: "success", text: "last test: ok · 10:12 UTC" },
  ]);
  const failed = stagingChips({ configured: true, key_present: true, last_test: { ok: false, at: "2026-12-24T10:12:30Z", message: "403 Forbidden" } });
  assert.deepEqual(failed[1], { tone: "error", text: "last test: failed · 403 Forbidden" });
  const untested = stagingChips({ configured: true, key_present: true, last_test: null });
  assert.deepEqual(untested[1], { tone: "neutral", text: "not tested yet" });
});
