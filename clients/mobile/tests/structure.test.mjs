import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");

test("runtime code has no preview fixture or mock bridge fallback", () => {
  const api = read("web/api.js");
  assert.doesNotMatch(api, /__HUTCH_MOCK__/);
  assert.doesNotMatch(api, /preview/);
  assert.match(api, /__TAURI__/);
  const files = fs.readdirSync(path.join(ROOT, "web")).filter((name) => name.endsWith(".js"));
  for (const name of files) {
    assert.doesNotMatch(read(`web/${name}`), /__HUTCH_MOCK__/, name);
  }
});

test("practice gate renders the daemon proof approval, not a hardcoded fixture", () => {
  const renderer = read("web/approval-render.js");
  assert.doesNotMatch(renderer, /Call the venue/);
  assert.doesNotMatch(renderer, /Dana Okafor/);
  assert.doesNotMatch(renderer, /Hutch wants to add a reminder/);
  assert.match(renderer, /state\.practiceApproval/);
  assert.match(renderer, /practiceOption\(withDisabled, "approve_once"\)/);
});

test("brand lockup and token systems are present on the phone client", () => {
  const components = read("web/components.js");
  const render = read("web/render.js");
  const tokens = read("web/tokens.css");
  const shell = read("web/shell.css");
  assert.match(components, /function brandMark\(/);
  assert.match(components, /function brandWordmark\(/);
  assert.match(components, /function brandLockup\(/);
  assert.match(render, /brandLockup\("Hutch"\)/);
  assert.ok(fs.existsSync(path.join(ROOT, "web/assets/brand/mark.svg")));
  assert.ok(fs.existsSync(path.join(ROOT, "web/assets/brand/wordmark.svg")));
  for (const token of ["--text-display", "--text-title", "--text-body-style", "--text-label-style", "--text-meta-style", "--space-32", "--space-40", "--radius-panel"]) {
    assert.ok(tokens.includes(token), token);
  }
  assert.match(shell, /overscroll-behavior: contain/);
  assert.match(shell, /flex: 1 1 0/);
});

test("only the thread scrolls while the composer and tab bar stay fixed", () => {
  const shell = read("web/shell.css");
  const screens = read("web/screens.css");
  assert.match(shell, /\.screen-body\s*\{[^}]*flex: 1 1 0;[^}]*overflow-y: auto;/s);
  assert.match(screens, /\.composer\s*\{[^}]*flex: 0 0 auto;/s);
  assert.match(screens, /\.tabbar\s*\{[^}]*position: absolute;/s);
});
