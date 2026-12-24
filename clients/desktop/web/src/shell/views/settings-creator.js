import { escapeHtml } from "../util.js";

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
  expiring: ["warning", "Expiring soon"],
  expired: ["error", "Expired"],
  reauth_required: ["error", "Reconnect required"],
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

function accountRow(account) {
  const state = account.expiry_state || "not_stored";
  const [tone, status] = HEALTH_META[state] || HEALTH_META.not_stored;
  const expires = account.access_expires_at ? ` · expires ${String(account.access_expires_at).slice(0, 10)}` : "";
  const handle = account.handle || account.label || account.account_id;
  return `<div class="studio-account" data-creator-account="${escapeHtml(account.account_id)}">
    <span class="studio-dot" data-tone="${tone}"></span>
    <span class="studio-account-main">
      <span class="studio-account-platform">${escapeHtml(PLATFORM_LABELS[account.platform] || account.platform)}</span>
      <span class="studio-account-detail">${escapeHtml(handle)}${escapeHtml(expires)}</span>
    </span>
    <hutch-badge tone="${tone}" label="${escapeHtml(status)}"></hutch-badge>
    <hutch-button kind="secondary" size="sm" data-creator-account-refresh="${escapeHtml(account.account_id)}">Refresh</hutch-button>
    <hutch-button kind="danger" size="sm" data-creator-account-disconnect="${escapeHtml(account.account_id)}">Disconnect</hutch-button>
  </div>`;
}

/**
 * Settings > Creator & Social (Figma Desktop / 28): connected platforms, token
 * health checks, and default publishing safety / hardware encoding rules.
 */
export function renderCreatorTab(extras = {}, prefs = {}, ui = {}) {
  const creator = extras?.creator || {};
  const accounts = Array.isArray(creator.accounts) ? creator.accounts : [];
  const creatorPrefs = prefs?.creator || {};
  const requireApproval = creatorPrefs.require_approval !== false;
  const missed = creatorPrefs.missed_schedule || "prompt";
  const hw = creatorPrefs.hw_encoding || "auto";
  const caps = creator.capabilities || {};
  const hwList = Array.isArray(caps.hardware) && caps.hardware.length
    ? caps.hardware.join(", ")
    : "CPU fallback only";
  const notice = ui?.creator?.notice
    ? `<p class="settings-notice" role="status" data-creator-settings-notice>${escapeHtml(ui.creator.notice)}</p>`
    : "";
  const errText = creator.errors?.accounts
    ? `<p class="settings-status error" role="alert">Can't load social accounts: ${escapeHtml(creator.errors.accounts)}</p>`
    : "";

  const accountRows = accounts.length
    ? accounts.map(accountRow).join("")
    : '<p class="settings-hint">No connected social accounts yet. Supported platforms: YouTube, Instagram, TikTok, X, LinkedIn, Bluesky. Dry Run and Export Bundle work without credentials.</p>';

  const missedOpts = MISSED_OPTIONS.map(
    ([val, label]) => `<option value="${val}"${val === missed ? " selected" : ""}>${escapeHtml(label)}</option>`,
  ).join("");
  const hwOpts = HW_OPTIONS.map(
    ([val, label]) => `<option value="${val}"${val === hw ? " selected" : ""}>${escapeHtml(label)}</option>`,
  ).join("");

  return `<div class="creator-settings" data-creator-settings>
    <hutch-panel>
      <span slot="header" class="panel-title">Connected social accounts</span>
      ${errText}
      ${accountRows}
      <div class="settings-actions">
        <hutch-button kind="primary" size="sm" data-creator-account-connect>Connect account</hutch-button>
      </div>
      <p class="settings-hint">Tokens are stored only in the OS keychain via platform_tokens.* and are never displayed here.</p>
    </hutch-panel>
    <hutch-panel>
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
          <span class="setting-note">Choose how Routines handles an approved slot that passed while Hutch was offline.</span>
        </div>
        <select class="settings-select" data-pref-input="creator.missed_schedule" aria-label="Missed-schedule behavior">${missedOpts}</select>
      </div>
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Hardware encoding preference</span>
          <span class="setting-note">Detected encoders: ${escapeHtml(hwList)}. Falls back deterministically to verified CPU encoding if unavailable.</span>
        </div>
        <select class="settings-select" data-pref-input="creator.hw_encoding" aria-label="Hardware encoding preference">${hwOpts}</select>
      </div>
    </hutch-panel>
    ${notice}
  </div>`;
}
