import test from "node:test";
import assert from "node:assert/strict";

import { reframeOps } from "../src/shell/creator-reframe.js";

const project = {
  canvas: { width: 1920, height: 1080, fps: "24/1" },
  tracks: [
    { id: "v1", kind: "video", clips: [{ id: "clip_1" }, { id: "clip_3" }] },
    { id: "s1", kind: "subtitle", clips: [], cues: [] },
  ],
};

test("reframes every video clip by id, then switches the canvas to 9:16 keeping the project fps", () => {
  const ops = reframeOps(project);
  assert.deepEqual(ops, [
    { type: "set_reframe", clip_id: "clip_1", mode: "center" },
    { type: "set_reframe", clip_id: "clip_3", mode: "center" },
    { type: "set_canvas", width: 1080, height: 1920, fps: "24/1" },
  ]);
});

test("falls back to 30 fps and the clip_id spelling some fixtures use", () => {
  const ops = reframeOps({ tracks: [{ kind: "video", clips: [{ clip_id: "c9" }] }] });
  assert.deepEqual(ops[0], { type: "set_reframe", clip_id: "c9", mode: "center" });
  assert.equal(ops.at(-1).fps, "30/1");
});

test("refuses a project with nothing to reframe instead of sending a half-applied edit", () => {
  assert.throws(() => reframeOps({ tracks: [] }), /no video clips/);
  assert.throws(() => reframeOps(null), /no video clips/);
});
