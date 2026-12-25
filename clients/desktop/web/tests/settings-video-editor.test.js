import test from "node:test";
import assert from "node:assert/strict";

import {
  HARD_NO_CATALOG,
  applyLearned,
  defaultProfile,
  formToProfile,
  learnedRules,
  profileToForm,
  withHardNo,
} from "../src/shell/views/settings-video-editor-model.js";
import { renderLearnedDialog, renderVideoEditorTab } from "../src/shell/views/settings-video-editor.js";

const PROFILE = {
  schema_version: "1.0.0",
  version: 3,
  profile_id: "style_default",
  scope: "user",
  name: "Launch style",
  confirmed_at: "2026-12-01T10:00:00Z",
  confirmed_hash: "sha256:abc",
  reference_videos: [{ path: "refs/launch.mp4", observed: { avg_shot_length_s: 3, integrated_lufs: -14.2, duration_us: 60_000_000, shot_count: 20 } }],
  pacing: { min_silence_ms: 350, keep_pad_ms: 80, avg_shot_length_long_s: 3, avg_shot_length_short_s: 1.95, punch_in_cadence_s: 10, punch_in_scale: 1.12, cut_style: "j_l_cut" },
  captions: { preset: "word_highlight", font: "Inter", size: 58, primary_color: "#FFFFFF", active_color: "#FFD166", outline_px: 4, max_words_per_line: 4, casing: "sentence" },
  safe_zone_default: "youtube_short",
  audio_and_music: { target_lufs: -14, true_peak_dbtp: -1, music_duck_db: -24, sfx_intensity: "subtle" },
  folder_layout: { raw_footage: "footage/raw" },
  hard_no: [
    { id: "hn_caps", rule: "no_all_caps_captions", scope: "captions", severity: "block" },
    { id: "hn_whoosh", rule: "no_stock_whoosh_sfx", scope: "audio", severity: "warn" },
  ],
  updated_at: "2026-12-01T10:00:00Z",
};

test("the form reads the saved profile and the generation preferences", () => {
  const form = profileToForm(PROFILE, { draft_first: true, max_parallel_renders: 2 });
  assert.equal(form.name, "Launch style");
  assert.equal(form.pacing.min_silence_ms, 350);
  assert.equal(form.captions.max_words_per_line, 4);
  assert.equal(form.audio.target_lufs, -14);
  assert.equal(form.safe_zone, "youtube_short");
  assert.equal(form.hard_no.length, 2);
  assert.equal(form.generation.draft_first, true);
  assert.equal(form.generation.max_parallel_renders, 2);
});

test("saving keeps everything the form does not edit and un-confirms the edited profile", () => {
  const form = profileToForm(PROFILE, {});
  form.pacing.min_silence_ms = "420";
  form.captions.size = "64";
  form.audio.target_lufs = "-16";
  const next = formToProfile(PROFILE, form);
  assert.equal(next.pacing.min_silence_ms, 420);
  assert.equal(next.pacing.avg_shot_length_long_s, 3, "unedited pacing keys survive");
  assert.equal(next.captions.size, 64);
  assert.equal(next.captions.primary_color, "#FFFFFF");
  assert.equal(next.audio_and_music.target_lufs, -16);
  assert.equal(next.audio_and_music.true_peak_dbtp, -1);
  assert.deepEqual(next.folder_layout, PROFILE.folder_layout);
  assert.deepEqual(next.reference_videos, PROFILE.reference_videos);
  assert.equal(next.confirmed_at, null);
  assert.equal(next.confirmed_hash, null);
  assert.equal(next.profile_id, "style_default");
});

test("numbers are clamped to values the engine accepts", () => {
  const form = profileToForm(PROFILE, {});
  form.pacing.punch_in_scale = "9";
  form.captions.max_words_per_line = "0";
  form.pacing.min_silence_ms = "abc";
  const next = formToProfile(PROFILE, form);
  assert.equal(next.pacing.punch_in_scale, 1.3);
  assert.equal(next.captions.max_words_per_line, 1);
  assert.equal(next.pacing.min_silence_ms, 350, "a value that is not a number keeps the saved one");
});

