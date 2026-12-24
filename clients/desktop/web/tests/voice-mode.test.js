import test from "node:test";
import assert from "node:assert/strict";

import {
  VOICE_BAR_COUNT,
  applyVoiceSessionEvent,
  createVoiceState,
  describeVoiceError,
  parseVoiceError,
  pushVoiceLevel,
  voiceCaptionModel,
  voiceControls,
  voiceDisplayState,
  voiceHint,
  voiceKeyHints,
  voiceMeterLevel,
  voiceStateWord,
} from "../src/shell/voice-model.js";
import { renderVoicePanel, renderVoiceRegions } from "../src/shell/voice-panel.js";
import { renderVoiceTab } from "../src/shell/views/settings-voice.js";

function event(voice, name, data) {
  return applyVoiceSessionEvent(voice, { stream: "session", event: name, data });
}

test("voice reducer tracks listening, partial, final, thinking, speaking, muted and error", () => {
  let voice = createVoiceState();
  voice = { ...voice, active: true, open: true, sessionId: "voice-1" };
  voice = event(voice, "voice.state", {
    state: "listening",
    detail: "listening",
    muted: false,
    session_mode: "hands_free",
    partial: null,
    run_id: null,
    error: null,
  });
  assert.equal(voiceDisplayState(voice), "listening");
  assert.equal(voiceStateWord(voiceDisplayState(voice)), "Listening");

  voice = event(voice, "voice.partial", { state: "listening", partial: "move my three" });
  assert.equal(voice.partial, "move my three");
  assert.equal(voiceCaptionModel(voice).user.label, "YOU · LISTENING");
  assert.ok(voiceCaptionModel(voice).user.text.includes("move my three"));

  voice = event(voice, "voice.final", { state: "thinking", text: "Move my three o'clock." });
  assert.equal(voiceDisplayState(voice), "thinking");
  assert.equal(voice.partial, "");
  assert.equal(voice.userFinal, "Move my three o'clock.");
  assert.equal(voiceCaptionModel(voice).assistant.label, "HUTCH · THINKING");

  voice = event(voice, "voice.state", { state: "speaking", partial: null, muted: false });
  voice = { ...voice, assistantText: "Tomorrow at 9:00 is free." };
  assert.equal(voiceDisplayState(voice), "speaking");
  assert.equal(voiceCaptionModel(voice).assistant.tone, "speaking");

  // Muting while Hutch is talking must not hide the reply or relabel the session.
  voice = event(voice, "voice.state", { state: "speaking", muted: true, partial: null });
  assert.equal(voiceDisplayState(voice), "speaking");
  assert.equal(voiceCaptionModel(voice).assistant.tone, "speaking");
  assert.equal(voiceCaptionModel(voice).assistant.text, "Tomorrow at 9:00 is free.");

  voice = event(voice, "voice.state", { state: "listening", muted: true, partial: null });
  assert.equal(voiceDisplayState(voice), "muted");
  assert.equal(voiceCaptionModel(voice).user.tone, "muted");

  voice = event(voice, "voice.error", {
    state: "error",
    error: { code: "voice_model_missing", message: "no installed asr voice model" },
  });
  assert.equal(voiceDisplayState(voice), "error");
  assert.ok(describeVoiceError(voice.error).guidance.includes("Settings > Voice"));
});

test("level meter normalizes rms, stays clamped and keeps a fixed bar count", () => {
  assert.equal(voiceMeterLevel(0), 0);
  assert.ok(voiceMeterLevel(0.25) > 0.5);
  assert.equal(voiceMeterLevel(100), 1);
  let levels = Array.from({ length: VOICE_BAR_COUNT }, () => 0.12);
  levels = pushVoiceLevel(levels, 0.9, "speaking");
  assert.equal(levels.length, VOICE_BAR_COUNT);
  assert.ok(levels.every((value) => value >= 0 && value <= 1));
  assert.ok(Math.max(...levels) > 0.4);
  const muted = pushVoiceLevel(levels, 1, "muted");
  assert.ok(Math.max(...muted) < 0.5);
});

test("parseVoiceError preserves daemon codes from channel messages", () => {
  assert.deepEqual(parseVoiceError("voice_device_unavailable: no microphone"), {
    code: "voice_device_unavailable",
    message: "no microphone",
  });
  assert.equal(parseVoiceError(new Error("plain failure")).code, "voice_error");
});

