import test from "node:test";
import assert from "node:assert/strict";

import { applyScreenReaderDetection } from "../src/shell/appearance.js";
import {
  createScreenReaderController,
  initialScreenReaderState,
} from "../src/shell/screen-reader-controller.js";

test("controller resolves explicit choices without probing and Auto via env detection", async () => {
  const state = {
    preferences: { appearance: { screen_reader: "off" } },
    route: { name: "settings", tab: "appearance", query: new URLSearchParams() },
    screenReader: initialScreenReaderState({ appearance: { screen_reader: "off" } }),
  };
  assert.deepEqual(state.screenReader, {
    choice: "off",
    available: true,
    enabled: false,
    detected: false,
    source: "none",
  });
  let probes = 0;
  let renders = 0;
  const api = {
    screenReaderDetect: async (choice) => {
      probes += 1;
      return { choice, available: true, enabled: true, source: "env", error: null };
    },
  };
  const controller = createScreenReaderController({
    state,
    api,
    renderRoute: async () => {
      renders += 1;
    },
  });
  await controller.refresh();
  assert.equal(probes, 0);
  assert.equal(state.screenReader.enabled, false);
  assert.equal(renders, 1);

  state.preferences.appearance.screen_reader = "on";
  await controller.refresh();
  assert.equal(probes, 0);
  assert.equal(state.screenReader.enabled, true);
  assert.equal(state.screenReader.available, true);

  state.preferences.appearance.screen_reader = "auto";
  await controller.refresh();
  assert.equal(probes, 1);
  assert.equal(state.screenReader.enabled, true);
  assert.equal(state.screenReader.detected, true);
  assert.equal(state.screenReader.source, "env");

  api.screenReaderDetect = async () => {
    throw new Error("probe failed");
  };
  state.screenReader = null;
  await controller.refresh();
  assert.equal(state.screenReader.enabled, false);
  assert.equal(state.screenReader.available, false);
  assert.equal(state.screenReader.source, "none");
  assert.match(state.screenReader.error, /probe failed/);
  applyScreenReaderDetection(false);
});
