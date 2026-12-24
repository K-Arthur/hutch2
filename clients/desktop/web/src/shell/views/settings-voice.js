import { escapeHtml } from "../util.js";
import { describeVoiceError } from "../voice-model.js";

const VOICE_OPTIONS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];

function mb(bytes) {
  return Math.max(1, Math.round(Number(bytes || 0) / (1024 * 1024)));
}

function errorText(error) {
  if (!error) return "";
  const parsed = describeVoiceError(error);
  return `${parsed.guidance}${parsed.message && parsed.message !== parsed.guidance ? ` (${parsed.code}: ${parsed.message})` : ""}`;
}

function modelLabel(model) {
  return model.kind === "asr" ? "Speech recognition" : "Speech synthesis";
}

function optionList(items, selected, placeholder) {
  const options = [`<option value="">${escapeHtml(placeholder)}</option>`];
  for (const item of items) {
    const id = item.id || "";
    options.push(
      `<option value="${escapeHtml(id)}"${id === selected ? " selected" : ""}>${escapeHtml(
        item.name || id,
      )}${item.is_default ? " · default" : ""}</option>`,
    );
  }
  const chosen = selected || "";
  if (chosen && !items.some((item) => item.id === chosen)) {
    options.push(`<option value="${escapeHtml(chosen)}" selected>${escapeHtml(chosen)}</option>`);
  }
  return options.join("");
}

/** A select is only a choice when two or more models are installed (or a stale pick needs fixing). */
function modelChoiceRow({ name, note, kind, models, selected, placeholder }) {
  const stale = Boolean(selected) && !models.some((model) => model.id === selected);
  const control =
    models.length >= 2 || stale
      ? `<select class="settings-select" data-pref-input="voice.${kind}_model" aria-label="${escapeHtml(name)}">${optionList(
          models,
          selected,
          placeholder,
        )}</select>`
      : `<span class="setting-value" data-voice-model-static="${kind}">${
          models.length === 1 ? escapeHtml(models[0].id) : "Not installed yet"
        }</span>`;
  return `<div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">${escapeHtml(name)}</span>
          <span class="setting-note">${escapeHtml(note)}</span>
        </div>
        ${control}
      </div>`;
}

function devicePanel(devices, error) {
  if (error) {
    return `<p class="settings-status error" role="alert" data-voice-device-error>${escapeHtml(
      errorText(error),
    )}</p>
    <div class="settings-actions">
      <hutch-button size="sm" variant="secondary" data-voice-refresh>Check devices again</hutch-button>
    </div>`;
  }
  const inputs = Array.isArray(devices?.input) ? devices.input : [];
  const outputs = Array.isArray(devices?.output) ? devices.output : [];
  const selected = devices?.selected || {};
  return `<div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Microphone</span>
        <span class="setting-note">This computer's input device through the daemon audio host. Changes apply to the next voice session.</span>
      </div>
      <select class="settings-select" data-voice-device="input" aria-label="Microphone">
        ${optionList(inputs, selected.input, inputs.length ? "Default microphone" : "No microphone found")}
      </select>
    </div>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Speaker</span>
        <span class="setting-note">Hutch speaks here. Echo cancellation keeps the mic from hearing its own voice.</span>
      </div>
      <select class="settings-select" data-voice-device="output" aria-label="Speaker">
        ${optionList(outputs, selected.output, outputs.length ? "Default speaker" : "No speaker found")}
      </select>
    </div>`;
}