test("voice panel renders live state, captions, meter and instant controls", () => {
  let voice = createVoiceState();
  voice = { ...voice, active: true, open: true, state: "speaking", finalText: "Move my three", userFinal: "Move my three", assistantText: "Tomorrow at 9:00 is free." };
  const html = renderVoicePanel(voice, { assistantName: "Hutch", resident: "orb" });
  assert.match(html, /data-voice-state="speaking"/);
  assert.match(html, /HUTCH · SPEAKING/);
  assert.match(html, /Tomorrow at 9:00 is free\./);
  assert.equal((html.match(/data-voice-bar=/g) || []).length, VOICE_BAR_COUNT);
  assert.match(html, /data-voice-action="mute"/);
  assert.match(html, /data-voice-action="interrupt"/);
  assert.match(html, /data-voice-action="text"/);
  assert.match(html, /data-voice-action="end"/);
  assert.match(html, /Voice never approves/);

  const mutedWhileSpeaking = renderVoicePanel(
    { ...voice, muted: true },
    { assistantName: "Hutch", resident: "orb" },
  );
  assert.match(mutedWhileSpeaking, /data-voice-state="speaking"/);
  assert.match(mutedWhileSpeaking, /data-voice-mic-chip/);
  assert.match(mutedWhileSpeaking, /Tomorrow at 9:00 is free\./);
  assert.match(mutedWhileSpeaking, /data-voice-action="interrupt"/);
  assert.match(mutedWhileSpeaking, /Unmute/);

  const mutedListening = renderVoicePanel(
    { ...voice, state: "listening", muted: true },
    { assistantName: "Hutch", resident: "orb" },
  );
  assert.match(mutedListening, /data-voice-state="muted"/);
  assert.match(mutedListening, /Press Space or Unmute/);
  assert.doesNotMatch(mutedListening, /data-voice-action="interrupt"/);
});

test("controls only offer what can act: Interrupt exists only while Hutch thinks or speaks", () => {
  const base = { ...createVoiceState(), active: true, open: true, sessionId: "voice-1" };
  const actions = (voice) => voiceControls(voice).map((control) => control.action);
  assert.deepEqual(actions({ ...base, state: "listening" }), ["mute", "text", "end"]);
  assert.deepEqual(actions({ ...base, state: "listening", muted: true }), ["mute", "text", "end"]);
  assert.deepEqual(actions({ ...base, state: "thinking" }), ["mute", "interrupt", "text", "end"]);
  assert.deepEqual(actions({ ...base, state: "speaking" }), ["mute", "interrupt", "text", "end"]);
  assert.equal(voiceControls({ ...base, state: "listening", muted: true })[0].label, "Unmute");
  const tone = (voice) => voiceControls(voice).find((control) => control.action === "interrupt")?.tone;
  assert.equal(tone({ ...base, state: "speaking" }), "primary");
  assert.equal(tone({ ...base, state: "speaking", muted: true }), "", "Unmute is the one primary action while muted");
  assert.equal(tone({ ...base, state: "thinking" }), "");
  assert.deepEqual(actions({ ...base, state: "error", error: { code: "x", message: "y" } }), ["settings", "text"]);
  assert.deepEqual(actions({ ...createVoiceState(), open: true, starting: true }), ["text", "end"]);
});

test("push-to-talk sessions show a hold control, honest hints and a hold key hint", () => {
  const base = { ...createVoiceState(), active: true, open: true, state: "listening", sessionMode: "push_to_talk" };
  assert.equal(voiceControls(base)[0].action, "ptt");
  assert.equal(voiceControls(base)[0].label, "Hold to talk");
  assert.equal(voiceControls({ ...base, pttHeld: true })[0].label, "Release to send");
  assert.match(voiceHint(base), /Hold Space/);
  assert.match(voiceHint({ ...base, pttHeld: true }), /release to send/i);
  assert.deepEqual(voiceKeyHints(base)[0], ["Space", "hold to talk"]);
  assert.deepEqual(voiceKeyHints({ ...base, sessionMode: "hands_free" })[0], ["Space", "mute"]);
  const html = renderVoicePanel(base, { assistantName: "Hutch", resident: "orb" });
  assert.match(html, /data-voice-action="ptt"/);
  assert.match(html, /aria-pressed="false"/);
});

test("starting is its own visible state, not a fake live session", () => {
  const starting = { ...createVoiceState(), open: true, starting: true };
  assert.equal(voiceDisplayState(starting), "starting");
  const html = renderVoicePanel(starting, { assistantName: "Hutch", resident: "orb" });
  assert.match(html, /data-voice-state="starting"/);
  assert.match(html, /Loading local models/);
  assert.doesNotMatch(html, /data-voice-action="mute"/);
  assert.doesNotMatch(html, /data-voice-action="interrupt"/);
  assert.doesNotMatch(html, /data-voice-device/);
});

test("panel regions render independently so a partial caption never rebuilds the controls", () => {
  const base = { ...createVoiceState(), active: true, open: true, state: "listening", sessionId: "voice-1" };
  const first = renderVoiceRegions({ ...base, partial: "move" }, {});
  const second = renderVoiceRegions({ ...base, partial: "move my three" }, {});
  assert.notEqual(first.captions, second.captions);
  assert.equal(first.controls, second.controls);
  assert.equal(first.header, second.header);
  assert.equal(first.status, second.status);
});

test("voice panel shows graceful guidance and recovery for missing model errors", () => {
  const voice = {
    ...createVoiceState(),
    open: true,
    state: "error",
    error: { code: "voice_model_missing", message: "no installed asr voice model" },
  };
  const html = renderVoicePanel(voice, { assistantName: "Hutch", resident: "orb" });
  assert.match(html, /data-voice-error="voice_model_missing"/);
  assert.match(html, /Settings &gt; Voice/);
  assert.match(html, /data-voice-action="settings"/);
  assert.match(html, /Type instead/);
  assert.doesNotMatch(html, /data-voice-action="interrupt"/);
});

