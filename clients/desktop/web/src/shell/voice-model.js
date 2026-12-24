// Pure desktop voice state and helpers. No DOM access here so node tests can
// exercise the SSE reducer and caption logic directly.

export const VOICE_BAR_COUNT = 32;

const BAR_PATTERN = [
  0.18, 0.32, 0.48, 0.7, 0.92, 0.74, 0.52, 0.4, 0.56, 0.84, 0.96, 0.72, 0.44, 0.3, 0.42, 0.66,
  0.88, 0.78, 0.54, 0.38, 0.46, 0.68, 0.82, 0.6, 0.42, 0.3, 0.38, 0.55, 0.72, 0.58, 0.4, 0.26,
];

const ERROR_GUIDANCE = {
  voice_model_missing:
    "Local voice models are not installed yet. Install them in Settings > Voice, then start Voice Mode again.",
  voice_engine_missing:
    "The hutch-voice host binary was not found. Build hutch-voice or check the install.",
  voice_device_unavailable:
    "No microphone or speaker is available on this computer. Check audio devices in Settings > Voice.",
  voice_device_disconnected:
    "The audio device disconnected or changed. Reconnect it and start Voice Mode again.",
  provider_auth_missing:
    "No usable API key is configured for the selected model. Add one in Settings > Connections.",
  voice_cloud_not_available:
    "Cloud real-time voice is not available in this build. Local voice keeps speech on this computer.",
  voice_host_disconnected:
    "The voice host stopped unexpectedly. End voice and start again.",
  voice_start_timeout: "Voice took too long to start. Check your audio devices and try again.",
  voice_session_active: "Another voice session is already active. End it before starting a new one.",
  channel_unavailable: "The Hutch daemon is not connected. Retry the connection and try again.",
  voice_cancel_timeout: "Hutch could not stop the previous reply in time. End voice and start again.",
  voice_stream_closed: "The live voice connection closed. End voice and start again.",
};

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

export function createVoiceState() {
  return {
    active: false,
    open: false,
    sessionId: null,
    state: "idle",
    detail: "",
    sessionMode: "hands_free",
    modeKind: "hands_free",
    muted: false,
    pttHeld: false,
    holdSource: "",
    bargeIn: true,
    partial: "",
    userFinal: "",
    assistantText: "",
    level: 0,
    levels: Array.from({ length: VOICE_BAR_COUNT }, () => 0.12),
    error: null,
    runId: null,
    runSubscribed: null,
    notice: "",
    starting: false,
    deviceIn: null,
    deviceOut: null,
    voice: "",
    asrModel: "",
    ttsModel: "",
  };
}

export function parseVoiceError(error) {
  if (!error) return { code: "voice_error", message: "Voice is unavailable." };
  if (typeof error === "object" && !(error instanceof Error) && error.message) {
    return { code: error.code || "voice_error", message: String(error.message) };
  }
  const raw = error instanceof Error ? error.message : String(error);
  const match = raw.match(/^([a-z][a-z0-9_]*):\s*(.*)$/s);
  if (match) return { code: match[1], message: match[2] };
  return { code: "voice_error", message: raw };
}

export function describeVoiceError(error) {
  const parsed = parseVoiceError(error);
  return {
    ...parsed,
    guidance: ERROR_GUIDANCE[parsed.code] || parsed.message,
  };
}

export function voiceDisplayState(voice) {
  if (voice?.error && voice?.state === "error") return "error";
  if (voice?.starting && !voice?.active) return "starting";
  switch (voice?.state) {
    case "listening":
      return voice.muted ? "muted" : "listening";
    case "thinking":
    case "speaking":
    case "interrupted":
    case "error":
      return voice.state;
    default:
      return "idle";
  }
}

const STATE_WORDS = {
  starting: "Starting",
  listening: "Listening",
  thinking: "Thinking",
  speaking: "Speaking",
  muted: "Muted",
  interrupted: "Interrupted",
  error: "Voice unavailable",
};

