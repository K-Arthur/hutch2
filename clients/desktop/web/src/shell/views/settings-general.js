import { escapeHtml } from "../util.js";

const THEMES = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

const CONTRAST_OPTIONS = [
  ["system", "System"],
  ["standard", "Standard"],
  ["more", "More"],
];

const TEXT_SIZES = [
  ["small", "Small"],
  ["default", "Default"],
  ["large", "Large"],
];

const DENSITIES = [
  ["comfortable", "Comfortable"],
  ["compact", "Compact"],
];

const MOTIONS = [
  ["system", "System"],
  ["reduced", "Reduced"],
  ["full", "Full"],
];

function toggleRow(path, label, note, checked, { disabled = false } = {}) {
  return `<div class="setting-row">
    <div class="setting-copy">
      <span class="setting-name">${escapeHtml(label)}</span>
      <span class="setting-note">${escapeHtml(note)}</span>
    </div>
    <button type="button" class="toggle" role="switch" aria-checked="${checked ? "true" : "false"}"
      data-pref-toggle="${escapeHtml(path)}"${disabled ? " disabled" : ""}></button>
  </div>`;
}

function segmentedAppearance(field, label, note, current, options, extraNote = "") {
  const buttons = options
    .map(([value, title]) => `<button class="segment" type="button" data-appearance-field="${escapeHtml(field)}" data-appearance-value="${escapeHtml(value)}" aria-pressed="${current === value}">${escapeHtml(title)}</button>`)
    .join("");
  return `<div class="setting-row">
    <div class="setting-copy">
      <span class="setting-name">${escapeHtml(label)}</span>
      <span class="setting-note">${escapeHtml(note)}</span>
      ${extraNote}
    </div>
    <div class="segmented" role="group" aria-label="${escapeHtml(label)}">${buttons}</div>
  </div>`;
}

function panel(title, body, extra = "") {
  return `<hutch-panel><span slot="header" class="panel-title">${escapeHtml(title)}</span>${extra}${body}</hutch-panel>`;
}

export function renderGeneralTab(prefs, shortcutsCount, info, daemon) {
  const g = prefs?.general || {};
  const onboarding = info?.onboarding || {};
  const setupWord = onboarding.completed
    ? "Complete"
    : onboarding.skipped
      ? "Skipped — runs are not connected"
      : "Not finished";

  const startup = `${toggleRow("general.open_at_login", "Open Hutch when you log in", "So routines and the morning brief run on time.", Boolean(g.open_at_login))}
    ${toggleRow("general.keep_running_on_close", "Keep running when the window is closed", "Hutch keeps routines and channel replies alive in the background. Quit to stop everything.", g.keep_running_on_close !== false)}`;
  // No update channel exists yet, so there is nothing to toggle or check.
  const updates = `<div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Updates are manual</span>
        <span class="setting-note">This build has no update channel. Install a new version yourself when one is released.</span>
      </div>
    </div>`;
  const shortcuts = `<div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Keyboard shortcuts</span>
        <span class="setting-note">${Number(shortcutsCount || 0)} shortcuts configured, including safety-gated approval keys.</span>
      </div>
      <hutch-button size="sm" variant="secondary" data-action="open-shortcuts">See all</hutch-button>
    </div>`;

  return `<header class="settings-tab-head">
      <h1 class="view-title" tabindex="-1">General</h1>
      <p class="view-subtitle">How Hutch starts and updates. Nothing here changes what assistants may do.</p>
    </header>
    ${panel("Start-up", startup)}
    ${panel("Updates", updates)}
    ${panel("Shortcuts", shortcuts)}
    <p class="settings-tab-note">Language follows your computer: English. Appearance and behaviour choices stay on this computer.</p>
    ${panel("Setup", `<div class="limit-row"><span>State</span><span data-setup-setting-state>${escapeHtml(setupWord)}</span></div>
      <div class="limit-row"><span>AI service</span><span>${escapeHtml(onboarding.provider || "not connected")}</span></div>
      <div class="limit-row"><span>Workspace</span><span class="mono">${escapeHtml(onboarding.workspace || "not chosen")}</span></div>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">${onboarding.completed ? "Setup is complete" : "Finish the first-run path"}</span>
          <span class="setting-note">${onboarding.completed ? "Provider, workspace, permissions, and safety check are stored in this app data." : "Connect a provider, choose a workspace, and run your safety check."}</span>
        </div>
        <a class="row-action" href="#/onboarding" data-setup-setting-link>${onboarding.completed ? "Review setup" : "Finish setup"}</a>
      </div>`)}
    ${panel("Engine & build", `<div class="limit-row"><span>Version</span><span>${escapeHtml(info?.version || "0.1.0")}</span></div>
      <div class="limit-row"><span>Data source</span><span>Live local stores &amp; engine</span></div>
      <div class="limit-row"><span>Engine state</span><span data-engine-word>${escapeHtml(daemon?.word || "Engine stopped")}</span></div>
      <div class="limit-row"><span>Detail</span><span data-engine-detail>${escapeHtml(daemon?.detail || "")}</span></div>
      <div class="limit-row"><span>Log</span><span class="mono" data-engine-log>${escapeHtml(daemon?.log_path || "not recorded")}</span></div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Design gallery</span><span class="setting-note">Inspect design system components in the current appearance.</span></div>
        <a class="row-action" href="#/gallery">Open gallery</a>
      </div>`)}`;
}

