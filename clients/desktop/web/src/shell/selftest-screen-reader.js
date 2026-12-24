import { runTerminalCue } from "./announcer.js";

const DELAY = 50;

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 10000, label = "screen-reader state") {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error(`Timed out waiting for ${label}.`);
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function watchLiveRegions() {
  const entries = [];
  const record = () => {
    for (const id of ["sr-announcer", "sr-alert"]) {
      const node = document.getElementById(id);
      const text = (node?.textContent || "").trim();
      if (!text) continue;
      const last = entries[entries.length - 1];
      if (last && last.id === id && last.text === text) continue;
      entries.push({ id, text, cue: node.dataset.srCue || "", at: Date.now() });
    }
  };
  const observer = new MutationObserver(record);
  for (const id of ["sr-announcer", "sr-alert"]) {
    const node = document.getElementById(id);
    if (node) observer.observe(node, { childList: true, characterData: true, subtree: true });
  }
  record();
  return { entries, stop: () => observer.disconnect() };
}

function installFakeRunApi(rv) {
  const state = { cancelError: null };
  rv.api = {
    unsubscribeRun: async () => {},
    subscribeRun: async () => {},
    runDetail: async () => ({
      run: rv.run,
      events: rv.records,
      unmapped: [],
      tool_calls: [],
    }),
    cancelRun: async () => {
      if (state.cancelError) throw state.cancelError;
    },
  };
  rv.chat = { summary: { id: "main" } };
  return state;
}

function record(runId, seq, type, payload, source = null) {
  return {
    run_id: runId,
    run_seq: seq,
    store_seq: seq,
    type,
    occurred_at: new Date().toISOString(),
    source,
    payload,
  };
}

async function startSimulatedRun(rv, id, assistantName, prompt = "Do the thing") {
  rv.assistant = { name: assistantName };
  await rv.begin({ id, state: "running", terminal: false, prompt, cost: { known: false } }, prompt);
  return id;
}

function landmarks() {
  return {
    main: document.querySelector("main#shell-main")?.getAttribute("aria-label") || "",
    header: document.querySelector("header.topbar")?.getAttribute("aria-label") || "",
    aside: document.querySelector("aside#sidebar-slot")?.getAttribute("aria-label") || "",
    navs: [...document.querySelectorAll("nav[aria-label]")].map((node) => node.getAttribute("aria-label")),
    live: {
      polite: document.getElementById("sr-announcer")?.getAttribute("aria-live") || "",
      assertive: document.getElementById("sr-alert")?.getAttribute("aria-live") || "",
      atomic: document.getElementById("sr-announcer")?.getAttribute("aria-atomic") || "",
    },
    roleApplicationCount: document.querySelectorAll("[role=application]").length,
  };
}

async function waitCue(liveWatch, predicate, timeout = 5000) {
  try {
    return await waitFor(() => liveWatch.entries.find(predicate), timeout);
  } catch {
    throw new Error(`Timed out waiting for live cue; entries=${JSON.stringify(liveWatch.entries)}`);
  }
}

async function simulateCueJourney(rv, liveWatch, steps, expected) {
  if (expected === "off") {
    await startSimulatedRun(rv, "sr-off-run", "Hutch");
    rv.onRecord(record("sr-off-run", 1, "run.started", { model: "m", provider: "p" }));
    rv.onRecord(record("sr-off-run", 2, "run.ended", {
      stop_reason: "end_turn",
      content: "Done",
      content_matches: true,
      ended_at: new Date().toISOString(),
    }));
    await wait(1200);
    const polite = document.getElementById("sr-announcer")?.textContent || "";
    const alert = document.getElementById("sr-alert")?.textContent || "";
    assert(liveWatch.entries.length === 0, `Off mode wrote live cues: ${JSON.stringify(liveWatch.entries)}`);
    assert(polite === "" && alert === "", "Off mode left live regions non-empty");
    steps.push("Off: simulated thinking/completion wrote no live-region cues");
    return { cues: [] };
  }
  const doneText = runTerminalCue({ state: "completed" });
  await startSimulatedRun(rv, "sr-run-complete", "Hutch");
  rv.onRecord(record("sr-run-complete", 1, "tool.proposed", {
    tool_call_id: "call-1",
    tool_name: "shell",
    raw_input: { command: "pwd" },
  }));
  rv.onRecord(record("sr-run-complete", 2, "tool.executed", {
    tool_call_id: "call-1",
    tool_name: "shell",
    receipt: { tool_call_id: "call-1", outcome: "ok", output: "ok" },
  }));
  rv.onRecord(record("sr-run-complete", 3, "run.ended", {
    stop_reason: "end_turn",
    content: "Finished the thing.",
    content_matches: true,
    ended_at: new Date().toISOString(),
  }));
  await waitCue(liveWatch, (entry) => entry.text === "Hutch is working on your request.");
  await waitCue(liveWatch, (entry) => entry.id === "sr-announcer" && entry.text === doneText, 5000);
  const completedCues = liveWatch.entries.map((entry) => entry.text);
  assert(
    !completedCues.some((text) => text.includes("Step ") || text.includes("done:")),
    `queued tool cues leaked before completion: ${JSON.stringify(completedCues)}`,
  );
  assert(document.querySelector("[data-run-slot] ol.run-thread"), "run steps are not a list");
  steps.push("thinking -> completion: one start cue, queued tool cue cleared, Finished. announced");
  await wait(60);

  await startSimulatedRun(rv, "sr-run-stop", "Mail");
  await waitCue(liveWatch, (entry) => entry.text === "Mail is working on your request.");
  await rv.cancel();
  rv.onRecord(record("sr-run-stop", 1, "run.ended", {
    stop_reason: "cancelled",
    content: "",
    content_matches: true,
    ended_at: new Date().toISOString(),
  }));
  await waitCue(liveWatch, (entry) => entry.text === "Stopping…");
  await waitCue(liveWatch, (entry) => entry.id === "sr-announcer" && entry.text === "Stopped.", 5000);
  steps.push("thinking -> stopped: Stopping… immediately, then Stopped.");
  await wait(60);

  await startSimulatedRun(rv, "sr-run-interrupted", "Feed");
  await waitCue(liveWatch, (entry) => entry.text === "Feed is working on your request.");
  rv.onRecord(record("sr-run-interrupted", 1, "run.ended", {
    stop_reason: "error",
    content: "",
    content_matches: true,
    ended_at: new Date().toISOString(),
  }, { ref: "supervisor:interrupted" }));
  const interrupted = "The engine stopped unexpectedly. This run was interrupted.";
  await waitCue(liveWatch, (entry) => entry.id === "sr-alert" && entry.text === interrupted);
  steps.push("thinking -> interrupted: assertive engine-stopped alert");
  await wait(60);

  const focusBefore = document.activeElement;
  await startSimulatedRun(rv, "sr-run-approval", "Brief");
  rv.onRecord(record("sr-run-approval", 1, "approval.requested", {
    approval_id: "ap-sr",
    summary: "Mail wants to send an email",
    action: { tool: "mail" },
    target: { value: "Dana" },
  }));
  await waitCue(liveWatch, (entry) => entry.id === "sr-alert" && entry.text.startsWith("Needs your yes:"));
  assert(document.activeElement === focusBefore, "approval announcement moved focus");
  steps.push("approval arrival: assertive Needs your yes, focus unchanged");
  await wait(60);

  const cancelFailure = { cancelError: new Error("refused") };
  Object.assign(rv.api, {
    cancelRun: async () => {
      throw cancelFailure.cancelError;
    },
  });
  await startSimulatedRun(rv, "sr-run-cancel-error", "Ops");
  await waitCue(liveWatch, (entry) => entry.text === "Ops is working on your request.");
  await rv.cancel();
  await waitCue(liveWatch, (entry) => entry.id === "sr-alert" && entry.text.includes("Could not stop"));
  steps.push("cancel failure: assertive Could not stop alert");
  await wait(60);
  return { cues: liveWatch.entries.map((entry) => ({ id: entry.id, text: entry.text, cue: entry.cue })) };
}

async function routePass(liveWatch, steps, expected) {
  const routes = [
    ["#/files", "[data-file-results]", "Files"],
    ["#/feed", "[data-feed-view], [data-feed-first-run]", "Feed"],
    ["#/settings/appearance", '[data-appearance-field="screen_reader"]', "Settings"],
  ];
  const seen = {};
  for (const [hash, selector, title] of routes) {
    window.location.hash = hash;
    try {
      await waitFor(() => selector.split(",").some((part) => document.querySelector(part.trim())), 10000, `route ${hash}`);
      await waitFor(() => document.querySelector("#shell-main h1"), 8000, `route heading ${hash}`);
    } catch {
      throw new Error(`Timed out waiting for route ${hash}; live=${JSON.stringify(liveWatch.entries)}`);
    }
    if (expected === "on") await wait(1200);
    else await wait(100);
    const heading = document.querySelector("#shell-main h1")?.textContent?.trim() || "";
    const cue = document.getElementById("sr-announcer")?.textContent?.trim() || "";
    assert(heading.length > 0, `${title} has no h1`);
    if (expected === "on") assert(cue.includes(title), `${title} route title cue was "${cue}"`);
    assert(document.querySelectorAll("[role=application]").length === 0, "role=application appeared");
    const marks = landmarks();
    assert(marks.main && marks.header && marks.aside, "landmark names missing");
    if (hash === "#/settings/appearance") {
      const resolved = document.querySelector("[data-screen-reader-resolved]")?.dataset ?? {};
      const buttons = [...document.querySelectorAll('[data-appearance-field="screen_reader"]')].map(
        (button) => ({ value: button.dataset.appearanceValue, text: button.textContent.trim(), pressed: button.getAttribute("aria-pressed") }),
      );
      seen.settings = { resolved: resolved.screenReaderResolved || "", buttons };
    }
    seen[title] = { heading, cue, marks };
    steps.push(`${title}: h1 and route cue present, landmarks named`);
  }
  return seen;
}

export async function screenReaderTest(api, ctx, mode, steps) {
  const data = await api.selftestData();
  const expected = data.screen_reader === "off" ? "off" : "on";
  try {
    await waitFor(() => document.documentElement.dataset.screenReader === expected, 15000);
  } catch (error) {
    throw new Error(
      `${error.message} expected=${expected} dataset=${JSON.stringify(document.documentElement.dataset)} ` +
      `state=${JSON.stringify(window.hutch?.state?.screenReader)} data=${JSON.stringify(data)}`,
    );
  }
  const rv = window.hutch.runView;
  installFakeRunApi(rv);
  const liveWatch = watchLiveRegions();
  try {
    await waitFor(() => document.querySelector(".chat-view[data-chat-id]"), 10000, "chat view");
    const marks = landmarks();
    assert(marks.live.polite === "polite" && marks.live.assertive === "assertive", "live regions not wired");
    assert(marks.live.atomic === "true", "live regions are not atomic");
    assert(marks.roleApplicationCount === 0, "role=application is present");
    assert(document.querySelector('.chat-thread[role="log"][aria-live="off"]'), "chat transcript log missing");
    assert(document.querySelector("hutch-composer")?.shadowRoot?.querySelector("textarea")?.getAttribute("aria-label")?.startsWith("Message "), "composer label missing");
    let keyboardGuarded = null;
    let popover = null;
    if (expected === "on") {
      const key = new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true });
      document.body.dispatchEvent(key);
      keyboardGuarded = key.defaultPrevented === false;
      assert(keyboardGuarded, "plain ArrowUp was captured in screen-reader mode");
      const composer = document.querySelector("hutch-composer");
      composer?.removeAttribute("disabled");
      composer?.shadowRoot?.querySelectorAll("button[disabled]").forEach((button) => button.removeAttribute("disabled"));
      const assistantButton = composer?.shadowRoot?.querySelector('[data-composer-action="assistant"]');
      assistantButton?.click();
      await waitFor(() => document.querySelector('[data-composer-popover="assistant"]'), 5000, "assistant popover open");
      const opened = assistantButton?.getAttribute("aria-expanded") === "true";
      const event = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
      document.getElementById("shell-main").dispatchEvent(event);
      await waitFor(() => !document.querySelector('[data-composer-popover="assistant"]'), 3000, "assistant popover close");
      const closed = assistantButton?.getAttribute("aria-expanded") === "false";
      popover = { opened, closed };
      assert(opened && closed, "composer aria-expanded did not sync");
      steps.push("browse mode: plain keys pass through, composer aria-expanded syncs");
    }
    const cueResult = await simulateCueJourney(rv, liveWatch, steps, expected);
    const routes = await routePass(liveWatch, steps, expected);
    return {
      expected,
      resolved: document.documentElement.dataset.screenReader || "",
      choice: document.documentElement.dataset.screenReaderChoice || "",
      detectionSource: window.hutch.state?.screenReader?.source || "",
      landmarks: marks,
      keyboardGuarded,
      popover,
      cues: cueResult.cues,
      routes,
      steps,
    };
  } finally {
    liveWatch.stop();
  }
}
