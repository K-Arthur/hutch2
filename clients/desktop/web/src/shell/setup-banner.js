import { escapeHtml } from "./util.js";

export function setupBanner(state) {
  if (state.route.name === "onboarding") return "";
  const onboarding = state.info?.onboarding;
  if (!onboarding || onboarding.completed) return "";
  const skipped = onboarding.skipped;
  return `<div class="setup-banner" data-setup-banner role="status">
    <div><strong>${skipped ? "Setup was skipped." : "Hutch isn't ready yet."}</strong> ${
      onboarding.connected
        ? "An AI service is connected, but setup isn't finished."
        : "Choose an AI service so Hutch can start work."
    }</div>
    <a class="row-action" href="#/onboarding">Finish setup</a>
  </div>`;
}

const CONNECTION_COPY = {
  connecting: {
    title: "Starting Hutch",
    detail: "Hutch is starting in the background and will be ready in a moment.",
  },
  disconnected: {
    title: "Hutch stopped answering",
    detail: "Hutch's background service isn't running, so nothing is being sent.",
  },
  error: {
    title: "Hutch couldn't start",
    detail: "Hutch's background service couldn't be reached. Fix the problem below, then try again.",
  },
};

export function connectionBanner(daemon) {
  const connection =
    daemon?.connection ||
    (daemon?.channel === false ? "disconnected" : daemon?.channel === true ? "connected" : "connecting");
  if (connection === "connected") return "";
  const copy = CONNECTION_COPY[connection] || CONNECTION_COPY.error;
  const detail = connection === "error" && daemon?.detail ? daemon.detail : copy.detail;
  const action =
    connection === "connecting"
      ? `<hutch-button kind="secondary" size="sm" disabled>Connecting…</hutch-button>`
      : `<hutch-button kind="secondary" size="sm" data-action="daemon-retry">Retry connection</hutch-button>`;
  const role = connection === "error" ? "alert" : "status";
  return `<div class="connection-banner" data-connection-banner data-connection="${escapeHtml(
    connection,
  )}" role="${role}">
    <div class="connection-main">
      <strong>${escapeHtml(copy.title)}</strong>
      <p>${escapeHtml(detail || copy.detail)}</p>
    </div>
    ${action}
  </div>`;
}
