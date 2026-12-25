import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SHELL = resolve(dirname(fileURLToPath(import.meta.url)), "../src/shell");
const STATIC_IMPORT = /^\s*(?:import|export)\s[^"']*?from\s+["'](\.[^"']+)["']|^\s*import\s+["'](\.[^"']+)["']/gm;

// Anything the Creator, calendar or Creator settings screens need must stay off the warm-start path.
const CREATOR_ONLY = [
  /creator-video/,
  /creator-stage/,
  /creator-presets/,
  /creator-videogen/,
  /safe-zones/,
  /studio-/,
  /screens-studio/,
  /settings-creator/,
  /views\/creator/,
  /views\/studio/,
  /views\/settings-creator/,
  /creator-plan/,
  /creator-qc/,
  /creator-export/,
  /creator-start/,
  /screens-creator-plan/,
  /settings-video-editor/,
];

function reachableFrom(entry) {
  const seen = new Set();
  const queue = [resolve(SHELL, entry)];
  while (queue.length) {
    const file = queue.pop();
    if (seen.has(file) || !existsSync(file)) continue;
    seen.add(file);
    const text = readFileSync(file, "utf8");
    for (const match of text.matchAll(STATIC_IMPORT)) {
      const target = match[1] || match[2];
      queue.push(resolve(dirname(file), target));
    }
  }
  return [...seen].map((file) => file.slice(SHELL.length + 1));
}

test("the warm-start module graph never statically reaches Creator, calendar or Creator settings code", () => {
  const graph = reachableFrom("main.js");
  assert.ok(graph.length > 20, "the graph was actually walked");
  const leaked = graph.filter((file) => CREATOR_ONLY.some((pattern) => pattern.test(file)));
  assert.deepEqual(leaked, []);
});

test("the creator screens are reached only through dynamic imports", () => {
  const sources = {
    "screens.js": readFileSync(join(SHELL, "screens.js"), "utf8"),
    "bindings.js": readFileSync(join(SHELL, "bindings.js"), "utf8"),
    "settings-bindings.js": readFileSync(join(SHELL, "settings-bindings.js"), "utf8"),
  };
  assert.match(sources["screens.js"], /await import\("\.\/screens-studio\.js"\)/);
  assert.match(sources["bindings.js"], /await import\("\.\/creator-video-bind\.js"\)/);
  assert.match(sources["bindings.js"], /await import\("\.\/studio-bindings\.js"\)/);
  assert.match(sources["settings-bindings.js"], /import\("\.\/settings-creator-bind\.js"\)/);
  assert.doesNotMatch(sources["settings-bindings.js"], /^import .*settings-creator-bind/m);
});

test("the plan, delivery check and start flows load only after the Video studio opens", () => {
  const video = readFileSync(join(SHELL, "creator-video-bind.js"), "utf8");
  assert.match(video, /import\("\.\/creator-plan-bind\.js"\)/);
  assert.doesNotMatch(video, /^import .*creator-plan-bind/m);
  const loader = readFileSync(join(SHELL, "screens-studio.js"), "utf8");
  assert.match(loader, /await import\("\.\/screens-creator-plan\.js"\)/);
  const plan = readFileSync(join(SHELL, "creator-plan-bind.js"), "utf8");
  assert.match(plan, /qc\.dispose\(\)/);
  assert.match(plan, /timers\.forEach\(\(timer\) => window\.clearTimeout\(timer\)\)/);
  const qc = readFileSync(join(SHELL, "creator-qc-controller.js"), "utf8");
  assert.match(qc, /function dispose\(\)[\s\S]*mediaPreviewClose/);
});

test("the idle Video studio stays idle: no timers, polling or intervals in the plan flow", () => {
  for (const file of ["creator-plan-bind.js", "creator-plan-controller.js", "creator-qc-controller.js", "creator-export-controller.js", "creator-start-controller.js", "screens-creator-plan.js"]) {
    const text = readFileSync(join(SHELL, file), "utf8");
    assert.doesNotMatch(text, /setInterval|requestAnimationFrame/, file);
  }
  const bind = readFileSync(join(SHELL, "creator-plan-bind.js"), "utf8");
  assert.equal((bind.match(/setTimeout/g) || []).length, 1, "only the 8 s toast dismissal uses a timer");
});

test("leaving the Video studio or calendar releases decoders and listeners", () => {
  const video = readFileSync(join(SHELL, "creator-video-bind.js"), "utf8");
  assert.match(video, /parseHash\(\)\.name !== "creator"\) cleanup\(\)/);
  assert.match(video, /addEventListener\("pagehide", cleanup\)/);
  assert.match(video, /controller\.dispose\(\)/);
  const studio = readFileSync(join(SHELL, "studio-bindings.js"), "utf8");
  assert.match(studio, /parseHash\(\)\.name !== "studio"/);
  assert.match(studio, /releaseMedia\(\)/);
  const controller = readFileSync(join(SHELL, "creator-video-controller.js"), "utf8");
  assert.match(controller, /function dispose\(\)[\s\S]*stopSse\(\);[\s\S]*releaseMedia\(\);/);
});
