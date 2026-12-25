#!/usr/bin/env node
// Renders the desktop Creator Studio screens from a REAL daemon's responses.
//
//   node scripts/creator_phase3_ui_smoke.mjs <port> <token> <plan_id> <item_id>
//
// The desktop shell talks to the daemon through Tauri `invoke`, which a plain
// Node process does not have. This script supplies the same calls over HTTP and
// feeds the real JSON into the real loaders and view renderers, so a shape
// mismatch between daemon and UI fails here instead of on a user's screen.

import { loadCreatorScreen, loadCreatorSettings, loadStudioScreen } from "../clients/desktop/web/src/shell/screens-studio.js";
import { planSilenceRemoval } from "../clients/desktop/web/src/shell/creator-silence.js";
import { reframeOps } from "../clients/desktop/web/src/shell/creator-reframe.js";
import { renderCreatorTab } from "../clients/desktop/web/src/shell/views/settings-creator.js";

const [port, token, planId, itemId] = process.argv.slice(2);
if (!port || !token || !planId || !itemId) {
  console.error("usage: creator_phase3_ui_smoke.mjs <port> <token> <plan_id> <item_id>");
  process.exit(2);
}

async function call(method, path, body) {
  const response = await fetch(`http://127.0.0.1:${port}${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await response.text();
  const json = text ? JSON.parse(text) : null;
  if (!response.ok) throw new Error(`${method} ${path} -> ${response.status} ${text.slice(0, 200)}`);
  return json;
}

const api = {
  studioView: () => call("GET", "/v1/studio/overview"),
  studioPreflight: (plan, item) => call("GET", `/v1/studio/plans/${plan}/items/${item}/preflight`),
  studioSettingsGet: () => call("GET", "/v1/studio/settings"),
  studioAccountsList: () => call("GET", "/v1/studio/accounts"),
  studioOauthApps: () => call("GET", "/v1/studio/oauth/apps"),
  studioStagingGet: () => call("GET", "/v1/studio/staging"),
  mediaStatus: () => call("GET", "/v1/media/status"),
  mediaCapabilities: () => call("GET", "/v1/media/capabilities"),
  mediaProjectsList: () => call("GET", "/v1/media/projects"),
  mediaProjectGet: (id) => call("GET", `/v1/media/projects/${id}`),
  mediaJobsList: () => call("GET", "/v1/media/jobs"),
  mediaAnalyze: (payload) => call("POST", "/v1/media/analyze", payload),
  mediaProjectCreate: (payload) => call("POST", "/v1/media/projects", payload),
  mediaProjectOp: (id, payload) => call("POST", `/v1/media/projects/${id}/ops`, payload),
  // A local file scan done inside the Tauri shell, not a daemon route.
  mediaWorkspaceVideos: async () => [],
};

const checks = {};
const expect = (name, ok, detail = "") => {
  checks[name] = Boolean(ok);
  if (!ok) checks[`${name}_detail`] = detail;
};

const studio = await loadStudioScreen(api, { studioUi: { selectedItemId: itemId } });
expect("calendar_has_filter_chips", /data-studio-platform-chip="youtube"/.test(studio.html) && /Inbox draft/.test(studio.html));
expect("calendar_has_preflight_from_daemon", /PRE-FLIGHT · \d+ CHECKS/.test(studio.html), studio.html.slice(0, 200));
expect("calendar_has_inspector_actions", /data-studio-action="approve-schedule"/.test(studio.html));
expect("calendar_tiktok_default_from_settings", /Inbox Draft/.test(studio.html));

// Video Studio quick actions: the client's own op planners against the real daemon,
// so a wrong op shape is rejected here instead of on a user's screen.
const fresh = await api.mediaProjectCreate({ name: "sample.mp4", assets: [{ path: "sample.mp4" }] });
const silence = await planSilenceRemoval(api, "sample.mp4");
expect("quick_action_silence_found_the_gap", silence.op?.type === "remove_silence" && silence.op.silences.length >= 1, JSON.stringify(silence));
const videoClips = (project) => project.tracks.find((track) => track.kind === "video")?.clips || [];
const cut = silence.op
  ? await api.mediaProjectOp(fresh.project_id, { expected_revision: fresh.revision, op: silence.op })
  : fresh;
expect("quick_action_silence_cut_split_the_timeline", videoClips(cut).length >= 2, `${videoClips(cut).length} clips`);
let reframed = cut;
for (const op of reframeOps(cut)) {
  reframed = await api.mediaProjectOp(reframed.project_id, { expected_revision: reframed.revision, op });
}
expect(
  "quick_action_reframe_9_16_reaches_every_clip",
  reframed.canvas.width === 1080 && reframed.canvas.height === 1920 && videoClips(reframed).every((clip) => clip.reframe?.mode === "center"),
  JSON.stringify(reframed.canvas),
);

const extras = await loadCreatorSettings(api);
expect("settings_loaded_without_errors", Object.keys(extras.errors || {}).length === 0, JSON.stringify(extras.errors));
expect("settings_three_oauth_apps", extras.apps.length === 3);
const tab = renderCreatorTab({ creator: extras }, {}, {});
for (const platform of ["youtube", "instagram", "tiktok"]) {
  expect(`settings_card_${platform}`, tab.includes(`data-platform-card="${platform}"`));
}
expect("settings_instagram_staging_card", /INSTAGRAM MEDIA STAGING/.test(tab));
expect("settings_tiktok_inbox_toggle", /data-creator-setting="tiktok_inbox_default"/.test(tab));
expect("settings_no_secret_material", !/client_secret|secret_access_key|access_token/.test(tab));

const creator = await loadCreatorScreen({ query: new URLSearchParams(), id: "" }, api, { creatorUi: {} });
for (const [key, label] of [["Off", "Safe zone off"], ["YouTube_Shorts", "YouTube Shorts safe zone"], ["Instagram_Reels", "Instagram Reels safe zone"], ["TikTok", "TikTok safe zone"]]) {
  expect(`video_safe_zone_${key}`, creator.html.includes(`aria-label="${label}"`));
}
for (const label of ["Remove silences", "Generate captions", "Reframe 9:16", "Extract thumbnail"]) {
  expect(`video_action_${label.replace(/[\s:]/g, "_")}`, creator.html.includes(label));
}

console.log(JSON.stringify({ checks, failed: Object.entries(checks).filter(([k, v]) => v === false).map(([k]) => k) }));
