import {
  applyVoiceSessionEvent,
  createVoiceState,
  describeVoiceError,
  parseVoiceError,
  voiceDisplayState,
} from "./voice-model.js";
import { bindPane, closePane, renderPane, updateBars } from "./voice-pane.js";
import { handleVoiceModelEvent, stopVoiceModelStream } from "./settings-voice-bind.js";

let deps = null;
let unloadBound = false;
// Bumped by every start and every end/cancel, so a slow start response can
// never revive a session the user already walked away from.
let startToken = 0;
let paintTimer = null;

function voiceState() {
  if (!deps.state.voice) deps.state.voice = createVoiceState();
  return deps.state.voice;
}

function setVoice(next) {
  deps.state.voice = next;
  return next;
}

function currentAssistant() {
  const assistants = deps.state.assistants || [];
  const direct = deps.state.data?.chat?.assistant;
  if (direct?.id) return direct;
  return (
    assistants.find((item) => item.id === "default") ||
    assistants[0] || { id: "default", name: "Hutch", resident: "orb" }
  );
}

function updateComposerVoice(voice) {
  document
    .querySelector("hutch-composer")
    ?.setVoiceState?.(voiceDisplayState(voice), Boolean(voice?.active || voice?.starting), voice?.modeKind || "hands_free");
}

function paint(focusAction) {
  const voice = voiceState();
  if (!voice.open) {
    closePane();
    return;
  }
  const assistant = currentAssistant();
  renderPane(voice, {
    assistantName: assistant.name || "Hutch",
    resident: assistant.resident || "orb",
    focusAction,
  });
}

// Partial transcripts and reply chunks arrive faster than a frame; coalesce them.
function schedulePaint() {
  if (paintTimer !== null) return;
  const run = () => {
    paintTimer = null;
    paint();
  };
  paintTimer = window.requestAnimationFrame ? window.requestAnimationFrame(run) : window.setTimeout(run, 16);
}

/** A failed control keeps the live session; only a failed start becomes the error panel. */
function presentError(error, { fatal = false } = {}) {
  const parsed = describeVoiceError(error);
  const current = voiceState();
  if (!fatal && current.active && current.sessionId) {
    setVoice({ ...current, open: true, notice: parsed.guidance });
  } else {
    setVoice({
      ...createVoiceState(),
      open: true,
      state: "error",
      sessionId: current.sessionId,
      error: { code: parsed.code, message: parsed.message },
    });
  }
  updateComposerVoice(voiceState());
  paint();
}

function subscribeVoiceRun(runId) {
  const voice = voiceState();
  if (!runId || voice.runSubscribed === runId) return;
  setVoice({ ...voice, runSubscribed: runId });
  deps.api.subscribeRun?.(runId, 0).catch(() => {});
}

export function initVoiceMode(nextDeps) {
  deps = nextDeps;
  voiceState();
  bindPane(paneHandlers);
  if (!unloadBound) {
    unloadBound = true;
    window.addEventListener("beforeunload", releaseVoiceOnUnload);
    window.addEventListener("pagehide", releaseVoiceOnUnload);
  }
}

export function bindVoiceRuntime(options) {
  initVoiceMode(options);
  const { api, showError, runView } = options;
  api
    .onVoiceEvent((payload) => (payload?.stream === "model" ? handleVoiceModelEvent(payload) : handleVoiceSessionEvent(payload)))
    .catch((error) => showError(error));
  api
    .onRunRecord((record) => {
      runView.onRecord(record);
      observeVoiceRunRecord(record);
    })
    .catch((error) => showError(error));
}

export function handleVoiceSessionEvent(payload) {
  if (!deps || payload?.stream === "model") return;
  const current = voiceState();
  const before = voiceDisplayState(current);
  const next = setVoice(applyVoiceSessionEvent(current, payload));
  const changed = before !== voiceDisplayState(next);
  if (payload?.event === "voice.level") {
    if (changed) {
      updateComposerVoice(next);
      paint();
    } else {
      updateBars(next);
    }
    return;
  }
  if (next.runId) subscribeVoiceRun(next.runId);
  updateComposerVoice(next);
  if (payload?.event === "voice.partial") schedulePaint();
  else paint();
}