test("settings Voice renders devices, voice/model choices, opt-in progress and first-run guidance", () => {
  const extras = {
    voice: {
      status: { available: true, engine_running: false, synthetic: false, active_session: null },
      models: {
        models: [
          {
            id: "asr-streaming-zipformer-en-2023-06-26",
            kind: "asr",
            installed: true,
            bytes: 310414022,
            license: "Apache-2.0",
          },
          {
            id: "tts-kokoro-int8-multi-lang-v1_1",
            kind: "tts",
            installed: false,
            bytes: 147052523,
            license: "Apache-2.0",
            install: { state: "downloading", phase: "downloading", bytes_done: 85983232, bytes_total: 147052523 },
          },
        ],
        jobs: [],
      },
      devices: {
        input: [{ id: "mic-1", name: "MacBook Pro Microphone", is_default: true }],
        output: [{ id: "out-1", name: "MacBook Pro Speakers", is_default: true }],
        selected: { input: "mic-1", output: "out-1" },
      },
      errors: {},
    },
  };
  const prefs = { voice: { provider: "local", session_mode: "hands_free", barge_in: true, voice: "0" } };
  const html = renderVoiceTab(extras, prefs, { voice: { jobs: {} } });
  assert.match(html, /data-voice-available="true"/);
  assert.match(html, /data-voice-pref-choice="provider" data-voice-pref-value="local" aria-pressed="true"/);
  assert.match(html, /data-voice-pref-value="cloud" disabled/);
  assert.match(html, /data-voice-device="input"/);
  assert.match(html, /data-voice-device="output"/);
  assert.match(html, /data-pref-input="voice\.voice"/);
  // One installed model per kind is not a choice, so it renders as plain text, not a select.
  assert.match(html, /data-voice-model-static="asr">asr-streaming-zipformer-en-2023-06-26</);
  assert.match(html, /data-voice-model-static="tts">Not installed yet</);
  assert.doesNotMatch(html, /data-pref-input="voice\.asr_model"/);
  assert.doesNotMatch(html, /data-pref-input="voice\.tts_model"/);
  assert.doesNotMatch(html, />Kokoro voice \d/);
  assert.match(html, />Voice 0 \(default\)</);
  assert.match(html, /voice-progress-fill/);
  assert.match(html, /Downloading 82 MB of 140 MB \(58%\)/);
  assert.doesNotMatch(html, /data-voice-install-model="tts-kokoro-int8-multi-lang-v1_1"/);
  assert.match(html, /data-pref-toggle="voice\.barge_in"/);
  assert.match(html, /Allow microphone/);
  assert.match(html, /Install local models/);

  extras.voice.models.models[1].install = null;
  const notInstalled = renderVoiceTab(extras, prefs, { voice: { jobs: {} } });
  assert.match(notInstalled, /data-voice-install-model="tts-kokoro-int8-multi-lang-v1_1"/);
  assert.doesNotMatch(notInstalled, /data-voice-install-model="asr-streaming-zipformer-en-2023-06-26"/);
});

test("settings Voice offers a model select only when there is a real choice or a stale pick", () => {
  const model = (id, kind) => ({ id, kind, installed: true, bytes: 1, license: "Apache-2.0" });
  const render = (models, prefs) =>
    renderVoiceTab(
      { voice: { status: { available: true }, models: { models, jobs: [] }, devices: {}, errors: {} } },
      { voice: prefs },
      {},
    );
  const two = render([model("asr-a", "asr"), model("asr-b", "asr"), model("tts-a", "tts")], {});
  assert.match(two, /data-pref-input="voice\.asr_model"/);
  assert.match(two, /<option value="asr-b"/);
  assert.match(two, /data-voice-model-static="tts">tts-a</);
  const stale = render([model("asr-a", "asr"), model("tts-a", "tts")], { asr_model: "asr-removed" });
  assert.match(stale, /data-pref-input="voice\.asr_model"/);
  assert.match(stale, /<option value="asr-removed" selected>/);
});

test("settings Voice surfaces missing host, device errors and escapes model ids", () => {
  const missing = renderVoiceTab(
    {
      voice: {
        status: { available: false, engine_running: false },
        models: {
          models: [{ id: '<script>alert(1)</script>', kind: "asr", installed: false, bytes: 10 }],
          jobs: [],
        },
        devices: {},
        errors: { devices: "voice_device_unavailable: no default microphone" },
      },
    },
    { voice: {} },
    {},
  );
  assert.match(missing, /data-voice-available="false"/);
  assert.match(missing, /data-voice-device-error/);
  assert.match(missing, /data-voice-refresh/);
  assert.match(missing, /hutch-voice host binary is not installed/);
  assert.ok(!missing.includes("<script>alert(1)</script>"));
  assert.match(missing, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
});
