import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_APPEARANCE,
  normalizeAppearance,
  resolveContrast,
  resolveMotion,
  resolveScreenReader,
} from "../src/shell/appearance.js";

test("normalizeAppearance falls back on invalid values", () => {
  assert.deepEqual(
    normalizeAppearance({
      theme: "neon",
      contrast: "more",
      text_size: "huge",
      density: "compact",
      motion: "reduced",
      screen_reader: "loud",
    }),
    {
      theme: DEFAULT_APPEARANCE.theme,
      contrast: "more",
      text_size: DEFAULT_APPEARANCE.text_size,
      density: "compact",
      motion: "reduced",
      screen_reader: "auto",
    },
  );
  assert.equal(DEFAULT_APPEARANCE.screen_reader, "auto");
  for (const value of ["auto", "on", "off"]) {
    assert.equal(normalizeAppearance({ screen_reader: value }).screen_reader, value);
  }
});

test("resolveContrast and resolveMotion honor system preference when set to system", () => {
  assert.equal(resolveContrast("system", true), "more");
  assert.equal(resolveContrast("system", false), "standard");
  assert.equal(resolveContrast("standard", true), "standard");
  assert.equal(resolveMotion("system", true), "reduced");
  assert.equal(resolveMotion("system", false), "full");
  assert.equal(resolveMotion("full", true), "full");
});

test("resolveScreenReader honors explicit choices and Auto fallback", () => {
  assert.equal(resolveScreenReader("on", false), "on");
  assert.equal(resolveScreenReader("off", true), "off");
  assert.equal(resolveScreenReader("auto", true), "on");
  assert.equal(resolveScreenReader("auto", false), "off");
  assert.equal(resolveScreenReader("auto"), "off");
  assert.equal(resolveScreenReader("unexpected", true), "on");
  assert.equal(resolveScreenReader("unexpected", false), "off");
});
