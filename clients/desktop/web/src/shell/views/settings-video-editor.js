import { escapeHtml as e } from "../util.js";
import { HARD_NO_CATALOG, SAFE_ZONE_CHOICES, profileToForm, ruleLabel } from "./settings-video-editor-model.js";

function field(path, label, value, type = "number", attrs = "") {
  return `<label class="ve-field"><span>${e(label)}</span>
    <input type="${type}" data-ve-field="${path}" value="${e(value ?? "")}" ${attrs}></label>`;
}

function select(path, label, value, choices) {
  const options = choices.map(([id, text]) => `<option value="${e(id)}"${id === value ? " selected" : ""}>${e(text)}</option>`).join("");
  return `<label class="ve-field"><span>${e(label)}</span><select data-ve-field="${path}">${options}</select></label>`;
}

function pacingCard(f) {
  return `<fieldset class="ve-group"><legend>Pacing</legend>
    ${field("pacing.min_silence_ms", "Cut silences over (ms)", f.pacing.min_silence_ms, "number", 'min="100" max="2000" step="10"')}
    ${field("pacing.keep_pad_ms", "Keep around speech (ms)", f.pacing.keep_pad_ms, "number", 'min="0" max="500" step="10"')}
    ${field("pacing.punch_in_cadence_s", "Punch in every (s)", f.pacing.punch_in_cadence_s, "number", 'min="4" max="60"')}
    ${field("pacing.punch_in_scale", "Punch-in scale", f.pacing.punch_in_scale, "number", 'min="1.05" max="1.3" step="0.01"')}
    ${select("pacing.cut_style", "Cut style", f.pacing.cut_style, [["j_l_cut", "J and L cuts"], ["hard_cut", "Hard cuts"]])}
  </fieldset>`;
}

function captionAudioCard(f) {
  return `<fieldset class="ve-group"><legend>Captions, audio and safe zone</legend>
    ${field("captions.font", "Caption font", f.captions.font, "text")}
    ${field("captions.size", "Caption size", f.captions.size, "number", 'min="24" max="120"')}
    ${field("captions.max_words_per_line", "Words per line", f.captions.max_words_per_line, "number", 'min="1" max="8"')}
    ${select("captions.casing", "Caption casing", f.captions.casing, [["sentence", "Sentence case"], ["lower", "lower case"], ["title", "Title Case"]])}
    ${field("audio.target_lufs", "Target loudness (LUFS)", f.audio.target_lufs, "number", 'min="-24" max="-9" step="0.5"')}
    ${field("audio.music_duck_db", "Duck music by (dB)", f.audio.music_duck_db, "number", 'min="-40" max="-6"')}
    ${select("safe_zone", "Default safe zone", f.safe_zone, SAFE_ZONE_CHOICES)}
  </fieldset>`;
}

function referencesCard(profile) {
  const refs = (profile?.reference_videos || [])
    .map((r) => {
      const o = r.observed || {};
      const bits = [o.avg_shot_length_s != null ? `${o.avg_shot_length_s} s shots` : "", o.integrated_lufs != null ? `${o.integrated_lufs} LUFS` : ""].filter(Boolean);
      return `<li><span class="studio-mono">${e(r.path)}</span><small>${e(bits.join(" · "))}</small>
        <button type="button" class="row-action" data-ve-remove-ref="${e(r.path)}" aria-label="Remove reference ${e(r.path)}">Remove</button></li>`;
    })
    .join("");
  return `<section class="ve-block"><header><h3>Reference videos</h3><button type="button" class="row-action" data-ve-action="add-reference">Add reference video</button></header>
    <ul class="ve-refs">${refs || `<li class="plan-none">No reference videos. Add one and Studio measures its pacing, captions and loudness.</li>`}</ul></section>`;
}

function ruleRow(rule) {
  const stops = rule.severity !== "warn";
  return `<li class="ve-rule"><span class="ve-rule-name"><strong>${e(ruleLabel(rule.rule))}</strong><small>${e(rule.scope || "")}</small></span>
    <button type="button" class="ve-sev" role="switch" aria-checked="${stops}" data-ve-severity="${e(rule.id)}">${stops ? "Stops it" : "Warns"}</button>
    <button type="button" class="row-action" data-ve-remove-rule="${e(rule.id)}" aria-label="Remove ${e(ruleLabel(rule.rule))}">Remove</button></li>`;
}

