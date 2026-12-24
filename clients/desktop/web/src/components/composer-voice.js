// Composer microphone voice interactions: long-press/hold to enter full
// hands-free Voice Mode, click for quick dictation, and live button state.

export function clearTalkTimer(host) {
  if (host.talkHoldTimer) {
    window.clearTimeout(host.talkHoldTimer);
    host.talkHoldTimer = null;
  }
}

export function cancelTalkHold(host) {
  clearTalkTimer(host);
  host.shadowRoot?.querySelectorAll?.('[data-composer-action="talk"]').forEach((node) => {
    node.classList.remove("is-holding");
  });
}

function beginTalkHold(host, event) {
  if (host.hasAttribute("disabled") || event.button > 0) return;
  const path = event.composedPath?.() || [event.target];
  const control = path.find((node) => node?.dataset?.composerAction === "talk");
  if (!control) return;
  cancelTalkHold(host);
  host.talkLongPress = false;
  host.talkHoldTimer = window.setTimeout(() => {
    host.talkLongPress = true;
    control.classList.add("is-holding");
    host.emit("hutch-composer-talk", { mode: "hands_free" });
  }, 450);
}

export function attachVoicePointer(host) {
  host.onTalkPointerDown = (event) => beginTalkHold(host, event);
  host.onTalkPointerUp = () => {
    cancelTalkHold(host);
  };
  host.addEventListener("pointerdown", host.onTalkPointerDown);
  host.addEventListener("pointerup", host.onTalkPointerUp);
  host.addEventListener("pointercancel", host.onTalkPointerUp);
  host.addEventListener("pointerleave", host.onTalkPointerUp);
}

export function detachVoicePointer(host) {
  clearTalkTimer(host);
  if (!host.onTalkPointerDown) return;
  host.removeEventListener("pointerdown", host.onTalkPointerDown);
  host.removeEventListener("pointerup", host.onTalkPointerUp);
  host.removeEventListener("pointercancel", host.onTalkPointerUp);
  host.removeEventListener("pointerleave", host.onTalkPointerUp);
  host.onTalkPointerDown = null;
}

export function syncComposerVoiceButton(host) {
  const button = host.shadowRoot?.querySelector('[data-composer-action="talk"]');
  if (!button) return;
  const active = Boolean(host.voiceActive);
  const display = host.voiceDisplay || "idle";
  const muted = display === "muted";
  const dictating = active && host.voiceKind === "dictation" && display === "listening";
  button.classList.toggle("is-active", active && !muted && !dictating);
  button.classList.toggle("is-dictating", dictating);
  button.classList.toggle("is-muted", muted);
  const label = !active
    ? "Talk with Hutch: click for quick dictation, hold or Shift-click for Voice Mode"
    : muted
      ? "Voice mode muted: open voice controls"
      : dictating
        ? "Quick dictation active: open voice controls to send"
        : "Voice mode active: open voice controls";
  button.setAttribute("aria-label", label);
  button.setAttribute("title", label);
  button.setAttribute("aria-pressed", String(active));
  const icon = button.querySelector("hutch-icon");
  if (icon) icon.setAttribute("name", muted ? "micOff" : "mic");
}