export function observeVoiceRunRecord(record) {
  if (!deps || !voiceState().active) return;
  const voice = voiceState();
  if (voice.runId && record?.run_id && record.run_id !== voice.runId) return;
  const update = record?.raw?.params?.update;
  if (record?.record_kind === "unmapped" && update?.sessionUpdate === "agent_message_chunk") {
    const chunk = update.content?.text || "";
    if (!chunk) return;
    setVoice({ ...voice, assistantText: `${voice.assistantText || ""}${chunk}` });
    schedulePaint();
    return;
  }
  if (record?.type === "run.ended" && record?.payload?.content && !voice.assistantText) {
    setVoice({ ...voice, assistantText: record.payload.content });
    schedulePaint();
  }
}

function startRequest(kind) {
  const prefs = deps.state.preferences?.voice || {};
  const assistant = currentAssistant();
  const pushToTalk = kind === "dictation" || prefs.session_mode === "push_to_talk";
  const request = {
    mode: prefs.provider === "cloud" ? "cloud" : "local",
    session_mode: pushToTalk ? "push_to_talk" : "hands_free",
    barge_in: prefs.barge_in !== false,
    bot_id: assistant.id || "default",
    private: deps.state.route?.name === "private",
  };
  if (prefs.voice !== undefined && prefs.voice !== null && prefs.voice !== "") request.voice = String(prefs.voice);
  if (prefs.asr_model) request.asr_model = prefs.asr_model;
  if (prefs.tts_model) request.tts_model = prefs.tts_model;
  return request;
}

async function openSessionStream(sessionId) {
  try {
    await deps.api.voiceSubscribeSession(sessionId, 0);
    return true;
  } catch (error) {
    await deps.api.voiceStopSession?.(sessionId).catch(() => {});
    presentError(`voice_stream_closed: ${parseVoiceError(error).message}`, { fatal: true });
    return false;
  }
}

async function startSession(kind) {
  const token = ++startToken;
  const request = startRequest(kind);
  setVoice({
    ...createVoiceState(),
    open: true,
    starting: true,
    modeKind: kind,
    sessionMode: request.session_mode,
    bargeIn: request.barge_in,
  });
  updateComposerVoice(voiceState());
  paint();
  try {
    const snapshot = await deps.api.voiceStartSession(request);
    if (token !== startToken) {
      await deps.api.voiceStopSession?.(snapshot.session_id).catch(() => {});
      return;
    }
    setVoice({
      ...voiceState(),
      sessionId: snapshot.session_id,
      active: true,
      starting: false,
      state: snapshot.state || "listening",
      detail: snapshot.detail || "",
      muted: Boolean(snapshot.muted),
      sessionMode: snapshot.session_mode || request.session_mode,
      deviceIn: snapshot.device_in || null,
      deviceOut: snapshot.device_out || null,
      voice: request.voice || "",
      asrModel: request.asr_model || "",
      ttsModel: request.tts_model || "",
    });
    updateComposerVoice(voiceState());
    paint(request.session_mode === "push_to_talk" ? "ptt" : undefined);
    if (!(await openSessionStream(snapshot.session_id))) return;
    if (kind === "dictation") await holdTalk(true, "auto");
  } catch (error) {
    if (token === startToken) presentError(error, { fatal: true });
  }
}

/** Push-to-talk hold. `source` records who may release it: key, pointer, toggle or auto. */
async function holdTalk(held, source = "toggle") {
  const voice = voiceState();
  if (!voice.active || !voice.sessionId || voice.pttHeld === held) return;
  setVoice({ ...voice, pttHeld: held, holdSource: held ? source : "" });
  paint();
  try {
    await deps.api.voiceTalk(voice.sessionId, held);
  } catch (error) {
    setVoice({ ...voiceState(), pttHeld: !held, holdSource: held ? "" : source });
    presentError(error);
  }
}

export async function handleComposerTalk(mode = "dictation") {
  if (!deps) return;
  const voice = voiceState();
  if (voice.starting) return;
  if (voice.active) {
    if (mode === "hands_free" && voice.modeKind === "dictation") {
      await endVoice();
      await startSession("hands_free");
      return;
    }
    setVoice({ ...voice, open: true });
    updateComposerVoice(voiceState());
    paint();
    return;
  }
  await startSession(mode === "hands_free" ? "hands_free" : "dictation");
}

function focusComposer() {
  document.querySelector("hutch-composer")?.focusInput?.();
}

