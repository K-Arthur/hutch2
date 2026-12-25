import test from "node:test";
import assert from "node:assert/strict";

import { findProjectForFile } from "../src/shell/creator-project.js";

const detail = (id, path) => ({ project_id: id, assets: { a1: { path } }, tracks: [{ kind: "video", clips: [{ asset: "a1" }] }] });

test("reuses an existing project built from the same file instead of creating another", async () => {
  const fetched = [];
  const api = {
    async mediaProjectGet(id) {
      fetched.push(id);
      return id === "p_old" ? detail(id, "other/gappy-talk.mp4") : detail(id, "gappy-talk.mp4");
    },
  };
  const projects = [
    { project_id: "p_launch", name: "launch-cut.mp4" },
    { project_id: "p_old", name: "gappy-talk.mp4" },
    { project_id: "p_new", name: "gappy-talk.mp4" },
  ];
  const found = await findProjectForFile(api, projects, "gappy-talk.mp4");
  assert.equal(found.project_id, "p_new");
  assert.deepEqual(fetched, ["p_old", "p_new"], "only same-named projects are fetched, and the source path is verified");
});

test("returns null when no project was built from the file", async () => {
  const api = { mediaProjectGet: async () => detail("p1", "different.mp4") };
  assert.equal(await findProjectForFile(api, [{ project_id: "p1", name: "x.mp4" }], "x.mp4"), null);
  assert.equal(await findProjectForFile(api, [], "x.mp4"), null);
  assert.equal(await findProjectForFile(api, undefined, "x.mp4"), null);
});
