import test from "node:test";
import assert from "node:assert/strict";
import { attempt, failures } from "../src/shell/load-attempt.js";

test("a load that works gives its value and no error", async () => {
  assert.deepEqual(await attempt(Promise.resolve([1]), []), { value: [1], error: "" });
});

test("a load that fails gives the fallback to render with and the reason", async () => {
  const result = await attempt(Promise.reject(new Error("engine not connected")), []);
  assert.deepEqual(result, { value: [], error: "engine not connected" });
});

test("a rejection that is not an Error still gives a message", async () => {
  assert.equal((await attempt(Promise.reject("boom"), null)).error, "boom");
});

test("failures lists only the loads that failed", () => {
  const out = failures({ rules: { value: [], error: "x" }, phones: { value: [1], error: "" } });
  assert.deepEqual(out, { rules: "x" });
});
