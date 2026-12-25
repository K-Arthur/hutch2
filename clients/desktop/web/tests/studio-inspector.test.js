import test from "node:test";
import assert from "node:assert/strict";

import { renderPostInspector } from "../src/shell/views/studio-inspector.js";
import { renderStudio } from "../src/shell/views/studio.js";

const PLAN = { plan_id: "plan_1", campaign: { name: "Launch" } };

function tiktok(extra = {}) {
  return {
    item_id: "tt_1",
    platform: "tiktok_video",
    state: "scheduled",
    publish_mode: "inbox",
    scheduled_for: "2026-12-28T17:00:00Z",
    approval: { state: "pending" },
    media: { path: "renders/pov.mp4", width: 1080, height: 1920, duration_us: 34_000_000 },
    copy: { title: "POV edit breakdown", description: "How the cut got 20% tighter. #editing" },
    ...extra,
  };
}

function report(overrides = {}) {
  return {
    item_id: "tt_1",
    platform: "tiktok_video",
    publish_mode: "inbox",
    blocked: false,
    summary: { pass: 5, warn: 1, fail: 0 },
    checks: [
      { id: "duration", label: "Duration", status: "pass", detail: "0:34 · max 10:00" },
      { id: "creator_info", label: "Creator Info", status: "warn", detail: "Checked at post time" },
    ],
    ...overrides,
  };
}

test("the inspector has media, copy and platform fields, and server pre-flight side by side", () => {
  const html = renderPostInspector(PLAN, tiktok(), { report: report() });
  assert.match(html, /studio-inspector-grid/);
  assert.match(html, /9:16 VIDEO/);
  assert.match(html, /1080×1920 · 0:34/);
  assert.match(html, /POV edit breakdown/);
  assert.match(html, /PLATFORM FIELDS · TIKTOK/);
  assert.match(html, /<dt>Mode<\/dt><dd>Inbox draft<\/dd>/);
  assert.match(html, /<dt>Duet<\/dt><dd>Off<\/dd>/);
  assert.match(html, /PRE-FLIGHT · 2 CHECKS · 1 WARN/);
  assert.match(html, /data-status="warn" data-check="creator_info"/);
  assert.match(html, /data-studio-action="open-settings"[^>]*>Platform settings</);
});

test("TikTok offers Send to TikTok Drafts and other platforms do not", () => {
  const tt = renderPostInspector(PLAN, tiktok(), { report: report() });
  for (const label of ["Approve &amp; Schedule|Approve & Schedule", "Send to TikTok Drafts", "Dry Run", "Reschedule", "Export Bundle", "Cancel slot"]) {
    assert.match(tt, new RegExp(label), label);
  }
  const yt = renderPostInspector(PLAN, { ...tiktok(), platform: "youtube_short" }, { report: report() });
  assert.doesNotMatch(yt, /Send to TikTok Drafts/);
});

test("a failing pre-flight check disables Approve and Send and explains why", () => {
  const blocked = report({ blocked: true, summary: { pass: 3, warn: 0, fail: 2 }, checks: [{ id: "aspect", label: "Aspect ratio", status: "fail", detail: "16:9 · needs 9:16" }] });
  const html = renderPostInspector(PLAN, tiktok(), { report: blocked });
  assert.match(html, /data-preflight-blocked="true"/);
  assert.match(html, /Approve blocked · 2 failing pre-flight checks/);
  assert.match(html, /data-studio-action="approve-schedule"[^>]* disabled/);
  assert.match(html, /data-studio-action="send-tiktok-drafts"[^>]* disabled/);
  assert.match(html, /PRE-FLIGHT · 1 CHECKS · 2 FAIL/);
  assert.doesNotMatch(html, /data-studio-action="dry-run-item"[^>]* disabled/);
  const one = renderPostInspector(PLAN, tiktok(), { report: report({ blocked: true, summary: { pass: 0, warn: 0, fail: 1 } }) });
  assert.match(one, /1 failing pre-flight check</);
});

test("Approve stays available when pre-flight passes or could not load", () => {
  const ok = renderPostInspector(PLAN, tiktok(), { report: report() });
  assert.match(ok, /data-preflight-blocked="false"/);
  assert.doesNotMatch(ok, /data-studio-action="approve-schedule"[^>]* disabled/);
  const failed = renderPostInspector(PLAN, tiktok(), { error: "daemon offline" });
  assert.match(failed, /PRE-FLIGHT UNAVAILABLE/);
  assert.match(failed, /daemon offline/);
  assert.doesNotMatch(failed, /data-studio-action="approve-schedule"[^>]* disabled/);
});

test("an approved scheduled post offers Publish now instead of Approve", () => {
  const html = renderPostInspector(PLAN, tiktok({ approval: { state: "approved" } }), { report: report({ blocked: true }) });
  assert.match(html, /data-studio-action="publish-item"/);
  assert.doesNotMatch(html, /data-studio-action="publish-item"[^>]* disabled/);
});

test("the AI disclosure notice from the generator stays in the inspector", () => {
  const html = renderPostInspector(PLAN, tiktok({ copy: { title: "x", altered_or_synthetic_content: true } }), { report: report() });
  assert.match(html, /AI \/ Synthetic disclosure required/);
});

test("YouTube and Instagram inspectors show their own fields", () => {
  const yt = renderPostInspector(PLAN, { item_id: "y", platform: "youtube_short", state: "draft", copy: { title: "Fix", description: "0:00 a\n0:10 b\n0:20 c", privacy: "public" }, media: {} }, { report: report() });
  assert.match(yt, /PLATFORM FIELDS · YOUTUBE/);
  assert.match(yt, /<dd>3 chapters<\/dd>/);
  assert.match(yt, /<dd>Public<\/dd>/);
  const ig = renderPostInspector(PLAN, { item_id: "i", platform: "instagram_reel", state: "draft", copy: { description: "hello" }, media: {} }, { report: report() });
  assert.match(ig, /PLATFORM FIELDS · INSTAGRAM/);
  assert.match(ig, /<dt>Share to feed<\/dt><dd>On<\/dd>/);
});

test("the rail explains TikTok delivery from the saved default", () => {
  const overview = { plans: [{ ...PLAN, items: [tiktok()] }] };
  const on = renderStudio(overview, { planId: "plan_1" }, { settings: { tiktok_inbox_default: true } });
  assert.match(on, /default to Inbox Draft/);
  const off = renderStudio(overview, { planId: "plan_1" }, { settings: { tiktok_inbox_default: false } });
  assert.match(off, /default to Dry run/);
  const unknown = renderStudio(overview, { planId: "plan_1" });
  assert.match(unknown, /could not be loaded/);
});

test("Inbox draft filtering keeps TikTok inbox drafts out of Published", () => {
  const items = [tiktok({ item_id: "a", state: "drafted_in_app" }), tiktok({ item_id: "b", state: "published", title: "Other" })];
  const overview = { plans: [{ ...PLAN, items }] };
  const inbox = renderStudio(overview, { planId: "plan_1", viewMode: "queue", stateFilter: "drafted_in_app" });
  assert.match(inbox, /CONTENT QUEUE \(1\)/);
  const published = renderStudio(overview, { planId: "plan_1", viewMode: "queue", stateFilter: "published" });
  assert.match(published, /CONTENT QUEUE \(1\)/);
});
