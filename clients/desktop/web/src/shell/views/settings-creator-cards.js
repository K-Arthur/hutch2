import { escapeHtml } from "../util.js";
import { connectionStatus, tokenHealth } from "../settings-creator-model.js";
import { stagingCardHtml } from "./settings-creator-staging.js";

const e = escapeHtml;
const NAMES = { youtube: "YouTube", instagram: "Instagram", tiktok: "TikTok" };
const MONOGRAMS = { youtube: "YT", instagram: "IG", tiktok: "TT" };

function shortId(id) {
  const text = String(id || "");
  return text.length > 10 ? `${text.slice(0, 4)}…${text.slice(-3)}` : text;
}

function subline(account) {
  if (!account) return "No account connected";
  const parts = [account.handle || account.label, account.external_account_id && shortId(account.external_account_id)];
  return parts.filter(Boolean).join(" · ") || account.account_id;
}

function actionsHtml(platform, account, status) {
  const id = account ? e(account.account_id) : "";
  const connect = (label) =>
    `<hutch-button kind="primary" size="sm" data-creator-connect="${platform}">${label}</hutch-button>`;
  const refresh = (kind, label) =>
    `<hutch-button kind="${kind}" size="sm" data-creator-account-refresh="${id}">${label}</hutch-button>`;
  const disconnect = account
    ? `<hutch-button kind="danger" size="sm" data-creator-account-disconnect="${id}">Disconnect</hutch-button>`
    : "";
  if (status.key === "connecting") return "";
  if (status.key === "none") return connect("Connect");
  if (status.key === "reconnect") return `${connect("Reconnect")}${disconnect}`;
  if (status.key === "expiring") return `${refresh("primary", "Refresh token")}${disconnect}`;
  return `${refresh("secondary", "Refresh")}${disconnect}`;
}

function meterHtml(title, meter) {
  return `<div class="cs-meter" data-tone="${meter.tone}">
    <div class="cs-meter-head"><span class="studio-overline">${title}</span><span class="cs-meter-label">${e(meter.label)}</span></div>
    <div class="cs-meter-track" role="img" aria-label="${e(`${title.toLowerCase()} ${meter.label}`)}"><span style="width:${Math.round(meter.fraction * 100)}%"></span></div>
  </div>`;
}

function healthHtml(account, nowMs) {
  const health = tokenHealth(account, nowMs);
  if (!health) return "";
  return `<div class="cs-health">${meterHtml("ACCESS TOKEN", health.access)}${meterHtml("REFRESH TOKEN", health.refresh)}</div>`;
}

function minutesSeconds(total) {
  const secs = Math.max(0, Math.round(Number(total) || 0));
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}

const isOpen = (attempt) => ["pending", "exchanging"].includes(attempt?.status);

/** Contents of the "waiting for your browser" banner; repainted in place while polling. */
export function connectingInnerHtml(platform, attempt) {
  const finishing = attempt.status === "exchanging";
  const host = String(attempt.redirect_uri || "").replace(/^https?:\/\//, "").replace(/\/callback$/, "");
  const link = attempt.browser_opened === false && attempt.authorize_url
    ? `<p class="cs-note">Your browser did not open on its own. <button type="button" class="creator-link-btn" data-creator-copy-link="${platform}">Copy the sign-in link</button> and open it in a browser on this computer.</p>`
    : "";
  return `<div class="cs-connecting" role="status">
    <span class="cs-dot" aria-hidden="true"></span>
    <span>${finishing ? "Finishing sign-in" : "Waiting for approval in your browser"}</span>
    <span class="studio-mono">${e(host)} · times out in ${minutesSeconds(attempt.seconds_left)}</span>
    ${finishing ? "" : `<hutch-button kind="secondary" size="sm" data-creator-connect-cancel="${platform}">Cancel</hutch-button>`}
  </div>${link}`;
}

export function connectingHtml(platform, attempt) {
  if (!isOpen(attempt)) return "";
  return `<div class="cs-connect" data-creator-attempt="${platform}">${connectingInnerHtml(platform, attempt)}</div>`;
}

function appRowHtml(platform, app) {
  const configured = Boolean(app?.configured);
  const uri = app?.redirect_uri || "http://127.0.0.1:<port>/callback";
  const chip = configured
    ? `<span class="cs-chip" data-tone="success">secret in OS keychain</span>`
    : `<span class="cs-chip" data-tone="warning">needed to connect</span>`;
  return `<div class="cs-app-row">
    <div><span class="studio-overline">OAUTH APP</span><div class="cs-app-id"><span>Client ID</span><strong class="studio-mono">${configured ? e(app.client_id_masked || "••••") : "Not set"}</strong></div></div>
    <div><span class="studio-overline">REDIRECT</span><div class="studio-mono cs-redirect">${e(uri)}</div></div>
    ${chip}
    <hutch-button kind="secondary" size="sm" data-creator-edit-app="${platform}">${configured ? "Edit credentials" : "Add credentials"}</hutch-button>
  </div>`;
}

function tiktokExtras(settings) {
  const on = settings?.tiktok_inbox_default !== false;
  return `<div class="cs-toggle-row">
    <div><strong>Send new TikTok posts to Inbox Draft</strong>
      <span>Recommended. The video lands in your TikTok inbox and you publish it in the app. Direct Post stays opt-in per item.</span></div>
    <button type="button" class="toggle" role="switch" aria-checked="${on}" data-creator-setting="tiktok_inbox_default" aria-label="Send new TikTok posts to Inbox Draft"></button>
  </div>`;
}

function extrasHtml(platform, ctx) {
  if (platform === "youtube") {
    return `<div class="cs-quota"><span class="studio-overline">API QUOTA</span><span>A video upload costs 1,600 of 10,000 daily units. Unaudited API projects publish as private.</span></div>`;
  }
  if (platform === "instagram") return stagingCardHtml(ctx.staging, ctx.ui);
  return ctx.settings ? tiktokExtras(ctx.settings) : "";
}

/**
 * One platform card (Figma Settings 28b): connection header, token health, the
 * OAuth app, and the platform's own extras.
 * `ctx` is { account, app, attempt, staging, settings, ui, nowMs }.
 */
export function platformCardHtml(platform, ctx) {
  const status = connectionStatus(ctx.account, ctx.attempt, ctx.nowMs);
  const banner = connectingHtml(platform, ctx.attempt);
  return `<section class="cs-card" data-platform-card="${platform}" data-status="${status.key}">
    <header class="cs-head">
      <span class="cs-avatar" aria-hidden="true">${MONOGRAMS[platform]}</span>
      <div class="cs-id"><strong>${NAMES[platform]}</strong><span class="studio-mono">${e(subline(ctx.account))}</span></div>
      <hutch-badge tone="${status.tone}" label="${e(status.label)}"></hutch-badge>
      <div class="cs-actions">${actionsHtml(platform, ctx.account, status)}</div>
    </header>
    ${healthHtml(ctx.account, ctx.nowMs)}
    ${banner}
    ${appRowHtml(platform, ctx.app)}
    ${extrasHtml(platform, ctx)}
  </section>`;
}
