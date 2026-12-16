import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_APPEARANCE,
  normalizeAppearance,
  resolveContrast,
  resolveMotion,
} from "../src/shell/appearance.js";

test("normalizeAppearance falls back on invalid values", () => {
  assert.deepEqual(
    normalizeAppearance({
      theme: "neon",
      contrast: "more",
      text_size: "huge",
      density: "compact",
      motion: "reduced",
    }),
    {
      theme: DEFAULT_APPEARANCE.theme,
      contrast: "more",
      text_size: DEFAULT_APPEARANCE.text_size,
      density: "compact",
      motion: "reduced",
    },
  );
});

test("resolveContrast and resolveMotion honor system preference when set to system", () => {
  assert.equal(resolveContrast("system", true), "more");
  assert.equal(resolveContrast("system", false), "standard");
  assert.equal(resolveContrast("standard", true), "standard");
  assert.equal(resolveMotion("system", true), "reduced");
  assert.equal(resolveMotion("system", false), "full");
  assert.equal(resolveMotion("full", true), "full");
});