function rulesCard(f) {
  const taken = new Set(f.hard_no.map((r) => r.rule));
  const choices = HARD_NO_CATALOG.filter((r) => !taken.has(r.rule))
    .map((r) => `<option value="${e(r.rule)}">${e(r.label)}</option>`)
    .join("");
  const add = choices
    ? `<div class="ve-add"><select data-ve-new-rule aria-label="Rule to add">${choices}</select><button type="button" class="row-action" data-ve-action="add-rule">Add rule</button></div>`
    : "";
  return `<section class="ve-block"><header><h3>Hard no</h3><span class="studio-note">Studio checks every plan against these. A rule that stops it blocks approval.</span></header>
    <ul class="ve-rules">${f.hard_no.map(ruleRow).join("") || `<li class="plan-none">No hard-no rules yet.</li>`}</ul>${add}</section>`;
}

function generationCard(f, runningJobs = 0) {
  const g = f.generation;
  const differs = runningJobs && runningJobs !== Number(g.max_parallel_renders);
  const applies = differs ? `Applies the next time Hutch starts. Running now: ${runningJobs}.` : "Applies the next time Hutch starts.";
  return `<section class="ve-block"><header><h3>Generation</h3><span class="studio-note">Kept on this computer</span></header>
    <div class="setting-row"><div class="setting-copy"><span class="setting-name">Test at 480p first</span>
      <span class="setting-note">Renders a small draft before any final render. Generated B-roll is estimated before it is made.</span></div>
      <button type="button" class="toggle" role="switch" data-ve-pref="draft_first" aria-checked="${g.draft_first}" aria-label="Test at 480p first"></button></div>
    <div class="setting-row"><div class="setting-copy"><span class="setting-name">Renders at once</span>
      <span class="setting-note" data-ve-jobs-note>How many renders may run together, 1 to 4. ${applies}</span></div>
      <input type="number" class="ve-stepper" data-ve-pref="max_parallel_renders" min="1" max="4" value="${g.max_parallel_renders}" aria-label="Renders at once"></div></section>`;
}

/** Settings > Video editor, from Figma `Desktop / 28d`. */
export function renderVideoEditorTab({ profile, prefs = {}, notice = "", loadError = "", runningJobs = 0 } = {}) {
  const f = profileToForm(profile, prefs);
  const status = profile
    ? `<hutch-badge tone="${profile.confirmed_at ? "success" : "warning"}" label="${profile.confirmed_at ? "Confirmed" : "Not confirmed"}"></hutch-badge>`
    : "";
  const lead = profile
    ? `<span class="studio-note">v${e(String(profile.version))} · ${e(profile.name)}</span>`
    : `<span class="studio-note">No style yet. Studio uses its defaults until you add a reference video or save one.</span>`;
  const broken = loadError
    ? `<p class="plan-load-error" role="alert" data-ve-load-error><strong>Studio could not read your saved style.</strong><span>${e(loadError)}. Saving is off so nothing is overwritten.</span></p>`
    : "";
  return `<div class="ve-tab" data-video-editor>
    ${broken}
    <p class="settings-notice" role="status" data-ve-notice${notice ? "" : " hidden"}>${e(notice)}</p>
    <section class="studio-panel"><header class="start-card-head"><div><h2 class="studio-panel-title">Style profile</h2>${lead}</div>${status}</header>
      ${field("name", "Name", f.name, "text", 'maxlength="80"')}
      <div class="ve-grid">${pacingCard(f)}${captionAudioCard(f)}</div>
      ${referencesCard(profile)}${rulesCard(f)}
      <footer class="start-foot"><hutch-button kind="primary" size="sm" data-ve-action="save"${loadError ? " disabled" : ""}>Save and confirm</hutch-button></footer></section>
    <section class="studio-panel">${generationCard(f, runningJobs)}</section></div>`;
}

/** Confirm what Studio learned, from Figma `Desktop / 28e`. */
export function renderLearnedDialog({ rules = [], version = 1, selected = [] } = {}) {
  const rows = rules
    .map((r) => `<li><label class="qc-choice"><input type="checkbox" data-learned-rule="${e(r.id)}"${selected.includes(r.id) ? " checked" : ""}>
      <span><strong>${e(r.text)}</strong><small>${e(r.evidence)}</small></span></label></li>`)
    .join("");
  return `<div class="queue-scrim" data-learned-scrim><div class="queue-dialog" role="dialog" aria-modal="true" aria-labelledby="learned-title" tabindex="-1">
    <h2 id="learned-title" class="qc-title">Confirm what Studio learned</h2>
    <ul class="ve-learned">${rows || `<li class="plan-none">Nothing new. These videos match your style already.</li>`}</ul>
    <p class="studio-note">Hard-no rules are never changed by learning.</p>
    <footer class="queue-foot"><hutch-button kind="ghost" size="sm" data-learned-action="edit">Edit values</hutch-button>
      <hutch-button kind="primary" size="sm" data-learned-action="save"${rules.length ? "" : " disabled"}>Save as v${e(String(version))}</hutch-button></footer></div></div>`;
}
