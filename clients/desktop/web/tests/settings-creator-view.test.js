import test from "node:test";
import assert from "node:assert/strict";

import { renderCreatorTab } from "../src/shell/views/settings-creator.js";

const NOW = Date.now();
const iso = (seconds) => new Date(NOW + seconds * 1000).toISOString().replace(/\.\d{3}Z$/, "Z");

const APPS = [
  { platform: "youtube", label: "YouTube", configured: true, client_id_masked: "8471…3f2a", redirect_port: null, redirect_uri: "http://127.0.0.1:<port>/callback" },
  { platform: "instagram", label: "Instagram", configured: true, client_id_masked: "1234…9f2a", redirect_port: 47813, redirect_uri: "http://127.0.0.1:47813/callback" },
  { platform: "tiktok", label: "TikTok", configured: false, client_id_masked: null, redirect_port: null, redirect_uri: "http://127.0.0.1:<port>/callback" },
];

function render(creator = {}, ui = {}, prefs = {}) {
  return renderCreatorTab({ creator: { accounts: [], apps: APPS, capabilities: { hardware_candidates: [] }, ...creator } }, prefs, ui);
}

test("each of YouTube, Instagram and TikTok gets its own card with Connect when nothing is stored", () => {
  const html = render();
  for (const p of ["youtube", "instagram", "tiktok"]) {
    assert.match(html, new RegExp(`data-platform-card="${p}" data-status="none"`), p);
    assert.match(html, new RegExp(`data-creator-connect="${p}">Connect<`), p);
  }
  assert.match(html, /Not connected/);
  assert.match(html, /data-creator-account-connect>Connect account</);
});

test("a connected account shows its handle, token meters and Refresh and Disconnect", () => {
  const html = render({
    accounts: [{
      account_id: "yt_1", platform: "youtube", handle: "@hutchstudio", external_account_id: "UC4f0000000a91",
      expiry_state: "valid", token_present: true, access_expires_at: iso(54 * 60), refresh_expires_at: iso(59 * 86_400),
    }],
  });
  assert.match(html, /@hutchstudio · UC4f…a91/);
  assert.match(html, /data-status="connected"/);
  assert.match(html, /ACCESS TOKEN/);
  assert.match(html, /expires in 5\d min · auto-refresh/);
  assert.match(html, /REFRESH TOKEN/);
  assert.match(html, /59 days left|58 days left/);
  assert.match(html, /data-creator-account-refresh="yt_1">Refresh</);
  assert.match(html, /data-creator-account-disconnect="yt_1">Disconnect</);
  assert.match(html, /1,600 of 10,000 daily units/);
});

test("an expiring token offers Refresh token and a dead token offers Reconnect", () => {
  const expiring = render({ accounts: [{ account_id: "ig_1", platform: "instagram", expiry_state: "expiring", token_present: true, access_expires_at: iso(2 * 86_400) }] });
  assert.match(expiring, /data-status="expiring"/);
  assert.match(expiring, /data-creator-account-refresh="ig_1">Refresh token</);
  assert.match(expiring, /refreshes in place/);
  const dead = render({ accounts: [{ account_id: "tt_1", platform: "tiktok", expiry_state: "reauth_required", token_present: true }] });
  assert.match(dead, /data-status="reconnect"/);
  assert.match(dead, /data-creator-connect="tiktok">Reconnect</);
  assert.match(dead, /data-creator-account-disconnect="tt_1"/);
});

test("the OAuth app row shows the masked id, redirect and where the secret lives, never the secret", () => {
  const html = render();
  assert.match(html, /8471…3f2a/);
  assert.match(html, /secret in OS keychain/);
  assert.match(html, /http:\/\/127\.0\.0\.1:47813\/callback/);
  assert.match(html, /data-creator-edit-app="youtube">Edit credentials</);
  assert.match(html, /data-creator-edit-app="tiktok">Add credentials</);
  assert.match(html, /needed to connect/);
  assert.doesNotMatch(html, /client_secret|access_token/);
});

test("an open sign-in shows the waiting banner with a countdown and Cancel", () => {
  const html = render({}, { creator: { attempts: { tiktok: { attempt_id: "a1", status: "pending", redirect_uri: "http://127.0.0.1:49152/callback", seconds_left: 272 } } } });
  assert.match(html, /data-status="connecting"/);
  assert.match(html, /Waiting for browser/);
  assert.match(html, /data-creator-attempt="tiktok"/);
  assert.match(html, /Waiting for approval in your browser/);
  assert.match(html, /127\.0\.0\.1:49152 · times out in 4:32/);
  assert.match(html, /data-creator-connect-cancel="tiktok"/);
  assert.doesNotMatch(html, /data-creator-connect="tiktok"/);
});

