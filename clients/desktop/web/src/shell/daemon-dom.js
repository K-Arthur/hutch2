import { applyPresenceDom } from "./presence.js";
import { updateSidebarPresenceBadge } from "./layout.js";
import { syncChatDaemon } from "./views/chat.js";

export function applyPresenceUpdate(state, root, renderStats) {
  renderStats.presence += 1;
  updateSidebarPresenceBadge(root, (state.presence?.approvals || []).length, state.folded);
  applyPresenceDom(document);
}

export function applyDaemonUpdate(state, view, renderStats) {
  const prior = state.daemon || {};
  state.daemon = view;
  renderStats.daemon += 1;
  if (JSON.stringify(prior) === JSON.stringify(view)) return;
  const daemonState = view.state || "stopped";
  const word = view.word || "Engine stopped";
  document.querySelectorAll("[data-engine-badge]").forEach((badge) => {
    if (badge.dataset.daemonState !== daemonState) badge.dataset.daemonState = daemonState;
    const label = badge.querySelector("[data-engine-word]");
    if (label && label.textContent !== word) label.textContent = word;
  });
  document.querySelectorAll("[data-engine-word]").forEach((node) => {
    if (node.closest("[data-engine-badge]")) return;
    if (node.textContent !== word) node.textContent = word;
  });
  document.querySelectorAll("[data-engine-detail]").forEach((node) => {
    const detail = view.detail || "";
    if (node.textContent !== detail) node.textContent = detail;
  });
  document.querySelectorAll("[data-engine-log]").forEach((node) => {
    const log = view.log_path || "not recorded";
    if (node.textContent !== log) node.textContent = log;
  });
  if (state.route.name === "chat") {
    syncChatDaemon(document.getElementById("shell-main"), state, view);
  }
}
