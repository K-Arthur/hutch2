import { escapeHtml } from "./util.js";

const META = Object.freeze({
  idle: { label: "Idle", avatar: "idle", badge: "idle", mark: null, hasMark: false },
  working: { label: "Working", avatar: "working", badge: "working", mark: "running", hasMark: true },
  waiting: {
    label: "Waiting on you",
    avatar: "waiting",
    badge: "waiting",
    mark: "needs-you",
    hasMark: true,
  },
  done: { label: "Done", avatar: "asleep", badge: "finished", mark: "finished", hasMark: true },
  failed: {
    label: "Failed",
    avatar: "blocked",
    badge: "blocked",
    mark: "failed",
    hasMark: true,
  },
});

const UNAVAILABLE = Object.freeze({
  state: null,
  available: false,
  label: "State unknown",
  avatar: "idle",
  badge: null,
  mark: null,
  hasMark: false,
});

let snapshot = { available: false, runs: [], approvals: [] };
let encodedSnapshot = "";
let revision = 0;
const cache = new Map();
const listeners = new Set();

function withMeta(state, extra) {
  return { ...META[state], state, available: true, ...extra };
}

function normalized(payload) {
  const value = payload && typeof payload === "object" ? payload : {};
  return {
    available: value.available === true,
    runs: Array.isArray(value.runs) ? value.runs : [],
    approvals: Array.isArray(value.approvals) ? value.approvals : [],
  };
}

export function applySnapshot(payload) {
  const next = normalized(payload);
  const encoded = JSON.stringify(next);
  if (encoded === encodedSnapshot) return false;
  snapshot = next;
  encodedSnapshot = encoded;
  revision += 1;
  cache.clear();
  listeners.forEach((listener) => listener(revision));
  return true;
}

export function onPresenceChange(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function snapshotState() {
  return snapshot;
}

function compute(botId) {
  if (!snapshot.available) return UNAVAILABLE;
  const runs = snapshot.runs.filter((run) => run && run.bot_id === botId);
  const runIds = new Set(runs.map((run) => run.id));
  const pending = snapshot.approvals.find(
    (approval) => approval && approval.state === "pending" && runIds.has(approval.run_id),
  );
  if (pending) return withMeta("waiting", { runId: pending.run_id, approvalId: pending.id });
  const active = runs.find((run) => run.terminal !== true);
  if (active) return withMeta("working", { runId: active.id });
  const latest = runs[0];
  if (latest) {
    if (latest.state === "completed") return withMeta("done", { runId: latest.id });
    if (latest.state === "failed" || latest.state === "interrupted") {
      return withMeta("failed", { runId: latest.id });
    }
    if (latest.state === "cancelled") return withMeta("idle", { runId: latest.id });
  }
  return withMeta("idle", {});
}

export function presenceFor(botId) {
  const key = `${revision}:${botId || ""}`;
  if (cache.has(key)) return cache.get(key);
  const value = compute(botId);
  cache.set(key, value);
  return value;
}

export function presenceLabel(botId) {
  const value = presenceFor(botId);
  return value.available ? value.label : "State unknown";
}

export function presenceAvatar(botId, resident, size = "sm", compact = true, label = "") {
  const value = presenceFor(botId);
  return `<hutch-avatar data-presence-avatar="${escapeHtml(botId || "")}" data-presence="${escapeHtml(
    value.state || "unavailable",
  )}" resident="${escapeHtml(resident || "capsule")}" state="${escapeHtml(
    value.avatar || "idle",
  )}" state-label="${escapeHtml(value.label)}" size="${escapeHtml(size)}"${
    compact ? " compact" : ""
  }${label ? ` label="${escapeHtml(label)}"` : ""}></hutch-avatar>`;
}

export function presenceBadge(botId) {
  const value = presenceFor(botId);
  const attrs = value.available
    ? `state="${escapeHtml(value.badge)}" label="${escapeHtml(value.label)}"`
    : 'tone="neutral" label="State unknown"';
  return `<hutch-badge data-presence-badge="${escapeHtml(botId || "")}" data-presence="${escapeHtml(
    value.state || "unavailable",
  )}" ${attrs}></hutch-badge>`;
}

function markInner(botId) {
  const value = presenceFor(botId);
  if (!value.available || !value.hasMark) return "";
  return `<span class="state-mark" data-presence-mark="${escapeHtml(botId || "")}" data-presence="${escapeHtml(
    value.state,
  )}" data-state="${escapeHtml(value.mark)}" role="img" aria-label="${escapeHtml(
    value.label,
  )}"></span>`;
}

export function presenceMarkSlot(botId) {
  return `<span class="presence-mark-slot" data-presence-mark-slot="${escapeHtml(
    botId || "",
  )}">${markInner(botId)}</span>`;
}

function setAttr(node, name, value) {
  if (node.getAttribute(name) !== value) node.setAttribute(name, value);
}

function removeAttr(node, name) {
  if (node.hasAttribute(name)) node.removeAttribute(name);
}

function setData(node, key, value) {
  if (node.dataset[key] !== value) node.dataset[key] = value;
}

function updateAvatar(node) {
  const value = presenceFor(node.dataset.presenceAvatar);
  setData(node, "presence", value.state || "unavailable");
  setAttr(node, "state", value.avatar || "idle");
  setAttr(node, "state-label", value.label);
}

function updateBadge(node) {
  const value = presenceFor(node.dataset.presenceBadge);
  setData(node, "presence", value.state || "unavailable");
  if (value.available && value.badge) {
    setAttr(node, "state", value.badge);
    removeAttr(node, "tone");
  } else {
    removeAttr(node, "state");
    setAttr(node, "tone", "neutral");
  }
  setAttr(node, "label", value.available ? value.label : "State unknown");
}

function updateRow(node) {
  const value = presenceFor(node.dataset.presenceBot);
  setData(node, "presence", value.state || "unavailable");
  const word = value.available ? value.label : "State unknown";
  if (node.dataset.presenceAria === "assistant") {
    setAttr(node, "aria-label", `${node.dataset.presenceName || ""}, ${word}`);
  } else if (node.dataset.presenceAria === "chat") {
    setAttr(
      node,
      "aria-label",
      `${node.dataset.chatTitle || ""}, ${node.dataset.assistantName || ""}, ${word}`,
    );
  }
}

function updateMarkSlot(node) {
  const html = markInner(node.dataset.presenceMarkSlot);
  if (node.innerHTML !== html) node.innerHTML = html;
}

export function applyPresenceDom(root = document) {
  if (!root) return;
  root.querySelectorAll("[data-presence-avatar]").forEach(updateAvatar);
  root.querySelectorAll("[data-presence-badge]").forEach(updateBadge);
  root.querySelectorAll("[data-presence-mark-slot]").forEach(updateMarkSlot);
  root.querySelectorAll("[data-presence-bot]").forEach(updateRow);
}
