import test from "node:test";
import assert from "node:assert/strict";

import { renderPostInspector } from "../src/shell/views/studio-inspector.js";
import {
  settingsGroup,
  createDraft,
  applyChange,
  buildPatch,
  preflightRows,
  tagBudget,
} from "../src/shell/views/studio-settings-model.js";
import { renderSettingsDrawer } from "../src/shell/views/studio-settings-view.js";

const PLAN = { plan_id: "plan_1", campaign: { name: "Launch" } };

function youtubeItem(extra = {}) {
  return {
    item_id: "item_yt",
    platform: "youtube_short",
    state: "scheduled",
    publish_mode: "direct",
    copy: { title: "Product launch cut", description: "Behind the build", hashtags: ["#buildinpublic", "#studio"] },
    media: { path: "renders/short.mp4", width: 1080, height: 1920, duration_us: 34_000_000 },
    ...extra,
  };
}

function reelItem(extra = {}) {
  return {
    item_id: "item_ig",
    platform: "instagram_reel",
    state: "review",
    publish_mode: "direct",
    copy: { description: "Behind the build" },
    media: { path: "renders/short.mp4", width: 1080, height: 1920, duration_us: 34_000_000 },
    ...extra,
  };
}

function tiktokItem(extra = {}) {
  return {
    item_id: "item_tt",
    platform: "tiktok_video",
    state: "draft",
    publish_mode: "inbox",
    copy: { title: "POV edit breakdown" },
    media: { path: "renders/short.mp4", width: 1080, height: 1920, duration_us: 34_000_000 },
    ...extra,
  };
}

test("only YouTube, Instagram and TikTok video posts have platform settings", () => {
  assert.equal(settingsGroup("youtube_short"), "youtube");
  assert.equal(settingsGroup("youtube_long"), "youtube");
  assert.equal(settingsGroup("instagram_reel"), "instagram");
  assert.equal(settingsGroup("instagram_image"), "instagram");
  assert.equal(settingsGroup("tiktok_video"), "tiktok");
  assert.equal(settingsGroup("tiktok_carousel"), "");
  assert.equal(settingsGroup("x_post"), "");
});

test("the Post Inspector offers Platform settings only where they exist", () => {
  const withButton = renderPostInspector(PLAN, youtubeItem());
  assert.match(withButton, /data-studio-action="open-settings"/);
  assert.match(withButton, />Platform settings</);
  const textOnly = renderPostInspector(PLAN, { item_id: "item_x", platform: "x_post", state: "draft", copy: { text: "hi" } });
  assert.doesNotMatch(textOnly, /open-settings/);
});