test("hard-no rules come from the engine's known list and never duplicate", () => {
  assert.ok(HARD_NO_CATALOG.some((r) => r.rule === "no_fast_zoom_cuts"));
  const added = withHardNo(PROFILE.hard_no, "no_fast_zoom_cuts", "block");
  assert.equal(added.length, 3);
  assert.equal(added[2].rule, "no_fast_zoom_cuts");
  assert.equal(added[2].scope, "zoom");
  assert.equal(withHardNo(added, "no_fast_zoom_cuts", "warn").length, 3);
  assert.equal(withHardNo(PROFILE.hard_no, "made_up_rule", "block").length, 2, "unknown rules are refused");
});

test("the tab shows the profile, references, hard-no rules and generation settings", () => {
  const html = renderVideoEditorTab({ profile: PROFILE, prefs: { draft_first: true, max_parallel_renders: 3 }, hardNoOpen: false });
  assert.match(html, /data-video-editor/);
  assert.match(html, /Launch style/);
  assert.match(html, /v3/);
  assert.match(html, /data-ve-field="pacing\.min_silence_ms"[^>]*value="350"/);
  assert.match(html, /refs\/launch\.mp4/);
  assert.match(html, /data-ve-action="add-reference"/);
  assert.match(html, /No all-caps captions/);
  assert.match(html, /Stops it/);
  assert.match(html, /Warns/);
  assert.match(html, /data-ve-action="add-rule"/);
  assert.match(html, /role="switch"[^>]*data-ve-pref="draft_first"[^>]*aria-checked="true"|data-ve-pref="draft_first"[^>]*role="switch"[^>]*aria-checked="true"/);
  assert.match(html, /data-ve-pref="max_parallel_renders"[^>]*value="3"/);
  assert.match(html, /data-ve-action="save"/);
});

test("with no profile the tab explains that Studio uses its defaults and how to learn a style", () => {
  const html = renderVideoEditorTab({ profile: null, prefs: {} });
  assert.match(html, /Studio uses its defaults/);
  assert.match(html, /data-ve-action="add-reference"/);
});

test("what Studio learned lists plain rules with evidence and promises hard-no is untouched", () => {
  const proposed = { ...PROFILE, pacing: { ...PROFILE.pacing, min_silence_ms: 420, punch_in_cadence_s: 8 }, audio_and_music: { ...PROFILE.audio_and_music, target_lufs: -14.2 } };
  const rules = learnedRules(proposed, PROFILE);
  assert.ok(rules.length >= 2);
  const silence = rules.find((r) => r.id === "pacing.min_silence_ms");
  assert.match(silence.text, /420 ms/);
  assert.match(silence.evidence, /refs\/launch\.mp4|reference/);
  assert.equal(rules.some((r) => r.id.startsWith("hard_no")), false);
  const html = renderLearnedDialog({ rules, version: 4, selected: rules.map((r) => r.id) });
  assert.match(html, /role="dialog"[^>]*aria-modal="true"/);
  assert.match(html, /Hard-no rules are never changed by learning/);
  assert.match(html, /Save as v4/);
  assert.match(html, /data-learned-rule="pacing\.min_silence_ms"[^>]*checked/);
  assert.match(html, /Edit values/);
});

test("unticked learned rules keep the value the person already had", () => {
  const proposed = { ...PROFILE, pacing: { ...PROFILE.pacing, min_silence_ms: 420, punch_in_cadence_s: 8 } };
  const merged = applyLearned(PROFILE, proposed, ["pacing.punch_in_cadence_s"]);
  assert.equal(merged.pacing.punch_in_cadence_s, 8);
  assert.equal(merged.pacing.min_silence_ms, 350);
  assert.deepEqual(merged.hard_no, PROFILE.hard_no);
});

import { renderSettings } from "../src/shell/views/settings.js";

test("Video editor is a Settings tab that only builds its body when it is the open tab", () => {
  const settings = { keychain_service: "x", export_root: "/tmp", delete_confirmation: "DELETE EVERYTHING" };
  const open = renderSettings({}, {}, "dark", settings, {}, "", { tab: "video-editor", videoEditor: { profile: PROFILE, prefs: {} }, preferences: {} });
  assert.match(open, /href="#\/settings\/video-editor"[^>]*aria-current="page"[^>]*>Video editor</);
  assert.match(open, /data-settings-tab="video-editor"(?![^>]*hidden)/);
  assert.match(open, /data-video-editor/);
  const closed = renderSettings({}, {}, "dark", settings, {}, "", { tab: "general", preferences: {} });
  assert.match(closed, /data-settings-tab="video-editor" hidden/);
  assert.doesNotMatch(closed, /data-video-editor/);
});