function modelList(models, jobs, uiVoice, activeSession) {
  const list = Array.isArray(models) ? models : [];
  if (!list.length) {
    return '<p class="settings-hint">The voice model catalog is empty or could not be read.</p>';
  }
  const ordered = [...list].sort((left, right) => {
    if (left.kind === right.kind) return String(left.id).localeCompare(String(right.id));
    return left.kind === "asr" ? -1 : 1;
  });
  const rowHtml = ordered.map((model) => {
    const job = uiVoice.jobs?.[model.id] || model.install || null;
    const busy = job && !["installed", "failed"].includes(job.state);
    const failed = job?.state === "failed" || job?.phase === "failed";
    const installed = Boolean(model.installed);
    const total = Number(job?.bytes_total || model.bytes || 0);
    const done = Number(job?.bytes_done || 0);
    const percent = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
    const status = busy
      ? `${job.phase || job.state || "downloading"} · ${percent}%`
      : failed
        ? `Install failed: ${job.error || "unknown error"}`
        : installed
          ? "Installed"
          : "Not installed";
    const statusTone = failed ? "error" : installed ? "primary" : "muted";
    const actions = busy
      ? `<span class="voice-progress-label" data-voice-progress-label="${escapeHtml(model.id)}">${escapeHtml(
          job.phase === "verifying"
            ? "Verifying checksum…"
            : job.phase === "extracting"
              ? "Extracting…"
              : `Downloading ${mb(done)} MB of ${mb(total)} MB (${percent}%)`,
        )}</span>`
      : installed && !failed
        ? ""
        : `<hutch-button size="sm" variant="secondary" data-voice-install-model="${escapeHtml(model.id)}">${
            failed ? "Retry install" : "Install"
          }</hutch-button>`;
    const progress = busy || failed
      ? `<div class="voice-progress" role="progressbar" aria-label="${escapeHtml(
          `Install ${model.id}`,
        )}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${failed ? 0 : percent}">
          <span class="voice-progress-fill${failed ? " is-error" : ""}" data-voice-progress="${escapeHtml(
            model.id,
          )}" style="width:${failed ? 100 : percent}%"></span>
        </div>`
      : "";
    return `<div class="voice-model-row" data-voice-model-row="${escapeHtml(model.id)}" data-installed="${
      installed ? "true" : "false"
    }">
      <div class="voice-model-copy">
        <span class="voice-model-kind">${escapeHtml(modelLabel(model))}</span>
        <span class="voice-model-id mono">${escapeHtml(model.id)}</span>
        <span class="voice-model-meta">${mb(model.bytes)} MB · ${escapeHtml(model.license || "license unknown")} · ${escapeHtml(
          model.revision || model.engine || "",
        )}</span>
        ${progress}
      </div>
      <div class="voice-model-side">
        <span class="voice-model-status" data-voice-model-status="${escapeHtml(model.id)}" data-tone="${statusTone}">${escapeHtml(
          status,
        )}</span>
        ${actions}
      </div>
    </div>`;
  }).join("");
  const active = activeSession?.session_id
    ? `<p class="settings-hint">A voice session is active (${escapeHtml(
        activeSession.state || "active",
      )}). Install or select changes apply when it ends.</p>`
    : "";
  return `<div class="voice-model-list">${rowHtml}</div>${active}`;
}

/**
 * Settings > Voice: local vs cloud provider, hands-free/push-to-talk, barge-in,
 * audio devices, voice/model choice, opt-in model install progress and first-run
 * microphone guidance. All live values come from the daemon; no polling.
 */
