// Pure helpers for Settings > Creator & Social: which account backs each
// platform card, how healthy its tokens are, and what the staging card says.

export const PLATFORMS = ["youtube", "instagram", "tiktok"];

const SECOND = 1000;
const DAY = 86_400;

// How long a fresh token of each kind lasts, to draw the meters. The account
// record keeps expiry times only, so the meter shows time left over this span.
const NOMINAL = {
  youtube: { access: 3600, refresh: 180 * DAY },
  instagram: { access: 60 * DAY, refresh: null },
  tiktok: { access: DAY, refresh: 365 * DAY },
};
const AUTO_REFRESH = new Set(["youtube", "tiktok"]);
const INSTAGRAM_WARN_SECONDS = 7 * DAY;
const REFRESH_WARN_SECONDS = 14 * DAY;

export function formatRemaining(ms) {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "under a minute";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${hours} h`;
  const days = Math.floor(hours / 24);
  return `${days} day${days === 1 ? "" : "s"}`;
}

export function groupAccounts(accounts) {
  const byPlatform = Object.fromEntries(PLATFORMS.map((p) => [p, null]));
  const extras = [];
  for (const account of accounts || []) {
    if (PLATFORMS.includes(account.platform) && !byPlatform[account.platform]) byPlatform[account.platform] = account;
    else extras.push(account);
  }
  return { byPlatform, extras };
}

function secondsLeft(iso, nowMs) {
  const at = Date.parse(iso || "");
  return Number.isFinite(at) ? Math.round((at - nowMs) / SECOND) : null;
}

const clamp = (value) => Math.max(0, Math.min(1, value));

/** The state the card shows: the daemon's, plus an early warning for Instagram's two-month tokens. */
export function effectiveExpiry(account, nowMs = Date.now()) {
  const state = account?.expiry_state || "not_stored";
  if (state !== "valid" || account.platform !== "instagram") return state;
  const left = secondsLeft(account.access_expires_at, nowMs);
  return left !== null && left <= INSTAGRAM_WARN_SECONDS ? "expiring" : state;
}

const TONES = { valid: "success", expiring: "warning", expired: "error", reauth_required: "error" };

function accessMeter(account, nowMs) {
  const state = effectiveExpiry(account, nowMs);
  const left = secondsLeft(account.access_expires_at, nowMs);
  if (state === "reauth_required") return { label: "sign in again to continue", fraction: 0, tone: "error" };
  if (left === null) return { label: "no expiry recorded", fraction: 1, tone: "neutral" };
  if (left <= 0) return { label: "expired", fraction: 0, tone: "error" };
  const nominal = NOMINAL[account.platform]?.access;
  const auto = AUTO_REFRESH.has(account.platform) ? " · auto-refresh" : "";
  return {
    label: `expires in ${formatRemaining(left * SECOND)}${auto}`,
    fraction: nominal ? clamp(left / nominal) : 1,
    tone: TONES[state] || "neutral",
  };
}

function refreshMeter(account, nowMs) {
  const left = secondsLeft(account.refresh_expires_at, nowMs);
  if (left === null) {
    return { label: account.platform === "instagram" ? "refreshes in place" : "no expiry recorded", fraction: 1, tone: "neutral" };
  }
  if (left <= 0) return { label: "expired", fraction: 0, tone: "error" };
  const nominal = NOMINAL[account.platform]?.refresh;
  return {
    label: `${formatRemaining(left * SECOND)} left`,
    fraction: nominal ? clamp(left / nominal) : 1,
    tone: left <= REFRESH_WARN_SECONDS ? "warning" : "success",
  };
}

/** Meters for the two tokens, or null when no token is stored. */
export function tokenHealth(account, nowMs = Date.now()) {
  if (!account || account.token_present === false || account.expiry_state === "not_stored") return null;
  return { access: accessMeter(account, nowMs), refresh: refreshMeter(account, nowMs) };
}

const STATUS = {
  valid: { key: "connected", tone: "success", label: "Connected" },
  expiring: { key: "expiring", tone: "warning", label: "Token expiring" },
  expired: { key: "reconnect", tone: "error", label: "Needs reconnect" },
  reauth_required: { key: "reconnect", tone: "error", label: "Needs reconnect" },
  not_stored: { key: "reconnect", tone: "error", label: "Needs reconnect" },
};

/** Header status for a platform card; an open sign-in attempt wins over the stored account. */
export function connectionStatus(account, attempt, nowMs = Date.now()) {
  if (attempt?.status === "pending") return { key: "connecting", tone: "primary", label: "Waiting for browser" };
  if (attempt?.status === "exchanging") return { key: "connecting", tone: "primary", label: "Finishing sign-in" };
  if (!account) return { key: "none", tone: "neutral", label: "Not connected" };
  return STATUS[effectiveExpiry(account, nowMs)] || STATUS.not_stored;
}

function clockUtc(iso) {
  const match = /T(\d{2}:\d{2})/.exec(iso || "");
  return match ? `${match[1]} UTC` : "";
}

/** Status chips under the staging fields: where the key lives and the last test. */
export function stagingChips(view) {
  if (!view?.configured) return [];
  const masked = view.access_key_id_masked ? ` · ${view.access_key_id_masked}` : "";
  const key = view.key_present
    ? { tone: "success", text: `access key in OS keychain${masked}` }
    : { tone: "error", text: "access key missing" };
  const test = view.last_test;
  if (!test) return [key, { tone: "neutral", text: "not tested yet" }];
  const text = test.ok ? `last test: ok · ${clockUtc(test.at)}` : `last test: failed · ${test.message || "no detail"}`;
  return [key, { tone: test.ok ? "success" : "error", text }];
}

const ENCODER_NAMES = { nvenc: "NVENC (NVIDIA)", qsv: "Quick Sync (Intel)", vaapi: "VAAPI", amf: "AMF (AMD)", videotoolbox: "VideoToolbox" };

// `GET /v1/media/capabilities` lists the hardware encoder families compiled into
// the pinned FFmpeg as `hardware_candidates`. They are only confirmed usable when
// a render starts, so the note says "detected", not "available".
export function encoderNote(caps) {
  const list = Array.isArray(caps?.hardware_candidates) ? caps.hardware_candidates : [];
  if (!list.length) return "Detected encoders: CPU fallback only. Videos use verified CPU encoding.";
  const names = list.map((id) => ENCODER_NAMES[id] || id).join(", ");
  return `Detected encoders: ${names} (checked when a render starts). Falls back to verified CPU encoding if unavailable.`;
}
