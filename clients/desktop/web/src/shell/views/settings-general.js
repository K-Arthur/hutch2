import { escapeHtml } from "../util.js";

const THEMES = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

const CONTRAST_OPTIONS = [
  ["system", "Match computer"],
  ["standard", "Standard"],
  ["more", "More contrast"],
];

const TEXT_SIZES = [
  ["small", "Smaller"],
  ["default", "Default"],
  ["large", "Larger"],
];

const DENSITIES = [
  ["comfortable", "Comfortable"],
  ["compact", "Compact"],
];

const MOTIONS = [
  ["system", "Match computer"],
  ["reduced", "Reduced"],
  ["full", "Full"],
];

function toggleRow(path, label, note, checked) {
  return `<div class="setting-row">
    <div class="setting-copy">
      <span class="setting-name">${escapeHtml(label)}</span>
      <span class="setting-note">${escapeHtml(note)}</span>
    </div>
    <button type="button" class="toggle" role="switch" aria-checked="${checked ? "true" : "false"}"
      data-pref-toggle="${escapeHtml(path)}"></button>
  </div>`;
}

function segmentedAppearance(field, label, note, current, options) {
  const buttons = options
    .map(([value, title]) => `<button class="segment" type="button" data-appearance-field="${escapeHtml(field)}" data-appearance-value="${escapeHtml(value)}" aria-pressed="${current === value}">${escapeHtml(title)}</button>`)
    .join("");
  return `<div class="setting-row">
    <div class="setting-copy">
      <span class="setting-name">${escapeHtml(label)}</span>
      <span class="setting-note">${escapeHtml(note)}</span>
    </div>
    <div class="segmented" role="group" aria-label="${escapeHtml(label)}">${buttons}</div>
  </div>`;
}

export function renderGeneralTab(prefs, shortcutsCount, info, daemon) {
  const g = prefs?.general || {};
  const onboarding = info?.onboarding || {};
  const setupWord = onboarding.completed
    ? "Complete"
    : onboarding.skipped
      ? "Skipped — runs are not connected"
      : "Not finished";
  const checkedAt = g.last_update_check ? `Last checked ${g.last_update_check}` : "Automatic checks on launch";

  return `<hutch-panel>
      <span slot="header" class="panel-title">App behavior</span>
      ${toggleRow("general.open_at_login", "Open Hutch when you log in", "Launch the tray and engine session at sign-in.", Boolean(g.open_at_login))}
      ${toggleRow("general.keep_running_on_close", "Keep assistants running when window closes", "Routines and channel replies keep running in the background (⌘W hides the window; ⌘Q quits).", g.keep_running_on_close !== false)}
      ${toggleRow("general.auto_updates", "Automatic updates", checkedAt, g.auto_updates !== false)}
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Keyboard shortcuts</span>
          <span class="setting-note">${Number(shortcutsCount || 0)} shortcuts configured, including safety-gated approval keys.</span>
        </div>
        <hutch-button size="sm" variant="secondary" data-action="open-shortcuts">See all</hutch-button>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Setup</span>
      <div class="limit-row"><span>State</span><span data-setup-setting-state>${escapeHtml(setupWord)}</span></div>
      <div class="limit-row"><span>Provider</span><span>${escapeHtml(onboarding.provider || "not connected")}</span></div>
      <div class="limit-row"><span>Workspace</span><span class="mono">${escapeHtml(onboarding.workspace || "not chosen")}</span></div>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">${onboarding.completed ? "Setup is complete" : "Finish the first-run path"}</span>
          <span class="setting-note">${onboarding.completed ? "Provider, workspace, permissions, and safety check are stored in this app data." : "Connect a provider, choose a workspace, and run your safety check."}</span>
        </div>
        <a class="row-action" href="#/onboarding" data-setup-setting-link>${onboarding.completed ? "Review setup" : "Finish setup"}</a>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Engine & build</span>
      <div class="limit-row"><span>Version</span><span>${escapeHtml(info?.version || "0.1.0")}</span></div>
      <div class="limit-row"><span>Data source</span><span>Live local stores &amp; engine</span></div>
      <div class="limit-row"><span>Engine state</span><span data-engine-word>${escapeHtml(daemon?.word || "Engine stopped")}</span></div>
      <div class="limit-row"><span>Detail</span><span>${escapeHtml(daemon?.detail || "")}</span></div>
      <div class="limit-row"><span>Log</span><span class="mono">${escapeHtml(daemon?.log_path || "not recorded")}</span></div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Design gallery</span><span class="setting-note">Inspect design system components in the current appearance.</span></div>
        <a class="row-action" href="#/gallery">Open gallery</a>
      </div>
    </hutch-panel>`;
}

export function renderAppearanceTab(choice, prefs) {
  const a = prefs?.appearance || {};
  const themeBtns = THEMES
    .map(([value, label]) => `<button class="segment" type="button" data-theme-choice="${value}" aria-pressed="${choice === value}">${label}</button>`)
    .join("");
  return `<hutch-panel>
    <span slot="header" class="panel-title">Appearance</span>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Theme</span>
        <span class="setting-note">System matches your computer and updates live even mid-run.</span>
      </div>
      <div class="segmented" role="group" aria-label="Theme">${themeBtns}</div>
    </div>
    ${segmentedAppearance("contrast", "Contrast", "Boosts control edges, dividers, and muted labels.", a.contrast || "system", CONTRAST_OPTIONS)}
    ${segmentedAppearance("text_size", "Text size", "Scales chat, lists, and settings prose cleanly.", a.text_size || "default", TEXT_SIZES)}
    ${segmentedAppearance("density", "Density", "Compact tightens padding in long lists and drawers.", a.density || "comfortable", DENSITIES)}
    ${segmentedAppearance("motion", "Motion", "Disable non-essential UI transitions.", a.motion || "system", MOTIONS)}
  </hutch-panel>`;
}
