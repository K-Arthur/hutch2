import { escapeHtml } from "../util.js";
import {
  renderDataLocation,
  renderDelete,
  renderExport,
  renderMemory,
  renderPermissions,
  renderProviders,
} from "../settings-sections.js";

const THEMES = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

function setupPanel(info) {
  const onboarding = info?.onboarding || {};
  const setupWord = onboarding.completed
    ? "Complete"
    : onboarding.skipped
      ? "Skipped — runs are not connected"
      : "Not finished";
  return `<hutch-panel>
    <span slot="header" class="panel-title">Setup</span>
    <div class="limit-row"><span>State</span><span data-setup-setting-state>${escapeHtml(setupWord)}</span></div>
    <div class="limit-row"><span>Provider</span><span>${escapeHtml(onboarding.provider || "not connected")}</span></div>
    <div class="limit-row"><span>Workspace</span><span class="mono">${escapeHtml(onboarding.workspace || "not chosen")}</span></div>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">${
        onboarding.completed ? "Setup is complete" : "Finish the first-run path"
      }</span><span class="setting-note">${
        onboarding.completed
          ? "Provider, workspace, permissions and the practice approval are recorded in this app data."
          : "Connect a provider, choose a workspace, meet the minimum permission set, and decide the practice approval. Nothing pretends to run until then."
      }</span></div>
      <a class="row-action" href="#/onboarding" data-setup-setting-link>${onboarding.completed ? "Review setup" : "Finish setup"}</a>
    </div>
  </hutch-panel>`;
}

function appearancePanel(choice) {
  const buttons = THEMES.map(
    ([value, label]) =>
      `<button class="segment" type="button" data-theme-choice="${value}" aria-pressed="${choice === value}">${label}</button>`,
  ).join("");
  return `<hutch-panel>
    <span slot="header" class="panel-title">Appearance</span>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Theme</span><span class="setting-note">System matches your computer and changes when it does, even in the middle of a job.</span></div>
      <div class="segmented" role="group" aria-label="Theme">${buttons}</div>
    </div>
  </hutch-panel>`;
}

function aboutPanel(info, settings) {
  const appData = settings?.data_location?.app_data || info?.app_data || "";
  return `<hutch-panel>
    <span slot="header" class="panel-title">About this build</span>
    <div class="limit-row"><span>Version</span><span>${escapeHtml(info?.version || "0.1.0")}</span></div>
    <div class="limit-row"><span>Preview data</span><span>Chats, Activity, Feed, Files, assistants and routines are fixtures in this build. Engine state, spend, settings, memory and exports are live from the local stores.</span></div>
    <div class="limit-row"><span>Fixtures</span><span class="mono">${escapeHtml(info?.fixtures || "")}</span></div>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Design gallery</span><span class="setting-note">The S2.1 component gallery, in the current mode.</span></div>
      <a class="row-action" href="#/gallery">Open the gallery</a>
    </div>
  </hutch-panel>`;
}

function enginePanel(daemon) {
  return `<hutch-panel>
    <span slot="header" class="panel-title">Engine</span>
    <div class="limit-row"><span>State</span><span data-engine-word>${escapeHtml(daemon?.word || "Engine stopped")}</span></div>
    <div class="limit-row"><span>Detail</span><span>${escapeHtml(daemon?.detail || "")}</span></div>
    <div class="limit-row"><span>Log</span><span class="mono">${escapeHtml(daemon?.log_path || "not recorded")}</span></div>
    <p class="view-note">Restart and Stop are available from the top-right menu when the engine service is connected.</p>
  </hutch-panel>`;
}

export function renderSettings(info, daemon, choice, settings = null, ui = {}, error = "") {
  return `<div class="settings-view" data-settings-view data-settings-available="${
    error || !settings ? "false" : "true"
  }" data-keychain-service="${escapeHtml(settings?.keychain_service || "")}" data-export-root="${escapeHtml(
    settings?.export_root || "",
  )}" data-delete-confirmation="${escapeHtml(settings?.delete_confirmation || "DELETE EVERYTHING")}">
    <h1 class="view-title" tabindex="-1">Settings</h1>
    <p class="view-subtitle">Provider keys, data location, export, delete, the permission list, memory, appearance and setup on this computer.</p>
    ${
      error || !settings
        ? `<div class="empty" data-settings-error><h2>Settings could not be read</h2><p>${escapeHtml(
            error || "The settings store is unavailable.",
          )}</p></div>`
        : `${renderProviders(settings, ui)}
          ${renderDataLocation(settings)}
          ${renderExport(settings, ui)}
          ${renderDelete(settings, ui)}
          ${renderPermissions()}
          ${renderMemory(settings)}
          ${setupPanel(info)}
          ${appearancePanel(choice)}
          ${aboutPanel(info, settings)}
          ${enginePanel(daemon)}`
    }
  </div>`;
}
