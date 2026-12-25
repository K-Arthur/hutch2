import test from "node:test";
import assert from "node:assert/strict";

import { planSilenceRemoval } from "../src/shell/creator-silence.js";

test("detects silences with the daemon analyzer and sends explicit intervals, never `detect`", async () => {
  const calls = [];
  const api = {
    async mediaAnalyze(request) {
      calls.push(request);
      return {
        probe: {},
        silences: [
          { start_us: 1_000_000, end_us: 1_800_000 },
          { start_us: 4_000_000, end_us: 4_500_000, extra: "ignored" },
        ],
        scenes: [],
        transcript: { words: [] },
      };
    },
  };
  const plan = await planSilenceRemoval(api, "clips/launch-cut.mp4");
  assert.deepEqual(calls, [{ path: "clips/launch-cut.mp4" }]);
  assert.equal(plan.op.type, "remove_silence");
  assert.equal("detect" in plan.op, false);
  assert.deepEqual(plan.op.silences, [
    { start_us: 1_000_000, end_us: 1_800_000 },
    { start_us: 4_000_000, end_us: 4_500_000 },
  ]);
  assert.equal(plan.op.margin_us, 80_000);
  assert.match(plan.label, /2 silences/);
  assert.match(plan.label, /1\.3 s/);
});

test("reports an honest no-op when the audio has no silences", async () => {
  const plan = await planSilenceRemoval({ mediaAnalyze: async () => ({ silences: [] }) }, "a.mp4");
  assert.equal(plan.op, null);
  assert.match(plan.message, /No silences/);
});

test("says so when the source has no audio track to analyse", async () => {
  const plan = await planSilenceRemoval({ mediaAnalyze: async () => ({ silences: [], probe: { audio: null } }) }, "a.mp4");
  assert.equal(plan.op, null);
  assert.match(plan.message, /no audio/i);
});

test("refuses without a source path and lets analyzer failures reach the caller", async () => {
  await assert.rejects(() => planSilenceRemoval({ mediaAnalyze: async () => ({}) }, ""), /Select a workspace video/);
  await assert.rejects(
    () => planSilenceRemoval({ mediaAnalyze: async () => { throw new Error("silence_detection_failed: boom"); } }, "a.mp4"),
    /silence_detection_failed/,
  );
});

import { projectMatchesFile, projectSourcePath } from "../src/shell/views/creator-video-model.js";

const daemonProject = {
  project_id: "prj_1",
  assets: {
    a2: { kind: "video", path: "broll/gen.mp4" },
    a1: { kind: "video", path: "launch-cut.mp4" },
  },
  tracks: [
    { id: "v1", kind: "video", clips: [{ id: "clip_1", asset: "a1", source_in_us: 0, source_out_us: 1 }] },
    { id: "s1", kind: "subtitle", clips: [], cues: [] },
  ],
};

test("projectSourcePath reads the daemon's asset map through the first video clip", () => {
  assert.equal(projectSourcePath(daemonProject), "launch-cut.mp4");
  assert.equal(projectSourcePath({ assets: { a9: { path: "only.mp4" } }, tracks: [] }), "only.mp4");
  assert.equal(projectSourcePath({ assets: [{ path: "legacy.mp4" }] }), "legacy.mp4");
  assert.equal(projectSourcePath(null), "");
  assert.equal(projectSourcePath({ assets: {} }), "");
});

test("a project only matches the video on screen when it was built from that file", () => {
  assert.equal(projectMatchesFile(daemonProject, "launch-cut.mp4"), true);
  assert.equal(projectMatchesFile(daemonProject, "gappy-talk.mp4"), false);
  assert.equal(projectMatchesFile(daemonProject, ""), true);
  assert.equal(projectMatchesFile(null, "launch-cut.mp4"), false);
  assert.equal(projectMatchesFile({ project_id: "p", assets: {} }, "x.mp4"), true);
});
