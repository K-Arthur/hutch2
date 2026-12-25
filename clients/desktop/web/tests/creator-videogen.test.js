import test from "node:test";
import assert from "node:assert/strict";

import {
  activeModelFor,
  buildGeneratePayload,
  defaultVideoGenDraft,
  estimateDraftUsd,
  projectSyntheticClips,
  requiresPromotionConfirm,
  spendCapStatus,
} from "../src/shell/views/creator-videogen-model.js";
import { renderVideoGenDrawer } from "../src/shell/views/creator-videogen-drawer.js";
import { renderCreatorVideo } from "../src/shell/views/creator-video.js";
import { renderPostInspector } from "../src/shell/views/studio-inspector.js";
import { preflightRows } from "../src/shell/views/studio-settings-model.js";

test("default draft uses cheap 480p / 5s pass without confirmation", () => {
  const draft = defaultVideoGenDraft();
  assert.equal(draft.resolution, "480p");
  assert.equal(draft.duration_s, 5);
  assert.equal(draft.stage, "draft");
  assert.equal(draft.confirmed, false);
  assert.equal(requiresPromotionConfirm(draft), false);
  assert.equal(activeModelFor(draft), "grok-imagine-video-1.5-lite");
  assert.equal(estimateDraftUsd(draft), 0.1);
});

test("promotion to 720p/1080p or >5s requires explicit confirmation", () => {
  assert.equal(requiresPromotionConfirm(defaultVideoGenDraft({ resolution: "720p" })), true);
  assert.equal(requiresPromotionConfirm(defaultVideoGenDraft({ resolution: "1080p" })), true);
  assert.equal(requiresPromotionConfirm(defaultVideoGenDraft({ duration_s: 8 })), true);
  assert.equal(requiresPromotionConfirm(defaultVideoGenDraft({ stage: "final" })), true);

  const promoted = defaultVideoGenDraft({
    stage: "final",
    resolution: "1080p",
    duration_s: 5,
    confirmed: true,
    seed: 4242,
    prompt: "Slow push-in on coffee mug",
  });
  const payload = buildGeneratePayload(promoted);
  assert.equal(payload.model, "grok-imagine-video-1.5");
  assert.equal(payload.confirmed, true);
  assert.equal(payload.continuity.seed, 4242);
  assert.equal(estimateDraftUsd(promoted), 0.75);
});

test("spend-cap meter reports ok, local, and 402 blocked states", () => {
  const ok = spendCapStatus(0.1, { per_day_cap_usd: 2.0, day_spent_usd: 0.4 });
  assert.equal(ok.allowed, true);
  assert.equal(ok.tone, "success");
  assert.match(ok.label, /0\.50 \/ \$2\.00/);

  const blocked = spendCapStatus(0.75, { per_day_cap_usd: 1.0, day_spent_usd: 0.4 });
  assert.equal(blocked.allowed, false);
  assert.equal(blocked.tone, "error");
  assert.match(blocked.label, /402 spend_cap_exceeded/);

  const local = spendCapStatus(0, {});
  assert.equal(local.allowed, true);
  assert.equal(local.tone, "primary");
});

test("drawer renders draft_480p and promote_1080p states and blocks submit over cap", () => {
  assert.equal(renderVideoGenDrawer({ draft: defaultVideoGenDraft({ open: false }) }), "");

  const draftHtml = renderVideoGenDrawer({
    draft: defaultVideoGenDraft({ open: true, prompt: "Golden hour studio desk" }),
    jobs: [
      {
        job_id: "vg_1",
        state: "completed",
        request: { mode: "text_to_video", resolution: "480p", duration_s: 5 },
        asset_sha256: "abcdef0123456789",
      },
    ],
  });
  assert.match(draftHtml, /data-stage="draft_480p"/);
  assert.match(draftHtml, /Generate 480p draft/);
  assert.match(draftHtml, /Promote 1080p/);
  assert.match(draftHtml, /altered_or_synthetic_content: true · locked/);

  const blockedHtml = renderVideoGenDrawer({
    draft: defaultVideoGenDraft({ open: true, promoteJobId: "vg_1", stage: "final", resolution: "1080p" }),
    estimate: { estimate: { usd: 0.75 }, spend: { per_day_cap_usd: 0.5, day_spent_usd: 0 } },
  });
  assert.match(blockedHtml, /data-stage="promote_1080p"/);
  assert.match(blockedHtml, /Confirm &amp; render 1080p/);
  assert.match(blockedHtml, /disabled/);
});

test("timeline extracts synthetic clips and renders V2 B-roll lane", () => {
  const project = {
    project_id: "p1",
    revision: 2,
    canvas: { width: 1920, height: 1080 },
    assets: {
      a_gen: { path: "footage/b-roll/gen-vg_1.mp4", provenance: { synthetic_media: true, provider: "xai", model: "grok-imagine-video-1.5" } },
    },
    tracks: [
      { id: "v1", kind: "video", clips: [{ clip_id: "c1", source_in_us: 0, source_out_us: 5_000_000 }] },
      { id: "v2", kind: "video", clips: [{ clip_id: "c_ai", asset: "a_gen", synthetic_media: true, source_in_us: 0, source_out_us: 5_000_000 }] },
    ],
  };
  const synth = projectSyntheticClips(project);
  assert.equal(synth.length, 1);
  assert.equal(synth[0].clip.clip_id, "c_ai");
  const html = renderCreatorVideo({ activeProject: project, videos: [], jobs: [] }, {});
  assert.match(html, /Generate B-roll/);
  assert.match(html, /V2 B-ROLL/);
  assert.match(html, /AI · synthetic · c_ai/);
});

test("synthetic disclosure badge and YT/IG/TT pre-flight rows enforce provenance", () => {
  const disclosedItem = {
    item_id: "it1",
    platform: "youtube_short",
    state: "draft",
    copy: { title: "Demo", altered_or_synthetic_content: true },
    media: { path: "renders/cut.mp4", altered_or_synthetic_content: true },
  };
  const inspectorHtml = renderPostInspector({ plan_id: "pl1" }, disclosedItem);
  assert.match(inspectorHtml, /AI \/ Synthetic disclosure required/);

  const ytPass = preflightRows("youtube", {
    platform: "youtube_short",
    copy: { title: "Demo", altered_or_synthetic_content: true },
    media: { altered_or_synthetic_content: true },
    tags: [],
  });
  assert.ok(ytPass.rows.some((r) => r.label === "Altered / synthetic content" && r.status === "pass" && r.detail.includes("containsSyntheticMedia")));

  const igFail = preflightRows("instagram", {
    platform: "instagram_reel",
    copy: { description: "Demo", altered_or_synthetic_content: false },
    media: { altered_or_synthetic_content: true },
    tags: [],
  });
  assert.ok(igFail.rows.some((r) => r.label === "Altered / synthetic content" && r.status === "fail"));

  const ttPass = preflightRows("tiktok", {
    platform: "tiktok_video",
    publishMode: "direct",
    copy: { altered_or_synthetic_content: true },
    media: { altered_or_synthetic_content: true },
    tags: [],
  });
  assert.ok(ttPass.rows.some((r) => r.label === "Altered / synthetic content" && r.status === "pass" && r.detail.includes("is_aigc")));
});
