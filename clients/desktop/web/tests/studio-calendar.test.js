import test from "node:test";
import assert from "node:assert/strict";

import { renderStudio } from "../src/shell/views/studio.js";
import { renderPostInspector } from "../src/shell/views/studio-inspector.js";
import { renderRoutines } from "../src/shell/views/routines.js";

const SAMPLE_OVERVIEW = {
  workflows: [
    { id: "launch_pipeline", name: "Long video -> multi-platform", stages: ["Script", "Cut", "Publish"] },
  ],
  plans: [
    {
      plan_id: "plan_1",
      campaign: { name: "Launch Week" },
      items: [
        {
          item_id: "item_1",
          platform: "youtube_short",
          state: "scheduled",
          publish_mode: "dry_run",
          scheduled_for: "2026-12-28T17:00:00Z",
          content_hash: "sha256:9f2c4e1ab71d",
          approval: { state: "pending" },
          media: { path: "renders/launch-short.mp4", width: 1080, height: 1920, duration_us: 34_000_000 },
          copy: { title: "Launch cut", description: "Behind the build", hashtags: ["#launch"] },
        },
        {
          item_id: "item_2",
          platform: "instagram_reel",
          state: "draft",
          publish_mode: "dry_run",
          copy: { title: "Reel draft", description: "Quick cut" },
        },
        {
          item_id: "item_3",
          platform: "x_post",
          state: "published",
          publish_mode: "dry_run",
          copy: { text: "Live now!" },
        },
      ],
    },
  ],
};

test("renders calendar, state/platform filters, and Post Inspector with all actions", () => {
  const html = renderStudio(SAMPLE_OVERVIEW, { planId: "plan_1", viewMode: "calendar" });
  assert.match(html, /Content calendar &amp; social queue/);
  assert.match(html, /data-studio-state-filter="scheduled"/);
  assert.match(html, /data-studio-platform-filter/);
  assert.match(html, /Approve & Schedule/);
  assert.match(html, /Dry Run/);
  assert.match(html, /Reschedule/);
  assert.match(html, /Export Bundle/);
  assert.match(html, /Cancel slot/);
  assert.match(html, /data-studio-schedule-input/);
  assert.match(html, /1080×1920 ✓/);
  assert.match(html, /Duration 0:34 ✓/);
  assert.match(html, /data-studio-action="load-preview"/);
});

test("filters queue view by state and platform", () => {
  const html = renderStudio(SAMPLE_OVERVIEW, {
    planId: "plan_1",
    viewMode: "queue",
    stateFilter: "draft",
    platformFilter: "instagram",
  });
  assert.match(html, /CONTENT QUEUE \(1\)/);
  assert.match(html, /Reel draft/);
  assert.doesNotMatch(html, /Live now!/);
});

test("Post Inspector handles empty state and copy-only items", () => {
  assert.match(renderPostInspector({ plan_id: "p" }, null), /Select a post/);
  const html = renderPostInspector(
    { plan_id: "p" },
    {
      item_id: "i9",
      platform: "x_post",
      state: "idea",
      copy: { text: "Thread idea" },
    },
  );
  assert.match(html, /Copy-only OK/);
  assert.match(html, /Cancel draft/);
});

test("Routines view includes Content calendar tab", () => {
  const html = renderRoutines([], []);
  assert.match(html, /href="#\/studio"/);
  assert.match(html, /Content calendar/);
});
