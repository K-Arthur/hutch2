import { escapeHtml, icon, kbd } from "./util.js";
import { assetUrl, avatarAssets } from "../tokens/assets.generated.js";
import {
  describeVoiceError,
  voiceCaptionModel,
  voiceControls,
  voiceDisplayState,
  voiceHint,
  voiceKeyHints,
  voiceStateWord,
} from "./voice-model.js";

const STATE_ICONS = {
  starting: "clock",
  listening: "waveform",
  thinking: "sparkle",
  speaking: "waveform",
  muted: "micOff",
  interrupted: "pause",
  error: "alert",
  idle: "mic",
};

const STATE_AVATAR = {
  starting: "waiting",
  listening: "working",
  speaking: "working",
  thinking: "waiting",
  muted: "idle",
  interrupted: "waiting",
  error: "blocked",
  idle: "idle",
};

export const VOICE_REGIONS = ["header", "presence", "meter", "status", "captions", "notice", "controls"];

function avatarAsset(resident, display) {
  const stateName = STATE_AVATAR[display] || "idle";
  const key = `${resident}-${stateName}`;
  return assetUrl(avatarAssets[key] || avatarAssets[`orb-${stateName}`] || avatarAssets["orb-idle"]);
}

function captionHtml(caption) {
  if (!caption || !caption.text) return "";
  return `<div class="voice-caption" data-voice-caption="${escapeHtml(caption.tone || "normal")}">
    <span class="voice-caption-label">${escapeHtml(caption.label || "")}</span>
    <p class="voice-caption-text">${escapeHtml(caption.text)}</p>
  </div>`;
}

function barsHtml(levels) {
  return levels
    .map(
      (value, index) =>
        `<span class="voice-bar" data-voice-bar="${index}" style="--bar:${Number(value).toFixed(3)}"></span>`,
    )
    .join("");
}

function headerHtml(voice, display) {
  const live = voice.active && display !== "error";
  const mic = live
    ? `<span class="voice-chip" data-voice-device>${icon("mic", "xs")}<span>${escapeHtml(
        voice.deviceIn || "Default microphone",
      )}</span></span>`
    : "";
  return `<div class="voice-title-group">
      ${icon("waveform", "sm")}
      <h2 id="voice-title" class="voice-title">Voice mode</h2>
      <span class="voice-tag">ON THIS COMPUTER</span>
    </div>
    <div class="voice-head-tags"><span class="voice-tag">LOCAL VOICE</span>${mic}</div>`;
}

function statusHtml(voice, display) {
  const word = voiceStateWord(display);
  const micChip =
    voice.muted && display !== "muted" && display !== "error" && display !== "starting"
      ? `<span class="voice-state-badge" data-voice-state-badge="muted" data-voice-mic-chip>${icon("micOff", "xs")}<span>Mic muted</span></span>`
      : "";
  const hint = voiceHint(voice);
  return `<div class="voice-badges">
      <span class="voice-state-badge" data-voice-state-badge="${escapeHtml(display)}">
        ${icon(STATE_ICONS[display] || "mic", "xs")}<span>${escapeHtml(word)}</span>
      </span>${micChip}
    </div>${hint ? `<p class="voice-hint" data-voice-hint>${escapeHtml(hint)}</p>` : ""}`;
}

function controlHtml(control, voice) {
  const tone = control.tone ? ` ${control.tone}` : "";
  const pressed = control.action === "ptt" ? ` aria-pressed="${Boolean(voice.pttHeld)}"` : "";
  const mutePressed = control.action === "mute" ? ` aria-pressed="${Boolean(voice.muted)}"` : "";
  const glyph = control.icon ? `${icon(control.icon, "sm")} ` : "";
  return `<button class="voice-ctl${tone}" type="button" data-voice-action="${control.action}"${pressed}${mutePressed}>${glyph}${escapeHtml(
    control.label,
  )}</button>`;
}

function controlsHtml(voice, display) {
  const label = display === "error" ? "Voice error recovery" : "Voice controls";
  const buttons = voiceControls(voice)
    .map((control) => controlHtml(control, voice))
    .join("");
  const hints = voiceKeyHints(voice)
    .map(([key, text]) => `${kbd(key)}<span>${escapeHtml(text)}</span>`)
    .join("");
  return `<div class="voice-controls" role="group" aria-label="${label}">${buttons}</div>
    <div class="voice-hints" aria-hidden="true">${hints}</div>`;
}

function noticeHtml(voice) {
  if (voice.error) {
    const error = describeVoiceError(voice.error);
    return `<div class="voice-error" role="alert" data-voice-error="${escapeHtml(error.code)}">
      <strong>${escapeHtml(error.guidance)}</strong>
      <span class="voice-error-code">${escapeHtml(error.code)}: ${escapeHtml(error.message)}</span>
    </div>`;
  }
  if (voice.notice) return `<p class="voice-notice" role="status">${escapeHtml(voice.notice)}</p>`;
  return "";
}

/** Each region renders independently so a partial transcript never rebuilds the controls. */
export function renderVoiceRegions(voice, options = {}) {
  const display = voiceDisplayState(voice);
  const captions = voiceCaptionModel(voice);
  const assistantName = options.assistantName || "Hutch";
  const avatar = avatarAsset(options.resident || "orb", display);
  return {
    display,
    header: headerHtml(voice, display),
    presence: `<span class="voice-aura outer"></span><span class="voice-aura inner"></span><span class="voice-ring"></span><span class="voice-avatar" style="--voice-avatar:url('${escapeHtml(avatar)}')"></span>`,
    meter: `<div class="voice-meter" role="img" aria-label="${escapeHtml(`${assistantName} audio level`)}">${barsHtml(voice.levels)}</div>`,
    status: statusHtml(voice, display),
    captions: `${captionHtml(captions.user)}${captionHtml(captions.assistant)}`,
    notice: noticeHtml(voice),
    controls: controlsHtml(voice, display),
  };
}

const REGION_CLASS = {
  header: "voice-head",
  presence: "voice-presence",
  meter: "voice-meter-slot",
  status: "voice-status",
  captions: "voice-captions",
  notice: "voice-notice-slot",
  controls: "voice-controls-slot",
};

/**
 * Renders the live Voice Mode pane from daemon-driven voice state.
 * Pure string output so tests can assert states without a DOM.
 */
export function renderVoicePanel(voice, options = {}) {
  const regions = renderVoiceRegions(voice, options);
  const body = VOICE_REGIONS.map((name) => {
    const extra = name === "presence" ? ' aria-hidden="true"' : "";
    return `<div class="${REGION_CLASS[name]}" data-voice-region="${name}"${extra}>${regions[name]}</div>`;
  }).join("\n    ");
  return `<div class="voice-shell" data-voice-shell data-voice-state="${escapeHtml(regions.display)}"${
    voice.muted ? " data-voice-muted" : ""
  }>
    ${body}
    <p class="voice-footnote">${icon("shield", "xs")} Voice never approves. Anything that sends, spends or deletes waits for your click or phone.</p>
  </div>`;
}
