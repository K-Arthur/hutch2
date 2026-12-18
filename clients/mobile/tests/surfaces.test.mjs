import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const ANDROID = "src-tauri/plugins/hutch-push/android/src/main";
const KOTLIN = `${ANDROID}/java/com/hutch/pushproof/push`;
const IOS = "src-tauri/plugins/hutch-push/ios/LiveActivity";

test("surface snapshot carries only counts, state words, costs, times and HMAC refs", () => {
  const snapshot = read(`${KOTLIN}/SurfaceSnapshot.kt`);
  const fields = [...snapshot.matchAll(/^\s*val\s+(\w+):/gm)].map((match) => match[1]);
  assert.deepEqual(fields, [
    "approvalCount",
    "approvalRef",
    "runRef",
    "runStatus",
    "costKnown",
    "costUsd",
    "spentTodayKnown",
    "spentTodayUsd",
    "updatedAt",
    "lastSyncedAt",
    "syncedOnce",
    "stale",
  ]);
  for (const forbidden of ["prompt", "reply", "summary", "botName", "command", "target", "options"]) {
    assert.ok(!fields.includes(forbidden), forbidden);
  }
});

test("surface HMAC refs live in secure storage and never expose a raw id", () => {
  const refs = read(`${KOTLIN}/SurfaceRefs.kt`);
  assert.match(refs, /SecureCredentialStore/);
  assert.match(refs, /surface_hmac_key/);
  assert.match(refs, /HmacSHA256/);
  assert.match(refs, /hutch-surface-v1/);
  const routes = read(`${KOTLIN}/SurfaceRoutes.kt`);
  assert.match(routes, /hutch_surface_kind/);
  assert.match(routes, /hutch_surface_ref/);
  assert.doesNotMatch(routes, /approval_id/);
  const notifications = read(`${KOTLIN}/SurfaceNotifications.kt`);
  assert.doesNotMatch(notifications, /summary|bot_id|botId|approval_id/);
  assert.match(notifications, /setRequestPromotedOngoing\(true\)/);
  assert.match(notifications, /setOngoing\(true\)/);
});

test("the widget is registered with the host and renders content-free copy", () => {
  const manifest = read(`${ANDROID}/AndroidManifest.xml`);
  assert.match(manifest, /SurfaceWidgetProvider/);
  assert.match(manifest, /android\.permission\.BIND_APPWIDGET/);
  assert.match(manifest, /hutch_widget_info/);
  assert.match(manifest, /SurfaceWatchService/);
  assert.match(manifest, /FOREGROUND_SERVICE_DATA_SYNC/);
  const service = read(`${KOTLIN}/SurfaceWatchService.kt`);
  assert.match(service, /startForeground/);
  assert.match(service, /SurfaceRefresh\.refresh/);
  assert.match(service, /markStale/);
  const layout = read(`${ANDROID}/res/layout/hutch_widget.xml`);
  assert.match(layout, /HUTCH/);
  const widget = read(`${KOTLIN}/SurfaceWidget.kt`);
  assert.match(widget, /SurfaceText\.countLine/);
  assert.match(widget, /SurfaceText\.stateLine/);
  assert.match(widget, /SurfaceText\.widgetFooter/);
  const text = read(`${KOTLIN}/SurfaceText.kt`);
  assert.match(text, /Last synced/);
  assert.match(text, /actions wait/);
  assert.match(text, /Cost unknown/);
});

test("iOS Live Activity model stays content-free and waits for a Mac", () => {
  const attributes = read(`${IOS}/RunActivityAttributes.swift`);
  assert.match(attributes, /struct RunActivityAttributes: ActivityAttributes/);
  for (const field of ["runRef", "startedAt", "status", "costKnown", "costUsd", "approvalRef", "updatedAt", "lastSyncedAt", "stale"]) {
    assert.ok(attributes.includes(field), field);
  }
  for (const forbidden of ["prompt", "reply", "summary", "botName"]) {
    assert.ok(!new RegExp(`var ${forbidden}\\b`, "i").test(attributes), forbidden);
  }
  const refs = read(`${IOS}/SurfaceRefs.swift`);
  assert.match(refs, /CryptoKit/);
  assert.match(refs, /kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly/);
  assert.match(refs, /hutch-surface-v1/);
  const widget = read(`${IOS}/RunLiveActivityWidget.swift`);
  assert.match(widget, /ActivityConfiguration\(for: RunActivityAttributes\.self\)/);
  assert.match(widget, /Cost unknown/);
  assert.match(widget, /Last synced/);
  assert.match(read(`${IOS}/README.md`), /unverified/i);
});

test("S3.6 surfaces read the fast run list rather than the slow approval queue", () => {
  const surfaces = read("src-tauri/src/surfaces.rs");
  assert.match(surfaces, /\/v1\/runs|runs\(Some\(20\)\)/);
  assert.doesNotMatch(surfaces, /pending_approvals\(/);
  const refresh = read(`${KOTLIN}/SurfaceRefresh.kt`);
  assert.match(refresh, /\/v1\/runs\?limit=20/);
  assert.match(refresh, /\/v1\/spend/);
  assert.doesNotMatch(refresh, /\/v1\/approvals/);
});
