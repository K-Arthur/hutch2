import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import {
  createAnnouncer,
  approvalCue,
  runStartCue,
  runTerminalCue,
  MIN_POLITE_INTERVAL_MS,
} from "../src/shell/announcer.js";
import { renderAppearanceTab } from "../src/shell/views/settings-general.js";
import {
  applyAppearance,
  applyScreenReaderDetection,
} from "../src/shell/appearance.js";
import { screenReaderAllowsKey } from "../src/shell/shortcuts.js";

const ROOT = path.resolve("clients/desktop");

function readRel(rel) {
  return fs.readFileSync(path.join(ROOT, rel), "utf8");
}

function fakeClock() {
  let now = 0;
  let nextId = 1;
  const timers = new Map();
  const schedule = (callback, wait) => {
    const id = nextId++;
    timers.set(id, { callback, at: now + Math.max(0, wait) });
    return id;
  };
  const cancel = (id) => timers.delete(id);
  const advance = (ms) => {
    const target = now + ms;
    for (;;) {
      const due = [...timers.entries()]
        .filter(([, timer]) => timer.at <= target)
        .sort((left, right) => left[1].at - right[1].at)[0];
      if (!due) break;
      const [id, timer] = due;
      timers.delete(id);
      now = timer.at;
      timer.callback();
    }
    now = target;
  };
  return { now: () => now, schedule, cancel, advance };
}

function memoryAnnouncer(enabled = true) {
  const clock = fakeClock();
  const writes = [];
  const announcer = createAnnouncer({
    isEnabled: () => enabled,
    now: clock.now,
    schedule: clock.schedule,
    cancel: clock.cancel,
    write: (entry) => writes.push({ ...entry, at: clock.now() }),
  });
  return { announcer, writes, clock };
}

