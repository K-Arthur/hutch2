import { escapeHtml } from "./util.js";
import { emptyState } from "./rows.js";
import { announcer } from "./announcer.js";

export function showError(error) {
  const outlet = document.getElementById("shell-main");
  const message = error?.message || String(error);
  if (!outlet) return;
  const node = document.createElement("p");
  node.className = "form-error";
  if (announcer.enabled()) {
    node.setAttribute("role", "status");
    announcer.assertive(message);
  } else {
    node.setAttribute("role", "alert");
  }
  node.textContent = message;
  outlet.prepend(node);
  window.setTimeout(() => node.remove(), 7000);
}

export function showRouteError(error) {
  const outlet = document.getElementById("shell-main");
  const message = error?.message || String(error);
  if (!outlet) return;
  outlet.innerHTML = `<div class="view-narrow">${emptyState("That screen could not load", message)}</div>`;
  if (announcer.enabled()) announcer.assertive(`That screen could not load. ${message}`);
}

export function renderFatal(message) {
  const outlet = document.getElementById("shell");
  if (!outlet) return;
  outlet.innerHTML = `<main class="fatal"><div class="fatal-card"><h1>Hutch could not open</h1><p>${escapeHtml(
    message,
  )}</p><p class="view-note">The design gallery is still available at <code>web/index.html</code>.</p></div></main>`;
}
