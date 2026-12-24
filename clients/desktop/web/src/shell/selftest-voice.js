// Live Desktop Voice Mode selftest: real daemon, real webview DOM, SSE panel.
// Used with `--selftest voice` (synthetic host) and `--selftest voice-error`
// (no installed model or a host that cannot open a microphone).

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 20000, interval = 50) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = await check();
    if (value) return value;
    await wait(interval);
  }
  throw new Error("Timed out waiting for the voice surface.");
}

function textOf(node) {
  return (node?.textContent || "").replace(/\s+/g, " ").trim();
}

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await wait(120);
}

function shell() {
  return document.querySelector("[data-voice-dialog] [data-voice-shell]");
}

function shellState() {
  return shell()?.getAttribute("data-voice-state") || "";
}

async function waitShellState(states, timeout = 20000) {
  const wanted = Array.isArray(states) ? states : [states];
  return waitFor(() => {
    const node = shell();
    const state = node?.getAttribute("data-voice-state");
    return wanted.includes(state) ? node : null;
  }, timeout);
}

function composerTalkButton() {
  return document.querySelector("hutch-composer")?.shadowRoot?.querySelector('[data-composer-action="talk"]');
}

// Shift-click on the composer mic is the real gesture for hands-free Voice Mode.
function clickHandsFree(button) {
  button.dispatchEvent(
    new MouseEvent("click", { bubbles: true, composed: true, cancelable: true, shiftKey: true }),
  );
}

async function selectDevices() {
  await goto("#/settings/voice");
  const node = await waitFor(() => {
    const root = document.querySelector("[data-voice-settings]");
    if (!root || root.dataset.voiceAvailable !== "true") return null;
    const input = root.querySelector('[data-voice-device="input"]');
    const output = root.querySelector('[data-voice-device="output"]');
    if (!input || !output || input.options.length < 2 || output.options.length < 2) return null;
    return { root, input, output };
  });
  assert(
    [...node.input.options].some((option) => option.value === "synthetic-mic"),
    "Settings > Voice did not list the synthetic microphone",
  );
  assert(
    [...node.output.options].some((option) => option.value === "synthetic-speaker"),
    "Settings > Voice did not list the synthetic speaker",
  );
  assert(node.root.querySelector('[data-voice-pref-value="cloud"]')?.disabled, "Cloud must stay disabled");
  assert(textOf(node.root).includes("Allow microphone"), "First-run microphone guidance is missing");
  node.input.value = "synthetic-mic";
  node.output.value = "synthetic-speaker";
  node.input.dispatchEvent(new Event("change", { bubbles: true }));
  await waitFor(() => textOf(document.querySelector("[data-voice-notice]")).includes("Saved audio devices"));
  await waitFor(() => document.querySelector('[data-voice-device="input"]')?.value === "synthetic-mic");
}

async function liveSessionTest(api, ctx, steps) {
  await selectDevices();
  steps.push("Settings > Voice listed and saved the selected audio devices");

  await goto("#/chat/main");
  const talk = await waitFor(() => composerTalkButton());
  clickHandsFree(talk);
  await waitShellState(["starting", "listening"]);
  const listening = await waitShellState("listening");
  assert(textOf(listening).includes("ON THIS COMPUTER"), "Live panel is missing its local tag");
  assert(!listening.querySelector('[data-voice-action="interrupt"]'), "Interrupt must not be offered while listening");
  assert(document.querySelector("[data-voice-dialog]")?.open, "Voice pane did not open");
  assert(!document.querySelector("dialog[data-voice-dialog]:modal"), "Voice pane must not be modal");
  assert(document.getElementById("sidebar-slot")?.offsetParent !== null, "Sidebar must stay visible under Voice Mode");
  const sessionId = ctx.state.voice?.sessionId;
  assert(sessionId, "Starting voice mode did not record a session id");
  const snapshot = await api.voiceSnapshot(sessionId);
  assert(snapshot.device_in === "synthetic-mic", `unexpected input device ${snapshot.device_in}`);
  assert(snapshot.device_out === "synthetic-speaker", `unexpected output device ${snapshot.device_out}`);
  steps.push(`Live panel opened on daemon session ${sessionId} using the selected devices`);

  shell().querySelector('[data-voice-action="mute"]').click();
  const muted = await waitShellState("muted");
  assert(textOf(muted).includes("Unmute"), "Muted panel did not offer Unmute");
  assert((await api.voiceSnapshot(sessionId)).muted === true, "daemon did not record mute");
  steps.push("Mute round-tripped over daemon state and SSE into the live panel");

  muted.querySelector('[data-voice-action="mute"]').click();
  await waitShellState("listening");
  assert((await api.voiceSnapshot(sessionId)).muted === false, "daemon did not record unmute");

  await waitShellState(["thinking", "speaking"], 20000);
  const speaking = await waitShellState("speaking", 12000);
  assert(textOf(speaking).includes("HUTCH · SPEAKING"), "Speaking caption is missing");
  shell().querySelector('[data-voice-action="interrupt"]').click();
  await waitFor(async () => {
    const snap = await api.voiceSnapshot(sessionId);
    return snap.state === "interrupted" || snap.state === "listening";
  }, 8000, 25);
  await waitShellState(["interrupted", "listening"], 8000);
  steps.push("Synthetic utterance reached Thinking/Speaking and Interrupt cancelled it");

  shell().querySelector('[data-voice-action="end"]').click();
  await waitFor(() => !shell()?.closest("dialog")?.open, 8000);
  const status = await waitFor(async () => {
    const view = await api.voiceStatus();
    return view?.active_session === null ? view : null;
  }, 8000);
  assert(status.engine_running === false, "voice host stayed running after End voice");
  steps.push("End voice closed the panel and released the daemon session and host");
  await dictationTest(api, ctx, steps);
  return { session_id: sessionId, devices: [snapshot.device_in, snapshot.device_out] };
}

