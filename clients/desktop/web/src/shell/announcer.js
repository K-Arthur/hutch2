// Serialized, debounced screen-reader announcements for Desktop browse mode.
// Live regions live in shell.html (#sr-announcer polite, #sr-alert assertive)
// outside #shell-main so route swaps never destroy them. Nothing is announced
// while data-screen-reader is not "on".
export const MIN_POLITE_INTERVAL_MS = 800;
export const DEDUPE_WINDOW_MS = 2000;

function cleanText(value) {
  return String(value ?? "").replace(/\s+/g, " ").trim().slice(0, 300);
}

function cleanKey(value) {
  return String(value ?? "").trim().slice(0, 200);
}

export function isScreenReaderOn() {
  return (
    typeof document !== "undefined" &&
    document.documentElement?.dataset?.screenReader === "on"
  );
}

export function createAnnouncer({
  now = () => Date.now(),
  schedule = (callback, wait) => setTimeout(callback, wait),
  cancel = (handle) => clearTimeout(handle),
  write = () => {},
  isEnabled = isScreenReaderOn,
} = {}) {
  let politeQueue = [];
  let timer = null;
  let lastWriteAt = -Infinity;
  let recent = new Map();
  let lastText = { polite: "", assertive: "" };
  const seenKeys = new Set();

  const enabled = () => {
    try {
      return Boolean(isEnabled());
    } catch {
      return false;
    }
  };
  const clearTimer = () => {
    if (timer !== null) {
      cancel(timer);
      timer = null;
    }
  };
  const recentKey = (tone, text) => `${tone}:${text}`;
  const isDuplicate = (tone, text) => {
    const at = recent.get(recentKey(tone, text));
    return at !== undefined && now() - at < DEDUPE_WINDOW_MS;
  };
  const mark = (tone, text) => recent.set(recentKey(tone, text), now());
  const writeNow = (tone, text, key) => {
    write({
      tone,
      text,
      key,
      previous: lastText[tone],
      clearPolite: tone === "assertive",
    });
    lastText[tone] = text;
    mark(tone, text);
    lastWriteAt = now();
    return true;
  };
  const flush = () => {
    timer = null;
    if (!enabled()) {
      politeQueue = [];
      return;
    }
    if (!politeQueue.length) return;
    const wait = lastWriteAt + MIN_POLITE_INTERVAL_MS - now();
    if (wait > 0) {
      timer = schedule(flush, wait);
      return;
    }
    const item = politeQueue.shift();
    if (!isDuplicate("polite", item.text)) writeNow("polite", item.text, item.key);
    if (politeQueue.length) timer = schedule(flush, MIN_POLITE_INTERVAL_MS);
  };

  const announce = (text, options = {}) => {
    if (!enabled()) return false;
    const clean = cleanText(text);
    if (!clean) return false;
    const {
      tone = "polite",
      key = "",
      terminal = false,
      coalesceKey = "",
      immediate = false,
    } = options;
    const dedupeKey = cleanKey(key);
    if (dedupeKey) {
      if (seenKeys.has(dedupeKey)) return false;
      seenKeys.add(dedupeKey);
    }
    if (tone === "assertive") {
      politeQueue = [];
      clearTimer();
      if (isDuplicate("assertive", clean)) return false;
      writeNow("assertive", clean, dedupeKey);
      return true;
    }
    if (isDuplicate("polite", clean)) return false;
    if (terminal || immediate) {
      politeQueue = [];
      clearTimer();
    }
    if (immediate) lastWriteAt = -Infinity;
    const item = { text: clean, key: dedupeKey };
    const coalesce = cleanKey(coalesceKey);
    if (coalesce) {
      const index = politeQueue.findIndex((queued) => queued.coalesceKey === coalesce);
      if (index >= 0) {
        politeQueue[index] = { ...item, coalesceKey: coalesce };
        return true;
      }
    }
    const queued = { ...item, coalesceKey: coalesce };
    if (terminal) politeQueue.unshift(queued);
    else politeQueue.push(queued);
    if (timer === null) flush();
    return true;
  };

  return {
    enabled,
    announce,
    polite(text, options = {}) {
      return announce(text, { ...options, tone: "polite" });
    },
    assertive(text, options = {}) {
      return announce(text, { ...options, tone: "assertive" });
    },
    hasSeen(key) {
      return seenKeys.has(cleanKey(key));
    },
    markSeen(key) {
      const value = cleanKey(key);
      if (value) seenKeys.add(value);
    },
    pendingCount() {
      return politeQueue.length;
    },
    reset({ keepSeen = true } = {}) {
      politeQueue = [];
      clearTimer();
      recent = new Map();
      lastWriteAt = -Infinity;
      lastText = { polite: "", assertive: "" };
      if (!keepSeen) seenKeys.clear();
    },
  };
}

const repeatTimers = new Map();

function clearRepeatTimer(id) {
  const pending = repeatTimers.get(id);
  if (pending !== undefined) {
    clearTimeout(pending);
    repeatTimers.delete(id);
  }
}

function writeDom({ tone, text, key, previous, clearPolite }) {
  if (typeof document === "undefined") return;
  if (clearPolite) {
    clearRepeatTimer("sr-announcer");
    const polite = document.getElementById("sr-announcer");
    if (polite) polite.textContent = "";
  }
  const id = tone === "assertive" ? "sr-alert" : "sr-announcer";
  const region = document.getElementById(id);
  if (!region) return;
  region.dataset.srCue = key || "";
  clearRepeatTimer(id);
  if (previous === text || region.textContent === text) {
    region.textContent = "";
    if (typeof setTimeout === "function") {
      const timer = setTimeout(() => {
        repeatTimers.delete(id);
        if (region.isConnected !== false) region.textContent = text;
      }, 40);
      repeatTimers.set(id, timer);
    } else {
      region.textContent = text;
    }
  } else {
    region.textContent = text;
  }
}

export const announcer = createAnnouncer({ write: writeDom });

export function clearAnnouncements({ keepSeen = true } = {}) {
  announcer.reset({ keepSeen });
  if (typeof document === "undefined") return;
  for (const id of ["sr-announcer", "sr-alert"]) {
    clearRepeatTimer(id);
    const region = document.getElementById(id);
    if (!region) continue;
    region.textContent = "";
    delete region.dataset.srCue;
  }
}

export function approvalCue(payload = {}) {
  const summary =
    payload.summary ||
    payload.target?.value ||
    payload.action?.tool ||
    payload.what?.title ||
    "an action";
  return `Needs your yes: ${cleanText(summary)}`;
}

export function runStartCue(assistantName) {
  return `${cleanText(assistantName || "Hutch")} is working on your request.`;
}

export function runTerminalCue({ state, persistent = false, verified = null } = {}) {
  if (state === "stopped") return "Stopped.";
  if (state === "interrupted") return "The engine stopped unexpectedly. This run was interrupted.";
  if (state === "failed") return "Run failed.";
  if (persistent) return verified ? "Finished. Verified." : "Finished, not verified.";
  return "Finished.";
}