export function renderAppearanceTab(choice, prefs, screenReader = {}) {
  const a = prefs?.appearance || {};
  const detected = screenReader?.detected === true ||
    (screenReader?.choice === "auto" && screenReader?.enabled === true) ||
    ((a.screen_reader || "auto") === "auto" && screenReader?.enabled === true);
  const choiceValue = a.screen_reader || "auto";
  const resolved = choiceValue === "on" ? "on" : choiceValue === "off" ? "off" : detected ? "on" : "off";
  const autoLabel = `Auto (${detected ? "Active" : "Off"})`;
  const screenReaderNote = "Auto follows your computer's screen reader when it can tell. On adds cues and native browse mode; Off turns the extra cues off.";
  const screenReaderExtra = `<span class="setting-resolved" data-screen-reader-resolved="${resolved}" data-screen-reader-source="${escapeHtml(screenReader?.source || "none")}">${resolved === "on" ? "Resolved: On" : "Resolved: Off"}</span>`;
  const themeBtns = THEMES
    .map(([value, label]) => `<button class="segment" type="button" data-theme-choice="${value}" aria-pressed="${choice === value}">${label}</button>`)
    .join("");
  const colour = `<div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Theme</span>
        <span class="setting-note">System matches your computer and changes when it does, even in the middle of a job.</span>
      </div>
      <div class="segmented" role="group" aria-label="Theme">${themeBtns}</div>
    </div>
    ${segmentedAppearance("contrast", "Contrast", "Stronger borders and text. System follows increase contrast on your computer.", a.contrast || "system", CONTRAST_OPTIONS)}`;
  const textLayout = `${segmentedAppearance("text_size", "Text size", "Chats, Activity and Feed. Menus follow your computer.", a.text_size || "default", TEXT_SIZES)}
    ${segmentedAppearance("density", "Density", "Compact fits more rows in Activity, Feed and the sidebar.", a.density || "comfortable", DENSITIES)}`;
  const motion = segmentedAppearance(
    "motion",
    "Motion",
    "Reduced keeps faces still and swaps slides for fades. System follows your computer.",
    a.motion || "system",
    MOTIONS,
  );
  const screenReaderRow = segmentedAppearance(
    "screen_reader",
    "Screen reader",
    screenReaderNote,
    choiceValue,
    [
      ["auto", autoLabel],
      ["on", "On"],
      ["off", "Off"],
    ],
    screenReaderExtra,
  );
  return `<header class="settings-tab-head">
      <h1 class="view-title" tabindex="-1">Appearance</h1>
      <p class="view-subtitle">How Hutch looks on this computer. Your phone has its own Appearance setting.</p>
    </header>
    ${panel("Colour", colour)}
    ${panel("Text and layout", textLayout)}
    ${panel("Motion", motion)}
    ${panel("Screen reader", screenReaderRow)}
    <p class="settings-tab-note">Cues that show an assistant is working or waiting on you never go away. Reduced motion only stops them moving. These choices stay on this computer.</p>`;
}