// A plain click on the composer mic is quick dictation: push-to-talk that starts held
// and is finished from the pane (the composer sits behind it), never from a hidden control.
async function dictationTest(api, ctx, steps) {
  composerTalkButton().click();
  const pane = await waitShellState("listening");
  const release = await waitFor(() => pane.querySelector('[data-voice-action="ptt"]'));
  assert(textOf(release).includes("Release to send"), "Dictation should start with the mic held");
  assert(!pane.querySelector('[data-voice-action="mute"]'), "Push-to-talk replaces Mute with the hold control");
  const sessionId = ctx.state.voice?.sessionId;
  assert(sessionId, "Dictation did not record a session id");
  release.click();
  await waitFor(() => textOf(shell()?.querySelector('[data-voice-action="ptt"]')).includes("Hold to talk"), 8000);
  assert(!shell().querySelector("[data-voice-error]"), "Releasing push-to-talk surfaced an error");
  shell().querySelector('[data-voice-action="end"]').click();
  await waitFor(async () => (await api.voiceStatus())?.active_session === null, 8000);
  steps.push("Quick dictation held the mic, Release to send round-tripped, End voice released it");
}

async function errorTest(api, ctx, steps) {
  await goto("#/settings/voice");
  let deviceError = "";
  try {
    const node = await waitFor(() => document.querySelector("[data-voice-device-error]"), 2500);
    deviceError = textOf(node);
  } catch {
    deviceError = "";
  }
  if (deviceError) {
    assert(
      deviceError.includes("No microphone or speaker"),
      `device error lacked recovery guidance: ${deviceError}`,
    );
    steps.push("Settings > Voice rendered a graceful no-microphone recovery state");
  } else {
    await waitFor(() => document.querySelector('[data-voice-device="input"]'));
    steps.push("Settings > Voice loaded devices before the start error test");
  }

  await goto("#/chat/main");
  const talk = await waitFor(() => composerTalkButton());
  talk.click();
  const error = await waitFor(() => document.querySelector("[data-voice-dialog] [data-voice-error]"));
  const code = error.getAttribute("data-voice-error") || "";
  const text = textOf(error);
  assert(
    code === "voice_model_missing" || code === "voice_device_unavailable",
    `unexpected voice error code ${code}`,
  );
  if (code === "voice_model_missing") {
    assert(text.includes("Settings > Voice"), `missing model guidance: ${text}`);
  } else {
    assert(text.includes("No microphone or speaker"), `missing device guidance: ${text}`);
  }
  assert(shell().querySelector('[data-voice-action="settings"]'), "error panel needs voice settings recovery");
  assert(!shell().querySelector('[data-voice-action="interrupt"]'), "error panel must not offer Interrupt");
  steps.push(`Voice start failed gracefully with ${code} guidance and recovery actions`);
  shell().querySelector('[data-voice-action="text"]').click();
  await waitFor(() => !document.querySelector("[data-voice-dialog]")?.open, 4000);
  steps.push("Type instead dismissed the error panel");
  return { code, device_error: deviceError || null };
}

export async function voiceTest(api, ctx, steps) {
  return liveSessionTest(api, ctx, steps);
}

export async function voiceErrorTest(api, ctx, steps) {
  return errorTest(api, ctx, steps);
}