function cancelStart() {
  startToken += 1;
  setVoice(createVoiceState());
  updateComposerVoice(voiceState());
  paint();
  focusComposer();
}

async function switchToText() {
  const voice = voiceState();
  if (voice.starting) return cancelStart();
  if (voiceDisplayState(voice) === "error") {
    await endVoice();
    focusComposer();
    return;
  }
  if (voice.active && voice.sessionId) {
    if (voice.pttHeld) deps.api.voiceTalk(voice.sessionId, false).catch(() => {});
    if (!voice.muted) deps.api.voiceMute(voice.sessionId, true).catch(() => {});
  }
  setVoice({ ...voice, open: false, pttHeld: false, holdSource: "" });
  updateComposerVoice(voiceState());
  paint();
  focusComposer();
}

async function endVoice() {
  startToken += 1;
  const voice = voiceState();
  if (voice.sessionId) {
    await deps.api.voiceUnsubscribeSession?.().catch(() => {});
    await deps.api.voiceStopSession?.(voice.sessionId).catch((error) => deps.showError?.(error));
    if (voice.runSubscribed) await deps.api.unsubscribeRun?.().catch(() => {});
  }
  setVoice(createVoiceState());
  updateComposerVoice(voiceState());
  paint();
  if (deps.refreshAll) deps.refreshAll().catch(() => {});
}

async function sessionCall(call) {
  const voice = voiceState();
  if (!voice.sessionId || !voice.active) return;
  try {
    await call(voice.sessionId);
  } catch (error) {
    presentError(error);
  }
}

function pttKeyboardToggle() {
  const voice = voiceState();
  return holdTalk(!voice.pttHeld, "toggle");
}

async function handleVoiceAction(action, event) {
  const voice = voiceState();
  if (action === "mute") return sessionCall((id) => deps.api.voiceMute(id, !voice.muted));
  if (action === "interrupt") return sessionCall((id) => deps.api.voiceInterrupt(id));
  if (action === "text") return switchToText();
  if (action === "end") return endVoice();
  if (action === "settings") {
    setVoice({ ...voice, open: false });
    paint();
    deps.navigate?.("#/settings/voice");
    return;
  }
  if (action !== "ptt") return;
  if (event?.detail === 0) return pttKeyboardToggle();
  if (voice.pttHeld && voice.holdSource === "auto") await holdTalk(false);
}

const paneHandlers = {
  action: (action, event) => handleVoiceAction(action, event),
  escape: () => switchToText(),
  spaceDown: () => {
    const voice = voiceState();
    const display = voiceDisplayState(voice);
    if (!voice.active || display === "error" || display === "starting") return;
    if (voice.sessionMode === "push_to_talk" && !voice.muted) holdTalk(true, "key");
    else handleVoiceAction("mute");
  },
  spaceUp: () => {
    if (voiceState().holdSource === "key") holdTalk(false);
  },
  pointerDown: () => {
    const voice = voiceState();
    if (voice.sessionMode === "push_to_talk" && !voice.muted) holdTalk(true, "pointer");
  },
  pointerUp: () => {
    if (voiceState().holdSource === "pointer") holdTalk(false);
  },
  blur: () => {
    const source = voiceState().holdSource;
    if (source === "key" || source === "pointer") holdTalk(false);
  },
};

function routeVoiceKey(route) {
  if (!route) return "";
  if (route.name === "settings") return route.tab === "voice" ? "settings:voice" : "settings";
  if (route.name === "chat") return `chat:${route.id}`;
  if (route.name === "private") return "private";
  return route.name;
}

export async function handleVoiceRouteChange(previousRoute, nextRoute) {
  const previousKey = routeVoiceKey(previousRoute);
  const nextKey = routeVoiceKey(nextRoute);
  if (previousKey === nextKey) return;
  const voice = deps ? voiceState() : null;
  if (voice && (voice.active || voice.starting)) await endVoice();
  if (nextKey !== "settings:voice") stopVoiceModelStream();
}

export function releaseVoiceOnUnload() {
  stopVoiceModelStream();
  startToken += 1;
  const voice = deps?.state?.voice;
  if (!voice?.active) return;
  if (voice.runSubscribed) deps.api.unsubscribeRun?.().catch(() => {});
  deps.api.voiceUnsubscribeSession?.().catch(() => {});
  if (voice.sessionId) deps.api.voiceStopSession?.(voice.sessionId).catch(() => {});
}
