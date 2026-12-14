import { escapeHtml } from "../util.js";

const THEMES = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

export function renderSettings(info, daemon, choice) {
  const buttons = THEMES.map(
    ([value, label]) =>
      `<button class="segment" type="button" data-theme-choice="${value}" aria-pressed="${choice === value}">${label}</button>`,
  ).join("");
  return `<div class="settings-view">
    <h1 class="view-title" tabindex="-1">Appearance</h1>
    <p class="view-subtitle">How Hutch looks on this computer. Your phone has its own Appearance setting.</p>
    <hutch-panel>
      <span slot="header" class="panel-title">Colour</span>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Theme</span><span class="setting-note">System matches your computer and changes when it does, even in the middle of a job.</span></div>
        <div class="segmented" role="group" aria-label="Theme">${buttons}</div>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">About this build</span>
      <div class="limit-row"><span>Version</span><span>${escapeHtml(info?.version || "0.1.0")}</span></div>
      <div class="limit-row"><span>App data</span><span class="mono">${escapeHtml(info?.app_data || "")}</span></div>
      <div class="limit-row"><span>Preview data</span><span>Chats, Activity, Feed, Files, assistants and routines are fixtures in this build. Engine state and spend are live from the transcript store.</span></div>
      <div class="limit-row"><span>Fixtures</span><span class="mono">${escapeHtml(info?.fixtures || "")}</span></div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Design gallery</span><span class="setting-note">The S2.1 component gallery, in the current mode.</span></div>
        <a class="row-action" href="#/gallery">Open the gallery</a>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Engine</span>
      <div class="limit-row"><span>State</span><span data-engine-word>${escapeHtml(daemon?.word || "Engine stopped")}</span></div>
      <div class="limit-row"><span>Detail</span><span>${escapeHtml(daemon?.detail || "")}</span></div>
      <div class="limit-row"><span>Log</span><span class="mono">${escapeHtml(daemon?.log_path || "not recorded")}</span></div>
      <p class="view-note">Engine control arrives with the daemon service. This build reports state only.</p>
    </hutch-panel>
    <p class="view-note">The rest of Settings arrives with S2.8.</p>
  </div>`;
}