test("when the browser could not be opened the card offers the sign-in link", () => {
  const html = render({}, { creator: { attempts: { youtube: { attempt_id: "a2", status: "pending", seconds_left: 100, browser_opened: false, authorize_url: "https://accounts.example/auth" } } } });
  assert.match(html, /data-creator-copy-link="youtube"/);
  assert.doesNotMatch(html, /accounts\.example/, "the link itself is not printed on the page");
});

test("Instagram staging defaults to Export bundle and shows the bucket form once configured", () => {
  const none = render();
  assert.match(none, /INSTAGRAM MEDIA STAGING/);
  assert.match(none, /aria-checked="true"[^>]*data-creator-staging-tier="export"/);
  assert.match(none, /you upload the media yourself/);
  const staging = {
    tier: "s3", configured: true, key_present: true, endpoint: "https://acct.r2.cloudflarestorage.com", bucket: "hutch-staging",
    region: "auto", key_prefix: "staged/", access_key_id_masked: "AKIA…MPLE", ttl_seconds: 900,
    last_test: { ok: true, at: "2026-12-24T10:12:30Z", message: "ok" },
  };
  const s3 = render({ staging });
  assert.match(s3, /aria-checked="true"[^>]*data-creator-staging-tier="s3"/);
  assert.match(s3, /data-staging-field="endpoint" value="https:\/\/acct\.r2\.cloudflarestorage\.com"/);
  assert.match(s3, /data-staging-field="bucket" value="hutch-staging"/);
  assert.match(s3, /access key in OS keychain · AKIA…MPLE/);
  assert.match(s3, /last test: ok · 10:12 UTC/);
  assert.match(s3, /Replace key/);
  assert.match(s3, /data-creator-staging-test>Test staging</);
  assert.match(s3, /15-minute presigned URLs/);
  assert.doesNotMatch(s3, /secret_access_key/);
});

test("an unconfigured S3 tier asks for a key and cannot be tested yet", () => {
  const html = render({ staging: { tier: "export", configured: false } }, { creator: { stagingTier: "s3" } });
  assert.match(html, /Add key/);
  assert.match(html, /data-creator-staging-test disabled/);
});

test("configured staging offers a destructive remove only in the Export tier", () => {
  const html = render({ staging: { configured: true, key_present: true, endpoint: "https://x.example", bucket: "b", region: "auto", key_prefix: "s/" } }, { creator: { stagingTier: "export" } });
  assert.match(html, /data-creator-staging-remove/);
});

test("TikTok shows the inbox-draft default toggle from the saved setting", () => {
  const on = render({ settings: { tiktok_inbox_default: true } });
  assert.match(on, /Send new TikTok posts to Inbox Draft/);
  assert.match(on, /aria-checked="true"[^>]*data-creator-setting="tiktok_inbox_default"/);
  const off = render({ settings: { tiktok_inbox_default: false } });
  assert.match(off, /aria-checked="false"[^>]*data-creator-setting="tiktok_inbox_default"/);
  assert.doesNotMatch(render(), /data-creator-setting=/, "no toggle when the setting could not be loaded");
});

test("other accounts, safety defaults and the hardware encoder choice stay on the page", () => {
  const html = render(
    { accounts: [{ account_id: "bs_1", platform: "bluesky", handle: "hutch.bsky.social", expiry_state: "not_stored" }], capabilities: { hardware_candidates: ["nvenc", "vaapi"] } },
    {},
    { creator: { require_approval: true, missed_schedule: "grace_window", hw_encoding: "nvenc" } },
  );
  assert.match(html, /Other accounts/);
  assert.match(html, /Bluesky · dry-run only/);
  assert.match(html, /data-creator-account-disconnect="bs_1"/);
  assert.match(html, /data-pref-toggle="creator\.require_approval"/);
  assert.match(html, /data-pref-input="creator\.missed_schedule"/);
  assert.match(html, /data-pref-input="creator\.hw_encoding"/);
  assert.match(html, /NVENC \(NVIDIA\), VAAPI/);
});

test("load failures are named instead of showing empty cards", () => {
  const html = render({ errors: { apps: "daemon offline", staging: "no route" } });
  assert.match(html, /Can't load OAuth apps: daemon offline/);
  assert.match(html, /Can't load media staging: no route/);
});

test("encoder note reads the daemon's hardware_candidates and is honest when there are none", () => {
  const some = render({ capabilities: { hardware_candidates: ["nvenc", "qsv", "vaapi"] } });
  assert.match(some, /Detected encoders: NVENC \(NVIDIA\), Quick Sync \(Intel\), VAAPI/);
  assert.match(some, /checked when a render starts/);
  const none = render({ capabilities: { hardware_candidates: [] } });
  assert.match(none, /Detected encoders: CPU fallback only/);
  const unknown = render({ capabilities: { hardware_candidates: ["newcodec"] } });
  assert.match(unknown, /newcodec/);
});