test("with no saved style the form starts from the engine defaults so a first save is complete", () => {
  const form = profileToForm(null, {});
  assert.equal(form.pacing.min_silence_ms, 350);
  const saved = formToProfile(defaultProfile(), form);
  assert.equal(saved.profile_id, "style_default");
  assert.equal(saved.audio_and_music.true_peak_dbtp, -1);
  assert.deepEqual(saved.hard_no, []);
});

import { loadVideoEditorSettings } from "../src/shell/screens-studio.js";

test("the saved-as notice survives the refresh once, and the tab then shows it", async () => {
  const api = { styleProfilesList: async () => [PROFILE], styleProfileGet: async () => PROFILE, mediaStatus: async () => ({}) };
  const state = { videoEditorNotice: "Saved as v2 and confirmed." };
  const first = await loadVideoEditorSettings(api, state);
  assert.equal(first.notice, "Saved as v2 and confirmed.");
  assert.equal((await loadVideoEditorSettings(api, state)).notice, "", "shown once, not on every visit");
  const html = renderVideoEditorTab({ profile: PROFILE, prefs: {}, notice: first.notice });
  assert.match(html, /Saved as v2 and confirmed\./);
});

test("a failed style read is reported, not shown as an empty style", async () => {
  const api = { styleProfilesList: async () => { throw new Error("daemon down"); }, styleProfileGet: async () => PROFILE, mediaStatus: async () => ({}) };
  const loaded = await loadVideoEditorSettings(api, {});
  assert.match(loaded.errors.list, /daemon down/);
});

test("when the saved style cannot be read the tab says so and turns Save off", () => {
  const html = renderVideoEditorTab({ profile: null, prefs: {}, loadError: "daemon down" });
  assert.match(html, /role="alert" data-ve-load-error/);
  assert.match(html, /daemon down\. Saving is off so nothing is overwritten\./);
  assert.match(html, /data-ve-action="save" disabled/);
  assert.doesNotMatch(renderVideoEditorTab({ profile: PROFILE, prefs: {} }), /data-ve-load-error/);
});

import { loadScreen } from "../src/shell/screens.js";

function settingsApi(calls) {
  return new Proxy({}, {
    get(_target, prop) {
      return async (...args) => {
        calls.push(String(prop));
        if (prop === "standingRulesList") return [];
        if (prop === "pairingList") return { phones: [] };
        if (prop === "voiceModels") return { models: [], jobs: [] };
        if (prop === "voiceDevices") return { input: [], output: [], selected: {} };
        if (prop === "styleProfilesList") return [PROFILE];
        if (prop === "styleProfileGet") return PROFILE;
        return {};
      };
    },
  });
}

test("the Video editor tab gives its bindings the saved style, so saving updates it instead of adding another", async () => {
  const calls = [];
  const state = { info: {}, daemon: {}, theme: "dark", preferences: {}, assistants: [] };
  const { data } = await loadScreen({ name: "settings", tab: "video-editor", query: new URLSearchParams() }, state, settingsApi(calls));
  assert.equal(data.videoEditor.profile.profile_id, PROFILE.profile_id);
  assert.ok(calls.includes("styleProfilesList"));
});

test("other Settings tabs never read styles", async () => {
  const calls = [];
  const state = { info: {}, daemon: {}, theme: "dark", preferences: {}, assistants: [] };
  await loadScreen({ name: "settings", tab: "general", query: new URLSearchParams() }, state, settingsApi(calls));
  assert.ok(!calls.includes("styleProfilesList") && !calls.includes("styleProfileGet"));
});

test("Renders at once says it applies at the next start, and what is running now when that differs", () => {
  const same = renderVideoEditorTab({ profile: PROFILE, prefs: { max_parallel_renders: 2 }, runningJobs: 2 });
  assert.match(same, /Applies the next time Hutch starts\.<\/span>/);
  assert.doesNotMatch(same, /Running now/);
  const differs = renderVideoEditorTab({ profile: PROFILE, prefs: { max_parallel_renders: 3 }, runningJobs: 1 });
  assert.match(differs, /Applies the next time Hutch starts\. Running now: 1\./);
});

test("the running render limit comes from the daemon's media status", async () => {
  const api = { styleProfilesList: async () => [PROFILE], styleProfileGet: async () => PROFILE, mediaStatus: async () => ({ available: true, max_jobs: 1 }) };
  assert.equal((await loadVideoEditorSettings(api, {})).runningJobs, 1);
});