export function voiceStateWord(display) {
  return STATE_WORDS[display] || "Voice off";
}

/** One short sentence under the state badge. Mute never hides what Hutch is doing. */
export function voiceHint(voice) {
  const display = voiceDisplayState(voice);
  const ptt = voice?.sessionMode === "push_to_talk";
  const micMuted = Boolean(voice?.muted);
  if (display === "starting") return "Loading local models… the first start can take a few seconds.";
  if (display === "muted") {
    return ptt
      ? "Microphone muted. Press Space or Unmute to talk again."
      : "Press Space or Unmute to resume.";
  }
  if (display === "listening") {
    if (!ptt) return "Speak naturally — pause to send.";
    return voice.pttHeld
      ? "Listening… release to send."
      : "Hold Space or the button to talk. Release to send.";
  }
  if (display === "thinking") return micMuted ? "Microphone muted — Hutch is working." : "Working on your request…";
  if (display === "speaking") {
    if (micMuted) return "Microphone muted — Hutch is still speaking. Unmute to talk back.";
    return voice.bargeIn === false ? "Press Interrupt to stop Hutch." : "Speak or press Interrupt to barge in.";
  }
  if (display === "interrupted") return "Interrupted — listening again.";
  return "";
}

const CONTROL = {
  mute: { action: "mute", label: "Mute", icon: "micOff" },
  unmute: { action: "mute", label: "Unmute", icon: "mic", tone: "primary" },
  ptt: { action: "ptt", label: "Hold to talk", icon: "mic", tone: "primary" },
  interrupt: { action: "interrupt", label: "Interrupt", icon: "pause" },
  text: { action: "text", label: "Switch to text", tone: "ghost" },
  end: { action: "end", label: "End voice", tone: "danger" },
  settings: { action: "settings", label: "Voice settings", icon: "settings" },
  typeInstead: { action: "text", label: "Type instead", tone: "ghost" },
};

/** Only controls that can do something right now. Interrupt exists only while Hutch is working or talking. */
export function voiceControls(voice) {
  const display = voiceDisplayState(voice);
  if (display === "error") return [CONTROL.settings, CONTROL.typeInstead];
  if (display === "starting") return [CONTROL.text, CONTROL.end];
  const busy = voice?.state === "thinking" || voice?.state === "speaking";
  const primary = voice?.muted
    ? CONTROL.unmute
    : voice?.sessionMode === "push_to_talk"
      ? { ...CONTROL.ptt, label: voice.pttHeld ? "Release to send" : CONTROL.ptt.label }
      : CONTROL.mute;
  const interrupt = busy
    ? { ...CONTROL.interrupt, tone: voice.state === "speaking" && !voice.muted ? "primary" : "" }
    : null;
  return [primary, interrupt, CONTROL.text, CONTROL.end].filter(Boolean);
}

export function voiceKeyHints(voice) {
  const display = voiceDisplayState(voice);
  if (display === "error") return [["Esc", "close"]];
  if (display === "starting") return [["Esc", "switch to text"]];
  let space = voice?.muted ? "resume" : "mute";
  if (!voice?.muted && voice?.sessionMode === "push_to_talk") space = "hold to talk";
  return [["Space", space], ["Esc", "switch to text"]];
}

export function voiceMeterLevel(rms) {
  const value = Number(rms);
  if (!Number.isFinite(value) || value <= 0) return 0;
  return clamp(Math.sqrt(value) * 2.4, 0, 1);
}

export function pushVoiceLevel(levels, level, display = "listening") {
  const next = Array.isArray(levels) && levels.length === VOICE_BAR_COUNT
    ? levels.slice()
    : Array.from({ length: VOICE_BAR_COUNT }, () => 0.12);
  const active = display === "listening" || display === "speaking" || display === "thinking";
  for (let index = 0; index < VOICE_BAR_COUNT; index += 1) {
    const target = active
      ? clamp(0.08 + level * BAR_PATTERN[index], 0.08, 1)
      : 0.1;
    next[index] = Number((next[index] * 0.35 + target * 0.65).toFixed(3));
  }
  return next;
}