test("Appearance renders Screen reader with Auto resolved state and On/Off", () => {
  const off = renderAppearanceTab(
    "dark",
    { appearance: { screen_reader: "auto" } },
    { choice: "auto", enabled: false, detected: false },
  );
  assert.match(off, /Screen reader/);
  assert.match(off, /data-appearance-field="screen_reader"/);
  assert.match(off, /data-appearance-value="auto"[^>]*aria-pressed="true">Auto \(Off\)/);
  assert.match(off, /data-appearance-value="on"[^>]*>On</);
  assert.match(off, /data-appearance-value="off"[^>]*>Off</);
  assert.match(off, /data-screen-reader-resolved="off"/);
  assert.match(off, /Auto follows your computer(?:&#39;|')s screen reader when it can tell/);

  const active = renderAppearanceTab(
    "dark",
    { appearance: { screen_reader: "auto" } },
    { choice: "auto", enabled: true, detected: true },
  );
  assert.match(active, /data-appearance-value="auto"[^>]*aria-pressed="true">Auto \(Active\)/);
  assert.match(active, /data-screen-reader-resolved="on"/);

  const on = renderAppearanceTab(
    "dark",
    { appearance: { screen_reader: "on" } },
    { choice: "on", enabled: true, detected: false },
  );
  assert.match(on, /data-appearance-value="on"[^>]*aria-pressed="true">On/);
  assert.match(on, /data-screen-reader-resolved="on"/);

  const explicitOff = renderAppearanceTab(
    "dark",
    { appearance: { screen_reader: "off" } },
    { choice: "off", enabled: true, detected: true },
  );
  assert.match(explicitOff, /data-appearance-value="off"[^>]*aria-pressed="true">Off/);
  assert.match(explicitOff, /data-screen-reader-resolved="off"/);
});

test("applyAppearance resolves Screen reader and clears cues while Off", () => {
  const previousDoc = globalThis.document;
  const previousWin = globalThis.window;
  const previousStorage = globalThis.localStorage;
  const dataset = {};
  const style = {};
  globalThis.document = {
    documentElement: { dataset, style },
    getElementById: () => null,
  };
  globalThis.window = {
    matchMedia: () => ({ matches: false }),
    dispatchEvent: () => {},
    addEventListener: () => {},
  };
  globalThis.localStorage = { getItem: () => null, setItem: () => {} };
  try {
    applyAppearance({ theme: "dark", screen_reader: "auto" });
    assert.equal(dataset.screenReader, "off");
    assert.equal(dataset.screenReaderChoice, "auto");
    assert.equal(applyScreenReaderDetection(true), "on");
    assert.equal(dataset.screenReader, "on");
    assert.equal(applyScreenReaderDetection(false), "off");
    assert.equal(dataset.screenReader, "off");
    applyAppearance({ theme: "dark", screen_reader: "on" });
    assert.equal(dataset.screenReader, "on");
    assert.equal(dataset.screenReaderChoice, "on");
    applyAppearance({ theme: "dark", screen_reader: "off" });
    assert.equal(dataset.screenReader, "off");
    assert.equal(dataset.screenReaderChoice, "off");
  } finally {
    globalThis.document = previousDoc;
    globalThis.window = previousWin;
    globalThis.localStorage = previousStorage;
  }
});

test("thinking then completed keeps one polite cue and clears queued tool milestones", () => {
  const { announcer, writes, clock } = memoryAnnouncer();
  assert.equal(announcer.polite(runStartCue("Hutch"), { key: "run:1:working" }), true);
  assert.equal(writes.at(-1)?.text, "Hutch is working on your request.");
  assert.equal(writes.at(-1)?.tone, "polite");
  clock.advance(100);
  announcer.polite("Step 1 of 1 done: shell", {
    key: "run:1:tool:call-1:executed",
    coalesceKey: "run:1:tools",
  });
  assert.equal(writes.length, 1, "tool cue waits for the 800 ms polite interval");
  clock.advance(100);
  announcer.polite(runTerminalCue({ state: "completed" }), {
    key: "run:1:terminal",
    terminal: true,
  });
  assert.equal(writes.length, 1, "terminal cue respects the polite interval");
  clock.advance(MIN_POLITE_INTERVAL_MS);
  assert.deepEqual(
    writes.map((entry) => [entry.tone, entry.text]),
    [
      ["polite", "Hutch is working on your request."],
      ["polite", "Finished."],
    ],
  );
  assert.equal(
    writes.some((entry) => entry.text.includes("Step 1")),
    false,
    "queued tool text was cleared by the terminal cue",
  );
});

test("stopping is immediate polite, terminal cancelled is Stopped, errors are assertive", () => {
  const { announcer, writes, clock } = memoryAnnouncer();
  announcer.polite("Step 1 of 1 done: shell", { coalesceKey: "run:1:tools" });
  clock.advance(100);
  announcer.polite("Stopping…", { key: "run:1:stopping", immediate: true });
  assert.deepEqual(writes.at(-1) && [writes.at(-1).tone, writes.at(-1).text], [
    "polite",
    "Stopping…",
  ]);
  assert.equal(announcer.pendingCount(), 0);
  clock.advance(100);
  announcer.polite(runTerminalCue({ state: "stopped" }), {
    key: "run:1:terminal",
    terminal: true,
  });
  clock.advance(MIN_POLITE_INTERVAL_MS);
  assert.equal(writes.at(-1).text, "Stopped.");

  clock.advance(100);
  announcer.assertive("Needs your yes: Mail wants to send an email", {
    key: "approval:ap-1",
  });
  assert.deepEqual(writes.at(-1) && [writes.at(-1).tone, writes.at(-1).text], [
    "assertive",
    "Needs your yes: Mail wants to send an email",
  ]);
  assert.equal(
    announcer.polite("Step 2 of 3 done: mail", { coalesceKey: "run:1:tools" }),
    true,
  );
  announcer.assertive("Could not stop: refused", { key: "run:1:error" });
  assert.equal(writes.at(-1).tone, "assertive");
  assert.equal(writes.at(-1).text, "Could not stop: refused");
  clock.advance(MIN_POLITE_INTERVAL_MS);
  assert.equal(
    writes.some((entry) => entry.text.includes("Step 2")),
    false,
    "assertive cues clear pending polite cues",
  );
});

test("announcer dedupes text for 2 s, keys, and coalesces rapid tool bursts", () => {
  const { announcer, writes, clock } = memoryAnnouncer();
  announcer.polite("Finished.", { key: "a" });
  announcer.polite("Finished.", { key: "b" });
  assert.equal(writes.length, 1);
  clock.advance(1999);
  announcer.polite("Finished.", { key: "c" });
  assert.equal(writes.length, 1);
  clock.advance(2);
  announcer.polite("Finished.", { key: "d", immediate: true });
  assert.equal(writes.length, 2);
  assert.equal(announcer.polite("Finished.", { key: "a" }), false, "seen keys never repeat");

  clock.advance(500);
  announcer.polite("Step 1 of 3 done: one", { coalesceKey: "tools" });
  clock.advance(50);
  announcer.polite("Step 2 of 3 done: two", { coalesceKey: "tools" });
  clock.advance(50);
  announcer.polite("Step 3 of 3 done: three", { coalesceKey: "tools" });
  clock.advance(MIN_POLITE_INTERVAL_MS);
  assert.equal(writes.at(-1).text, "Step 3 of 3 done: three");
  assert.equal(writes.filter((entry) => entry.text.includes("Step ")).length, 1);
});

test("announcer stays silent and drops cues while Screen reader is Off", () => {
  const { announcer, writes } = memoryAnnouncer(false);
  assert.equal(announcer.polite("Hutch is working on your request."), false);
  assert.equal(announcer.assertive("Needs your yes: X"), false);
  assert.equal(announcer.pendingCount(), 0);
  assert.equal(writes.length, 0);
});

test("screen-reader key guard leaves plain browse keys to the screen reader", () => {
  for (const key of ["ArrowDown", "ArrowUp", " ", "Enter", "a", "Tab"]) {
    assert.equal(
      screenReaderAllowsKey({ key }, true, null),
      false,
      `plain ${JSON.stringify(key)} must pass through`,
    );
    assert.equal(
      screenReaderAllowsKey({ key }, true, { tagName: "HUTCH-APPROVAL-CARD" }),
      key === "Escape",
      "only Escape may reach an approval card",
    );
  }
  assert.equal(screenReaderAllowsKey({ key: "Enter", metaKey: true }, true, null), true);
  assert.equal(screenReaderAllowsKey({ key: "k", ctrlKey: true }, true, null), true);
  assert.equal(screenReaderAllowsKey({ key: "ArrowDown", altKey: true }, true, null), true);
  assert.equal(screenReaderAllowsKey({ key: "Escape" }, true, { id: "ap" }), true);
  assert.equal(screenReaderAllowsKey({ key: "ArrowDown" }, false, null), true);
});

test("terminal, start and approval cues use crisp, non-content-heavy text", () => {
  assert.equal(runTerminalCue({ state: "completed" }), "Finished.");
  assert.equal(
    runTerminalCue({ state: "completed", persistent: true, verified: true }),
    "Finished. Verified.",
  );
  assert.equal(
    runTerminalCue({ state: "completed", persistent: true, verified: false }),
    "Finished, not verified.",
  );
  assert.equal(runTerminalCue({ state: "stopped" }), "Stopped.");
  assert.equal(runTerminalCue({ state: "failed" }), "Run failed.");
  assert.equal(
    runTerminalCue({ state: "interrupted" }),
    "The engine stopped unexpectedly. This run was interrupted.",
  );
  assert.equal(runStartCue("Mail"), "Mail is working on your request.");
  assert.equal(
    approvalCue({ summary: "Mail wants to\n  send an email" }),
    "Needs your yes: Mail wants to send an email",
  );
  assert.match(
    approvalCue({ action: { tool: "shell" } }),
    /^Needs your yes: shell$/,
  );
});

test("shell landmarks, live regions and browse-mode markup are wired", () => {
  const shell = readRel("web/shell.html");
  assert.match(shell, /data-screen-reader="off"/);
  assert.match(shell, /Skip to main content/);
  assert.match(shell, /<aside[^>]*aria-label="Chats and navigation"/);
  assert.match(shell, /<header[^>]*aria-label="Top bar"/);
  assert.match(shell, /<main[^>]*id="shell-main"[^>]*aria-label="Main content"/);
  assert.match(
    shell,
    /<div id="sr-announcer" class="sr-only" role="status" aria-live="polite" aria-atomic="true"><\/div>/,
  );
  assert.match(
    shell,
    /<div id="sr-alert" class="sr-only" role="alert" aria-live="assertive" aria-atomic="true"><\/div>/,
  );

  const chat = readRel("web/src/shell/views/chat.js");
  assert.match(chat, /class="chat-thread" role="log"[^>]*aria-live="off"/);
  assert.match(chat, /<ol class="chat-messages" aria-label="Messages">/);
  assert.match(chat, /<li class="chat-message">/);
  const runView = readRel("web/src/shell/run-view.js");
  assert.match(runView, /<ol class="run-thread" aria-label="Run steps"/);
  assert.match(runView, /<li class="run-step">/);
  assert.match(runView, /announceRunStart/);
  assert.match(runView, /announceRunTerminal/);
  assert.match(runView, /announceRunTool/);
  const runCues = readRel("web/src/shell/run-cues.js");
  assert.match(runCues, /runStartCue/);
  assert.match(runCues, /runTerminalCue/);
  assert.match(runCues, /announcer\.assertive/);
  const layout = readRel("web/src/shell/layout.js");
  assert.match(layout, /<nav class="chat-scroll" aria-label="Chat history"/);
  assert.match(layout, /class="spend-track" role="progressbar"/);
  assert.match(layout, /aria-valuenow=/);
  const composer = readRel("web/src/components/composer.js");
  assert.match(composer, /data-composer-action="model"[^>]*aria-expanded="\$\{popoverKind === "model"\}"/);
  assert.match(composer, /data-composer-action="assistant"[^>]*aria-expanded="\$\{popoverKind === "assistant"\}"/);
  const bind = readRel("web/src/shell/chat-composer-bind.js");
  assert.match(bind, /syncComposerPopoverAria/);
  const popoverAria = readRel("web/src/shell/composer-popover-aria.js");
  assert.match(popoverAria, /button\.setAttribute\(\s*"aria-expanded"/);
});

test("no desktop shell source uses role=application", () => {
  const roots = [
    path.join(ROOT, "web/shell.html"),
    path.join(ROOT, "web/src/shell"),
    path.join(ROOT, "web/src/components"),
  ];
  const offenders = [];
  const visit = (target) => {
    const stat = fs.statSync(target);
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(target)) visit(path.join(target, entry));
      return;
    }
    if (!/\.(js|html)$/.test(target)) return;
    if (/role\s*=\s*["']application["']/.test(fs.readFileSync(target, "utf8"))) {
      offenders.push(path.relative(ROOT, target));
    }
  };
  for (const target of roots) visit(target);
  assert.deepEqual(offenders, []);
});
