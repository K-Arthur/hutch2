import { escapeHtml } from "./util.js";

export function setupBanner(state) {
  if (state.route.name === "onboarding") return "";
  const onboarding = state.info?.onboarding;
  if (!onboarding || onboarding.completed) return "";
  const skipped = onboarding.skipped;
  return `<div class="setup-banner" data-setup-banner role="status">
    <div><strong>${skipped ? "Setup was skipped." : "Setup is not finished."}</strong> ${
      onboarding.connected
        ? "A provider is connected, but the first-run path is not complete."
        : "No provider is connected, so runs cannot start."
    }</div>
    <a class="row-action" href="#/onboarding">Finish setup</a>
  </div>`;
}

const CONNECTION_COPY = {
  connecting: {
    title: "Connecting to the Hutch daemon",
    detail: "Starting the local daemon service and waiting for it to answer.",
  },
  disconnected: {
    title: "Hutch daemon disconnected",
    detail: "The local daemon service is not connected. Nothing is being sent to the engine.",
  },
  error: {
    title: "Hutch daemon connection failed",
    detail: "The local daemon service could not be reached. Fix the problem below, then retry.",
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
