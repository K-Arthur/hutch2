// DOM host for the Voice Mode pane: a non-modal <dialog> that covers the main
// column (sidebar and top bar stay usable). Regions are patched independently
// so partial transcripts never rebuild the focused control, and one persistent
// live region announces state changes instead of re-reading every caption.
import { renderVoicePanel, renderVoiceRegions, VOICE_REGIONS } from "./voice-panel.js";
import { voiceStateWord } from "./voice-model.js";

let pane = null;
let root = null;
let announcer = null;
let cache = null;
let lastAnnounced = "";
let keysBound = false;

export function paneElement() {
  return pane;
}

export function paneIsOpen() {
  return Boolean(pane?.isConnected && pane.open);
}

function ensurePane() {
  if (pane?.isConnected) return pane;
  pane = document.createElement("dialog");
  pane.className = "voice-pane";
  pane.dataset.voiceDialog = "true";
  pane.tabIndex = -1;
  pane.setAttribute("aria-labelledby", "voice-title");
  root = document.createElement("div");
  root.dataset.voiceRoot = "true";
  announcer = document.createElement("div");
  announcer.className = "sr-only";
  announcer.setAttribute("role", "status");
  announcer.setAttribute("aria-live", "polite");
  announcer.setAttribute("aria-atomic", "true");
  pane.append(root, announcer);
  (document.querySelector(".main") || document.body).appendChild(pane);
  cache = null;
  return pane;
}

function placeBelowTopbar(node) {
  const topbar = document.getElementById("topbar-slot");
  node.style.top = `${topbar ? topbar.offsetHeight : 0}px`;
}

function announce(text) {
  if (!announcer || !text || text === lastAnnounced) return;
  lastAnnounced = text;
  announcer.textContent = text;
}

function announceState(voice, regions) {
  const word = voiceStateWord(regions.display);
  if (regions.display === "error" && voice.error) {
    announce(`${word}. ${voice.error.message || voice.error.code || ""}`.trim());
    return;
  }
  announce(voice.muted && regions.display !== "muted" ? `${word}, microphone muted` : word);
}

function patchControls(region, html) {
  const focused = region.contains(document.activeElement) ? document.activeElement : null;
  const action = focused?.dataset?.voiceAction || "";
  region.innerHTML = html;
  if (!focused) return;
  const next = action ? region.querySelector(`[data-voice-action="${action}"]`) : null;
  (next || pane).focus({ preventScroll: true });
}

function patchRegions(voice, options) {
  const regions = renderVoiceRegions(voice, options);
  const shell = root.querySelector("[data-voice-shell]");
  shell.dataset.voiceState = regions.display;
  shell.toggleAttribute("data-voice-muted", Boolean(voice.muted));
  for (const name of VOICE_REGIONS) {
    if (name === "meter" || regions[name] === cache[name]) continue;
    const region = shell.querySelector(`[data-voice-region="${name}"]`);
    if (!region) continue;
    if (name === "controls") patchControls(region, regions[name]);
    else region.innerHTML = regions[name];
  }
  cache = regions;
  return regions;
}

/** Renders or patches the pane. Opens it (non-modal) when it is not showing. */
export function renderPane(voice, options = {}) {
  const node = ensurePane();
  const opening = !node.open;
  let regions;
  if (opening || !cache) {
    root.innerHTML = renderVoicePanel(voice, options);
    regions = renderVoiceRegions(voice, options);
    cache = regions;
  } else {
    regions = patchRegions(voice, options);
  }
  if (opening) {
    placeBelowTopbar(node);
    node.show();
    const first = options.focusAction && node.querySelector(`[data-voice-action="${options.focusAction}"]`);
    (first || node).focus({ preventScroll: true });
  }
  announceState(voice, regions);
}

export function closePane() {
  if (pane?.open) pane.close();
  cache = null;
  lastAnnounced = "";
}

/** Level events only move bar heights and the presence pulse; no re-render. */
export function updateBars(voice) {
  if (!pane) return;
  pane.querySelectorAll("[data-voice-bar]").forEach((bar, index) => {
    const value = voice.levels?.[index];
    if (value !== undefined) bar.style.setProperty("--bar", Number(value).toFixed(3));
  });
  pane.style.setProperty("--voice-level", Number(voice.level || 0).toFixed(3));
}

function otherModalOpen() {
  return Boolean(document.querySelector("dialog[open]:not(.voice-pane)"));
}

function typingElsewhere(target) {
  return Boolean(
    target?.closest?.("input, textarea, select, [contenteditable], hutch-composer") && !pane?.contains(target),
  );
}

function keyDown(handlers, event) {
  if (!paneIsOpen() || event.defaultPrevented || event.isComposing || otherModalOpen()) return;
  if (event.key === "Escape") {
    event.preventDefault();
    handlers.escape();
    return;
  }
  if (event.key !== " " || typingElsewhere(event.target)) return;
  if (event.target?.closest?.("button, a, summary, select") && pane.contains(event.target)) return;
  event.preventDefault();
  if (!event.repeat) handlers.spaceDown();
}

/** Binds panel input once. Space/Esc work from the pane or the page body, never from other inputs. */
export function bindPane(handlers) {
  if (keysBound) return;
  keysBound = true;
  document.addEventListener("keydown", (event) => keyDown(handlers, event), true);
  document.addEventListener("keyup", (event) => {
    if (event.key === " " && paneIsOpen()) handlers.spaceUp(event);
  }, true);
  window.addEventListener("pointerup", () => handlers.pointerUp(), true);
  window.addEventListener("pointercancel", () => handlers.pointerUp(), true);
  window.addEventListener("blur", () => handlers.blur());
  document.addEventListener("pointerdown", (event) => {
    if (paneIsOpen() && event.target?.closest?.('[data-voice-action="ptt"]')) handlers.pointerDown();
  }, true);
  document.addEventListener("click", (event) => {
    const control = paneIsOpen() ? event.target?.closest?.("[data-voice-action]") : null;
    if (control && pane.contains(control)) handlers.action(control.dataset.voiceAction, event);
  });
}
