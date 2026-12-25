import test from "node:test";
import assert from "node:assert/strict";

import { upsertJob } from "../src/shell/creator-jobs.js";

test("a job already created by an SSE event is updated, not listed twice, when the render reply lands", () => {
  const afterEvent = upsertJob([], { job_id: "j2", state: "running", progress: 0.28 });
  const afterReply = upsertJob(afterEvent, { job_id: "j2", state: "queued", progress: 0 });
  assert.equal(afterReply.length, 1);
  assert.equal(afterReply[0].job_id, "j2");
});

test("new jobs go to the top and existing ones keep their place when updated", () => {
  let jobs = upsertJob([], { job_id: "j1", state: "completed" });
  jobs = upsertJob(jobs, { job_id: "j2", state: "queued" });
  assert.deepEqual(jobs.map((job) => job.job_id), ["j2", "j1"]);
  jobs = upsertJob(jobs, { job_id: "j1", state: "completed", output: "renders/a.mp4" });
  assert.deepEqual(jobs.map((job) => job.job_id), ["j2", "j1"]);
  assert.equal(jobs[1].output, "renders/a.mp4");
});

test("a late, older reply never rolls a finished job back", () => {
  const done = [{ job_id: "j3", state: "completed", output: "renders/x.mp4" }];
  const merged = upsertJob(done, { job_id: "j3", state: "queued" });
  assert.equal(merged[0].state, "completed");
  assert.equal(merged[0].output, "renders/x.mp4");
});
