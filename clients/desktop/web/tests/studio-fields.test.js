import test from "node:test";
import assert from "node:assert/strict";

import { platformFields } from "../src/shell/views/studio-fields.js";

const rows = (fields) => Object.fromEntries(fields.rows.map((r) => [r.label, r.value]));

test("YouTube shows title, chapters, tags, thumbnail and privacy", () => {
  const fields = platformFields({
    platform: "youtube_short",
    copy: {
      title: "Three small fixes",
      description: "0:00 Intro\n0:30 Fix one\n1:10 Fix two\nBody text",
      tags: ["editing", "tips"],
      privacy: "unlisted",
    },
    media: { cover_path: "covers/fix.png" },
  });
  assert.equal(fields.group, "youtube");
  assert.equal(fields.title, "YOUTUBE");
  assert.deepEqual(rows(fields), {
    Title: "17 / 100",
    Chapters: "3 chapters",
    Tags: "2 tags · 12 / 500",
    Thumbnail: "fix.png",
    Privacy: "Unlisted",
  });
});

test("YouTube defaults: no chapters, no tags, automatic thumbnail, private", () => {
  const values = rows(platformFields({ platform: "youtube_long", copy: { title: "T" }, media: {} }));
  assert.equal(values.Chapters, "None");
  assert.equal(values.Tags, "None");
  assert.equal(values.Thumbnail, "Automatic frame");
  assert.equal(values.Privacy, "Private");
});

test("Instagram shows caption, format, cover and share to feed", () => {
  const fields = platformFields({
    platform: "instagram_reel",
    copy: { description: "Behind the build", share_to_feed: false },
    media: { cover_offset_ms: 2500 },
  });
  assert.equal(fields.title, "INSTAGRAM");
  assert.deepEqual(rows(fields), {
    Caption: "16 / 2200",
    Format: "Reel",
    Cover: "Frame at 2.5 s",
    "Share to feed": "Off",
  });
  assert.equal(rows(platformFields({ platform: "instagram_carousel", copy: {}, media: {} })).Format, "Carousel");
  assert.equal(rows(platformFields({ platform: "instagram_reel", copy: {}, media: {} }))["Share to feed"], "On");
});

test("TikTok shows caption, privacy, interactions and the delivery mode", () => {
  const inbox = platformFields({
    platform: "tiktok_video",
    publish_mode: "inbox",
    copy: { description: "POV edit breakdown", tiktok: { allow_comments: true } },
    media: {},
  });
  assert.equal(inbox.title, "TIKTOK");
  assert.deepEqual(rows(inbox), {
    Caption: "18 / 2200",
    Privacy: "Chosen in TikTok",
    Comments: "On",
    Duet: "Off",
    Stitch: "Off",
    Mode: "Inbox draft",
  });
  const direct = rows(
    platformFields({ platform: "tiktok_video", publish_mode: "direct", copy: { privacy_level: "SELF_ONLY" }, media: {} }),
  );
  assert.equal(direct.Privacy, "Only me");
  assert.equal(direct.Mode, "Direct post");
  assert.equal(rows(platformFields({ platform: "tiktok_video", publish_mode: "direct", copy: {}, media: {} })).Privacy, "Not chosen");
});

test("modes other than inbox and direct are named plainly", () => {
  const mode = (publish_mode) => rows(platformFields({ platform: "tiktok_video", publish_mode, copy: {}, media: {} })).Mode;
  assert.equal(mode("dry_run"), "Dry run");
  assert.equal(mode("export"), "Export bundle");
});

test("text platforms have no platform field panel", () => {
  assert.equal(platformFields({ platform: "x_post", copy: { text: "hi" } }), null);
});
