import { escapeHtml } from "../util.js";
import { PLATFORMS, encoderNote, groupAccounts } from "../settings-creator-model.js";
import { platformCardHtml } from "./settings-creator-cards.js";

const e = escapeHtml;

const PLATFORM_LABELS = {
  youtube: "YouTube",
  instagram: "Instagram",
  tiktok: "TikTok",
  x: "X",
  linkedin: "LinkedIn",
  bluesky: "Bluesky",
};

const HEALTH_META = {
  valid: ["success", "Connected"],
  expiring: ["warning", "Token expiring"],
  expired: ["error", "Needs reconnect"],
  reauth_required: ["error", "Needs reconnect"],
  not_stored: ["neutral", "Not stored"],
};

const MISSED_OPTIONS = [
  ["prompt", "Prompt before publishing"],
  ["grace_window", "Publish within 15-min grace window"],
  ["skip", "Skip missed slot"],
];

const HW_OPTIONS = [
  ["auto", "Auto (GPU with CPU fallback)"],
  ["cpu", "CPU only"],
  ["nvenc", "NVIDIA NVENC"],
  ["vaapi", "Linux VAAPI"],
  ["qsv", "Intel QuickSync (QSV)"],
  ["videotoolbox", "Apple VideoToolbox"],
];

function extraRow(account) {
  const [tone, status] = HEALTH_META[account.expiry_state || "not_stored"] || HEALTH_META.not_stored;
  const name = PLATFORM_LABELS[account.platform] || account.platform;
  const only = ["youtube", "instagram", "tiktok"].includes(account.platform) ? "" : " · dry-run only";
  const handle = account.handle || account.label || account.account_id;
  return `<div class="studio-account" data-creator-account="${e(account.account_id)}">
    <span class="studio-dot" data-tone="${tone}"></span>
    <span class="studio-account-main">
      <span class="studio-account-platform">${e(name)}${e(only)}</span>
      <span class="studio-account-detail">${e(handle)}</span>
    </span>
    <hutch-badge tone="${tone}" label="${e(status)}"></hutch-badge>
    <hutch-button kind="secondary" size="sm" data-creator-account-refresh="${e(account.account_id)}">Refresh</hutch-button>
    <hutch-button kind="danger" size="sm" data-creator-account-disconnect="${e(account.account_id)}">Disconnect</hutch-button>
  </div>`;
}

function loadErrors(errors = {}) {
  const labels = { accounts: "social accounts", apps: "OAuth apps", staging: "media staging", settings: "publishing defaults" };
  return Object.entries(errors)
    .filter(([key]) => labels[key])
    .map(([key, message]) => `<p class="settings-status error" role="alert">Can't load ${labels[key]}: ${e(message)}</p>`)
    .join("");
}

function options(list, selected) {
  return list
    .map(([val, label]) => `<option value="${val}"${val === selected ? " selected" : ""}>${e(label)}</option>`)
    .join("");
}

function safetyPanel(creatorPrefs, caps) {
  const requireApproval = creatorPrefs.require_approval !== false;
  return `<hutch-panel>
    <span slot="header" class="panel-title">Safety rules &amp; hardware encoding</span>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Require approval before posting</span>
        <span class="setting-note">Standing rules cannot auto-approve publishing (ActionClass::Send). Every schedule edit resets approval.</span>
      </div>
      <button type="button" class="toggle" role="switch" aria-checked="${requireApproval}" data-pref-toggle="creator.require_approval" aria-label="Require approval before posting"></button>
    </div>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Missed-schedule behavior</span>
        <span class="setting-note">What Routines should do when an approved slot passes while Hutch is offline.</span>
      </div>
      <select class="settings-select" data-pref-input="creator.missed_schedule" aria-label="Missed-schedule behavior">${options(MISSED_OPTIONS, creatorPrefs.missed_schedule || "prompt")}</select>
    </div>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Hardware encoding preference</span>
        <span class="setting-note">${e(encoderNote(caps))}</span>
      </div>
      <select class="settings-select" data-pref-input="creator.hw_encoding" aria-label="Hardware encoding preference">${options(HW_OPTIONS, creatorPrefs.hw_encoding || "auto")}</select>
    </div>
  </hutch-panel>`;
}

/**
 * Settings > Creator & Social (Figma Desktop / 28b): a card per platform with
 * OAuth connect, token health and the platform's extras, other accounts, and
 * the safety and hardware encoding defaults.
 */
export function renderCreatorTab(extras = {}, prefs = {}, ui = {}) {
  const creator = extras?.creator || {};
  const accounts = Array.isArray(creator.accounts) ? creator.accounts : [];
  const { byPlatform, extras: others } = groupAccounts(accounts);
  const apps = Object.fromEntries((creator.apps || []).map((app) => [app.platform, app]));
  const attempts = ui?.creator?.attempts || {};
  const nowMs = Date.now();
  const cards = PLATFORMS.map((platform) =>
    platformCardHtml(platform, {
      account: byPlatform[platform],
      app: apps[platform],
      attempt: attempts[platform],
      staging: creator.staging,
      settings: creator.settings,
      ui: ui?.creator || {},
      nowMs,
    }),
  ).join("");
  const otherPanel = others.length
    ? `<hutch-panel><span slot="header" class="panel-title">Other accounts</span>${others.map(extraRow).join("")}</hutch-panel>`
    : "";
  const text = ui?.creator?.notice || "";
  const notice = `<p class="settings-notice" role="status" data-creator-settings-notice${text ? "" : " hidden"}>${e(text)}</p>`;
  return `<div class="creator-settings" data-creator-settings>
    <div class="cs-page-head">
      <p class="settings-hint">Connect YouTube, Instagram and TikTok with OAuth, check token health, stage Instagram media and set publishing defaults. Tokens and secrets stay in the OS keychain and are never shown here.</p>
      <hutch-button kind="primary" size="sm" data-creator-account-connect>Connect account</hutch-button>
    </div>
    ${loadErrors(creator.errors)}
    ${notice}
    ${cards}
    ${otherPanel}
    ${safetyPanel(prefs?.creator || {}, creator.capabilities || {})}
  </div>`;
}