export function renderVoiceTab(extras, prefs = {}, ui = {}) {
  const voiceExtras = extras?.voice || {};
  const status = voiceExtras.status || {};
  const modelsPayload = voiceExtras.models || {};
  const devices = voiceExtras.devices || {};
  const errors = voiceExtras.errors || {};
  const voicePrefs = prefs?.voice || {};
  const uiVoice = ui?.voice || {};
  const provider = voicePrefs.provider === "cloud" ? "cloud" : "local";
  const sessionMode = voicePrefs.session_mode === "push_to_talk" ? "push_to_talk" : "hands_free";
  const bargeIn = voicePrefs.barge_in !== false;
  const voiceChoice = String(voicePrefs.voice ?? "0");
  const voiceOptions = VOICE_OPTIONS.map(
    (value) => `<option value="${value}"${String(value) === voiceChoice ? " selected" : ""}>Voice ${value}${
      value === 0 ? " (default)" : ""
    }</option>`,
  ).join("");
  const installedModels = Array.isArray(modelsPayload.models) ? modelsPayload.models : [];
  const asrModels = installedModels.filter((m) => m.kind === "asr" && m.installed).map((m) => ({ id: m.id, name: m.id }));
  const ttsModels = installedModels.filter((m) => m.kind === "tts" && m.installed).map((m) => ({ id: m.id, name: m.id }));
  const notice = uiVoice.notice
    ? `<p class="settings-notice" role="status" data-voice-notice>${escapeHtml(uiVoice.notice)}</p>`
    : "";
  const error = uiVoice.error
    ? `<p class="settings-status error" role="alert" data-voice-settings-error>${escapeHtml(uiVoice.error)}</p>`
    : "";
  const statusError = errors.status ? errorText(errors.status) : "";
  const firstRun = !status.available
    ? `<p class="settings-status error" role="alert" data-voice-unavailable>${
        statusError
          ? escapeHtml(statusError)
          : "The hutch-voice host binary is not installed yet. Build hutch-voice so Voice Mode can start."
      }</p>`
    : `<ol class="voice-first-run-list">
        <li><strong>Allow microphone.</strong> Your computer asks once the first time Voice Mode starts. If it was denied, turn it on in the system microphone privacy settings.</li>
        <li><strong>Install local models.</strong> Speech recognition and synthesis download only when you choose Install; each is checked against its pinned SHA-256.</li>
        <li><strong>Start talking.</strong> Click the composer mic for quick dictation, or hold it or Shift-click for Voice Mode, which follows your conversation mode. Voice never approves actions.</li>
      </ol>`;
  const active = status.active_session
    ? `<p class="settings-hint" data-voice-active-session>Voice session ${escapeHtml(
        status.active_session.session_id || "",
      )} · ${escapeHtml(status.active_session.state || "active")} · ${escapeHtml(
        status.active_session.session_mode || "hands_free",
      )}</p>`
    : "";

  return `<div class="voice-settings" data-voice-settings data-voice-available="${
    status.available === true ? "true" : "false"
  }" data-voice-engine-running="${status.engine_running === true ? "true" : "false"}">
    <hutch-panel>
      <span slot="header" class="panel-title">Provider and behaviour</span>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Where speech runs</span>
          <span class="setting-note">Local keeps audio and models on this computer. Cloud real-time voice is not available in this build.</span>
        </div>
        <div class="segmented" role="group" aria-label="Voice provider">
          <button type="button" class="segment" data-voice-pref-choice="provider" data-voice-pref-value="local" aria-pressed="${
            provider === "local"
          }">Local</button>
          <button type="button" class="segment" data-voice-pref-choice="provider" data-voice-pref-value="cloud" disabled title="Cloud real-time voice is not available in this build">Cloud</button>
        </div>
      </div>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Conversation mode</span>
          <span class="setting-note">Hands-free listens continuously. Push-to-talk listens only while you hold Space or the Hold to talk button. The composer mic always starts quick dictation, which is push-to-talk.</span>
        </div>
        <div class="segmented" role="group" aria-label="Conversation mode">
          <button type="button" class="segment" data-voice-pref-choice="session_mode" data-voice-pref-value="hands_free" aria-pressed="${
            sessionMode === "hands_free"
          }">Hands-free</button>
          <button type="button" class="segment" data-voice-pref-choice="session_mode" data-voice-pref-value="push_to_talk" aria-pressed="${
            sessionMode === "push_to_talk"
          }">Push-to-talk</button>
        </div>
      </div>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Barge-in</span>
          <span class="setting-note">On: speak over Hutch to cut in (headphones work best). Off: the microphone ignores sound while Hutch talks, so a speaker cannot interrupt itself. The Interrupt button always works.</span>
        </div>
        <button type="button" class="toggle" role="switch" aria-checked="${bargeIn}" data-pref-toggle="voice.barge_in" aria-label="Barge-in"></button>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Microphone, speaker and voice</span>
      ${devicePanel(devices, errors.devices)}
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Voice</span>
          <span class="setting-note">The Kokoro model numbers its voices rather than naming them. Voice 0 is the default; start a session to hear a different one.</span>
        </div>
        <select class="settings-select" data-pref-input="voice.voice" aria-label="Voice">${voiceOptions}</select>
      </div>
      ${modelChoiceRow({
        name: "Speech recognition model",
        note: "Streaming Zipformer understands speech locally.",
        kind: "asr",
        models: asrModels,
        selected: voicePrefs.asr_model || "",
        placeholder: "First installed model",
      })}
      ${modelChoiceRow({
        name: "Speech synthesis model",
        note: "Kokoro speaks the reply locally.",
        kind: "tts",
        models: ttsModels,
        selected: voicePrefs.tts_model || "",
        placeholder: "First installed model",
      })}
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Local voice models</span>
      <p class="settings-hint">Models download only when you choose Install. Progress is streamed from the daemon over SSE; leaving this page closes the stream.</p>
      ${
        errors.models
          ? `<p class="settings-status error" role="alert" data-voice-models-error>${escapeHtml(
              errorText(errors.models),
            )}</p>
            <div class="settings-actions"><hutch-button size="sm" variant="secondary" data-voice-refresh>Retry</hutch-button></div>`
          : modelList(modelsPayload.models, modelsPayload.jobs, uiVoice, status.active_session)
      }
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">First run and permissions</span>
      ${firstRun}
      ${active}
      ${status.synthetic ? '<p class="settings-hint">Synthetic voice host active for tests (no real audio device or model loaded).</p>' : ""}
      <p class="settings-hint">${status.engine_running ? `Voice engine running${status.engine_version ? ` · ${escapeHtml(status.engine_version)}` : ""}${status.synthetic ? " · synthetic" : ""}.` : "Voice engine starts only when you start a voice session."}</p>
    </hutch-panel>
    ${notice}${error}
  </div>`;
}