function applyEnvelope(target, data) {
  if (!data || typeof data !== "object") return;
  if (typeof data.state === "string") target.state = data.state;
  if (typeof data.detail === "string") target.detail = data.detail;
  if (typeof data.muted === "boolean") target.muted = data.muted;
  if (typeof data.session_mode === "string") target.sessionMode = data.session_mode;
  if (Object.prototype.hasOwnProperty.call(data, "partial")) {
    target.partial = typeof data.partial === "string" ? data.partial : "";
  }
  if (typeof data.run_id === "string" && data.run_id) target.runId = data.run_id;
  if (data.error && typeof data.error === "object") target.error = data.error;
}

export function applyVoiceSessionEvent(voice, payload) {
  const event = payload?.event || "";
  const data = payload?.data || {};
  const next = { ...voice, levels: voice.levels.slice() };
  if (event === "voice.state") {
    applyEnvelope(next, data);
    if (data.state !== "error" && !data.error) next.error = null;
    if (data.state === "idle") next.active = false;
    else if (typeof data.state === "string") next.active = true;
    if (data.state === "listening" && data.detail === "listening") next.starting = false;
    if (data.state === "listening") next.notice = "";
  } else if (event === "voice.partial") {
    applyEnvelope(next, data);
    next.partial = typeof data.partial === "string" ? data.partial : next.partial;
    next.error = null;
  } else if (event === "voice.final") {
    applyEnvelope(next, data);
    next.userFinal = typeof data.text === "string" ? data.text : next.userFinal;
    next.partial = "";
    next.assistantText = "";
    next.error = null;
  } else if (event === "voice.level") {
    applyEnvelope(next, data);
    const level = voiceMeterLevel(data.rms);
    next.level = level;
    next.levels = pushVoiceLevel(next.levels, level, voiceDisplayState(next));
  } else if (event === "voice.error") {
    applyEnvelope(next, data);
    next.error = data.error && typeof data.error === "object"
      ? data.error
      : { code: "voice_error", message: "Voice failed." };
    next.state = "error";
  } else if (event === "voice.transport") {
    next.notice = data.message || "The voice stream closed.";
  }
  return next;
}

export function voiceCaptionModel(voice) {
  const display = voiceDisplayState(voice);
  const partial = String(voice.partial || "").trim();
  const userFinal = String(voice.userFinal || "").trim();
  const assistant = String(voice.assistantText || "").trim();
  const quiet = assistant ? { label: "HUTCH", text: assistant, tone: "quiet" } : null;
  if (display === "error" || display === "starting") {
    return { display, user: null, assistant: null };
  }
  if (display === "muted") {
    return {
      display,
      user: { label: "YOU · PAUSED", text: partial || userFinal || "Microphone muted.", tone: "muted" },
      assistant: quiet,
    };
  }
  if (display === "thinking") {
    return {
      display,
      user: { label: "YOU", text: userFinal || partial, tone: "muted" },
      assistant: { label: "HUTCH · THINKING", text: "Thinking…", tone: "thinking" },
    };
  }
  if (display === "speaking") {
    return {
      display,
      user: { label: "YOU", text: userFinal || partial, tone: "muted" },
      assistant: { label: "HUTCH · SPEAKING", text: assistant || "Speaking…", tone: "speaking" },
    };
  }
  if (display === "interrupted") {
    return {
      display,
      user: { label: "YOU", text: userFinal || partial, tone: "muted" },
      assistant: { label: "HUTCH", text: "Interrupted — listening again.", tone: "warning" },
    };
  }
  return {
    display,
    user: partial ? { label: "YOU · LISTENING", text: `${partial}…`, tone: "active" } : null,
    assistant: quiet,
  };
}
