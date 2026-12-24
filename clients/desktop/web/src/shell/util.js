const ESCAPES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

export function escapeHtml(value) {
  return String(value ?? "").replace(/[&<>"']/g, (character) => ESCAPES[character]);
}

export function toJson(value) {
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value ?? {}, null, 2);
  } catch {
    return String(value ?? "");
  }
}

const STATE_WORDS = {
  "needs-you": "Needs you",
  running: "Running",
  failed: "Failed",
  finished: "Finished",
  ready: "Ready",
  working: "Working",
  waiting: "Waiting on you",
  blocked: "Blocked",
  asleep: "Asleep",
  idle: "Idle",
};

export function stateWord(state) {
  return STATE_WORDS[state] || state || "Ready";
}

const BADGE_STATES = new Set(["needs-you", "running", "failed", "ready", "finished", "idle", "working", "waiting", "blocked", "asleep"]);

export function stateBadge(state, word = stateWord(state)) {
  const safe = BADGE_STATES.has(state) ? state : "idle";
  return `<hutch-badge state="${safe}" label="${escapeHtml(word)}"></hutch-badge>`;
}

export function stateMark(state, word = stateWord(state)) {
  return `<span class="state-mark" data-state="${escapeHtml(state)}" role="img" aria-label="${escapeHtml(word)}"></span>`;
}

export function avatar(resident, state = "idle", size = "sm", compact = true, label = "") {
  return `<hutch-avatar resident="${escapeHtml(resident)}" state="${escapeHtml(state)}" size="${escapeHtml(size)}"${
    compact ? " compact" : ""
  }${label ? ` label="${escapeHtml(label)}"` : ""}></hutch-avatar>`;
}

export function icon(name, size = "sm") {
  return `<hutch-icon name="${escapeHtml(name)}" size="${escapeHtml(size)}"></hutch-icon>`;
}

export function isMac() {
  return /Mac|iPhone|iPad/.test(navigator.platform || "");
}

export function modKey() {
  return isMac() ? "⌘" : "Ctrl+";
}

export function shortcut(key) {
  return `${modKey()}${key}`;
}

export function kbd(label) {
  return `<hutch-kbd>${escapeHtml(label)}</hutch-kbd>`;
}

export function splitPipe(value) {
  return String(value || "").split("|").filter(Boolean);
}

export function titleFromRoute(title) {
  return title || "Hutch";
}