test("YouTube drawer shows visibility, category, tags, thumbnail and pre-flight", () => {
  const item = youtubeItem();
  const html = renderSettingsDrawer(PLAN, item, createDraft(item), { violations: [] });
  for (const label of ["PLATFORM SETTINGS", "VISIBILITY", "CATEGORY", "TAGS", "THUMBNAIL", "PRE-FLIGHT"]) {
    assert.match(html, new RegExp(label), label);
  }
  assert.match(html, /Product launch cut/);
  assert.match(html, /JPG · PNG · ≤ 2 MB/);
  assert.match(html, /People &amp; Blogs/);
  assert.match(html, /#buildinpublic/);
  assert.match(html, /Saving clears approval and returns this post to draft/);
  for (const action of ["save", "reset", "close"]) {
    assert.match(html, new RegExp(`data-studio-settings-action="${action}"`), action);
  }
  assert.match(html, /role="dialog"/);
  assert.match(html, /aria-modal="true"/);
});

test("drawer text is escaped", () => {
  const item = youtubeItem({ copy: { title: "<img src=x onerror=alert(1)>" } });
  const html = renderSettingsDrawer(PLAN, item, createDraft(item), { violations: [] });
  assert.doesNotMatch(html, /<img src=x/);
  assert.match(html, /&lt;img src=x/);
});

test("Instagram Reel drawer has share-to-feed and cover frame; Image format hides them", () => {
  const reel = reelItem();
  const reelHtml = renderSettingsDrawer(PLAN, reel, createDraft(reel), { violations: [] });
  assert.match(reelHtml, /Share to feed/);
  assert.match(reelHtml, /COVER FRAME/);
  assert.match(reelHtml, /COVER IMAGE · OPTIONAL/);
  const draft = createDraft(reel);
  applyChange(draft, "format", "instagram_image");
  const imageHtml = renderSettingsDrawer(PLAN, reel, draft, { violations: [] });
  assert.doesNotMatch(imageHtml, /Share to feed/);
  assert.doesNotMatch(imageHtml, /COVER FRAME/);
  assert.match(imageHtml, /FORMAT/);
});

test("TikTok drawer keeps privacy disabled in inbox mode and every interaction off", () => {
  const item = tiktokItem();
  const html = renderSettingsDrawer(PLAN, item, createDraft(item), { violations: [] });
  assert.match(html, /Inbox draft/);
  assert.match(html, /<select[^>]*data-setting="privacy_level"[^>]*disabled/);
  assert.match(html, /Allow comments/);
  assert.match(html, /Allow duet/);
  assert.match(html, /Allow stitch/);
  assert.equal((html.match(/role="switch" aria-checked="false"/g) || []).length, 3);
  const direct = createDraft(item);
  applyChange(direct, "publish_mode", "direct");
  const directHtml = renderSettingsDrawer(PLAN, item, direct, { violations: [] });
  assert.doesNotMatch(directHtml, /<select[^>]*data-setting="privacy_level"[^>]*disabled/);
});

test("an untouched draft produces no patch", () => {
  for (const item of [youtubeItem(), reelItem(), tiktokItem()]) {
    assert.equal(buildPatch(item, createDraft(item)), null, item.platform);
  }
});

test("YouTube changes patch the whole copy so no other field is lost", () => {
  const item = youtubeItem();
  const draft = createDraft(item);
  applyChange(draft, "visibility", "unlisted");
  applyChange(draft, "category_id", "24");
  applyChange(draft, "tags:add", "#shorts");
  const patch = buildPatch(item, draft);
  assert.equal(patch.copy.title, "Product launch cut");
  assert.equal(patch.copy.description, "Behind the build");
  assert.equal(patch.copy.privacy, "unlisted");
  assert.equal(patch.copy.category_id, "24");
  assert.deepEqual(patch.copy.tags, ["buildinpublic", "studio", "shorts"]);
  assert.equal(patch.media, undefined);
  assert.equal(patch.platform, undefined);
});

test("tags are de-duplicated, trimmed of # and removable", () => {
  const item = youtubeItem();
  const draft = createDraft(item);
  applyChange(draft, "tags:add", "  #studio ");
  applyChange(draft, "tags:add", "");
  applyChange(draft, "tags:remove", 0);
  assert.deepEqual(buildPatch(item, draft).copy.tags, ["studio"]);
});

test("thumbnail path edits media and removing it drops the claimed size", () => {
  const item = youtubeItem({ media: { path: "renders/short.mp4", cover_path: "renders/old.png", cover_size_bytes: 10 } });
  const draft = createDraft(item);
  applyChange(draft, "cover_path", "renders/new.jpg");
  assert.equal(buildPatch(item, draft).media.cover_path, "renders/new.jpg");
  applyChange(draft, "cover_path", "");
  const media = buildPatch(item, draft).media;
  assert.equal(media.cover_path, undefined);
  assert.equal(media.cover_size_bytes, undefined);
  assert.equal(media.path, "renders/short.mp4");
});

test("Instagram settings patch copy, media and platform", () => {
  const item = reelItem();
  const draft = createDraft(item);
  applyChange(draft, "share_to_feed", false);
  applyChange(draft, "cover_offset_ms", 17000);
  applyChange(draft, "cover_public_url", "https://cdn.example.com/cover.jpg");
  const patch = buildPatch(item, draft);
  assert.equal(patch.copy.share_to_feed, false);
  assert.equal(patch.copy.description, "Behind the build");
  assert.equal(patch.media.cover_offset_ms, 17000);
  assert.equal(patch.media.cover_public_url, "https://cdn.example.com/cover.jpg");
  applyChange(draft, "format", "instagram_carousel");
  assert.equal(buildPatch(item, draft).platform, "instagram_carousel");
});

test("TikTok mode and interaction toggles patch copy.tiktok", () => {
  const item = tiktokItem();
  const draft = createDraft(item);
  applyChange(draft, "publish_mode", "direct");
  applyChange(draft, "privacy_level", "SELF_ONLY");
  applyChange(draft, "allow_comments", true);
  const patch = buildPatch(item, draft);
  assert.equal(patch.publish_mode, "direct");
  assert.equal(patch.copy.privacy_level, "SELF_ONLY");
  assert.equal(patch.copy.tiktok.allow_comments, true);
  assert.equal(patch.copy.tiktok.allow_duet, undefined);
});

test("tag budget matches the daemon rule", () => {
  assert.deepEqual(tagBudget(["studio", "launch"]), { count: 2, chars: 6 + 6 + 1, limit: 500 });
  assert.equal(tagBudget(["two words"]).chars, 9 + 2);
});

test("pre-flight rows report pass, warn and fail with counts", () => {
  const youtube = youtubeItem();
  const rows = preflightRows("youtube", createDraft(youtube), []);
  assert.deepEqual(rows.rows.map((row) => row.label), ["Title length", "Short duration", "Aspect ratio", "Thumbnail", "API quota"]);
  assert.equal(rows.rows.find((row) => row.label === "Aspect ratio").status, "pass");
  assert.equal(rows.rows.find((row) => row.label === "API quota").status, "warn");

  const reel = reelItem();
  const staged = preflightRows("instagram", createDraft(reel), []);
  assert.equal(staged.rows.find((row) => row.label === "Public media URL").status, "fail");
  assert.match(staged.summary, /1 fail/);

  const withServer = preflightRows("youtube", createDraft(youtube), [
    { code: "thumbnail_too_large", field: "media.cover_path", message: "thumbnail is 3 MB" },
  ]);
  assert.equal(withServer.rows.at(-1).status, "fail");
  assert.match(withServer.rows.at(-1).detail, /thumbnail_too_large/);
});

test("long titles fail the pre-flight length check", () => {
  const item = youtubeItem({ copy: { title: "x".repeat(101) } });
  const row = preflightRows("youtube", createDraft(item), []).rows[0];
  assert.equal(row.status, "fail");
  assert.equal(row.detail, "101 / 100");
});
