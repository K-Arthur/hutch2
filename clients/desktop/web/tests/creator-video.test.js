import test from "node:test";
import assert from "node:assert/strict";

import { renderCreatorVideo, renderJobList, formatTimeUs } from "../src/shell/views/creator-video.js";
import { releaseVideoElement } from "../src/shell/creator-video-controller.js";
import { renderFiles, renderFile } from "../src/shell/views/files.js";

test("renders Video & Timeline workspace with quick actions, safe zones, and live jobs", () => {
  const html = renderCreatorVideo(
    {
      status: { available: true },
      videos: [{ path: "clips/launch.mp4", name: "launch.mp4", kind: "MP4", size: "12 MB" }],
      projects: [{ project_id: "prj_1", name: "Launch Cut" }],
      activeProject: {
        project_id: "prj_1",
        revision: 3,
        canvas: { width: 1080, height: 1920 },
        tracks: [
          {
            kind: "video",
            clips: [{ clip_id: "clip_1", source_in_us: 0, source_out_us: 8_500_000 }],
          },
          {
            kind: "subtitle",
            cues: [{ start_us: 0, end_us: 2_000_000, text: "Launch day." }],
          },
        ],
      },
      jobs: [
        {
          job_id: "job_1",
          output: "renders/launch-studio.mp4",
          state: "rendering",
          percent: 67,
          fps: 86.4,
          eta_seconds: 3,
          encoder: "h264_nvenc",
        },
      ],
    },
    { selectedFile: "clips/launch.mp4", safeZone: "tiktok" },
  );

  assert.match(html, /Video &amp; timeline studio/);
  assert.match(html, /Remove silences/);
  assert.match(html, /Generate captions/);
  assert.match(html, /Reframe 9:16/);
  assert.match(html, /Render export/);
  assert.match(html, /Launch day\./);
  assert.match(html, /data-creator-cancel-job="job_1"/);
  assert.match(html, /67% · 86\.4 fps · ETA 3s · h264_nvenc/);
  assert.match(html, /9:16/);
  assert.equal(formatTimeUs(8_500_000), "00:08.5");
});

test("releaseVideoElement pauses decoder, clears src, removes tracks, revokes blob, and closes preview", () => {
  let paused = false;
  let loaded = false;
  let srcRemoved = false;
  let trackRemoved = false;
  let closedId = "";
  const video = {
    pause() { paused = true; },
    load() { loaded = true; },
    removeAttribute(attr) { if (attr === "src") srcRemoved = true; },
    querySelectorAll(sel) {
      return sel === "track" ? [{ remove() { trackRemoved = true; } }] : [];
    },
  };
  const state = { previewId: "tok_abc123", blobUrl: "blob:local/123" };
  const api = {
    mediaPreviewClose(id) {
      closedId = id;
      return Promise.resolve({ ok: true });
    },
  };
  const originalRevoke = URL.revokeObjectURL;
  let revoked = "";
  URL.revokeObjectURL = (url) => { revoked = url; };
  try {
    releaseVideoElement(video, state, api);
  } finally {
    URL.revokeObjectURL = originalRevoke;
  }
  assert.equal(paused, true);
  assert.equal(loaded, true);
  assert.equal(srcRemoved, true);
  assert.equal(trackRemoved, true);
  assert.equal(revoked, "blob:local/123");
  assert.equal(closedId, "tok_abc123");
  assert.equal(state.previewId, "");
  assert.equal(state.blobUrl, "");
});

test("Files view links to Video studio tab and video file CTA", () => {
  const listHtml = renderFiles([], "all", "", []);
  assert.match(listHtml, /href="#\/creator"/);
  assert.match(listHtml, /Video studio/);

  const detailHtml = renderFile(
    {
      file: {
        id: "att-vid",
        name: "clip.mp4",
        kind: "MP4",
        size: "4 MB",
        made_by: "you",
        made_by_name: "You",
        from_chat_title: "Edit",
        when: "Just now",
        summary: "Raw clip",
        versions: [],
        exports: [],
      },
    },
    [],
  );
  assert.match(detailHtml, /data-video-file-cta/);
  assert.match(detailHtml, /Open in Video studio/);
});

test("renderJobList shows preview link when completed and cancel when active", () => {
  const html = renderJobList([
    { job_id: "j1", output: "out1.mp4", state: "completed", percent: 100, verification: { ok: true, lufs: -14.1 } },
    { job_id: "j2", output: "out2.mp4", state: "queued", percent: 0 },
  ]);
  assert.match(html, /data-creator-preview-path="out1\.mp4"/);
  assert.match(html, /-14\.1 LUFS/);
  assert.match(html, /data-creator-cancel-job="j2"/);
});
