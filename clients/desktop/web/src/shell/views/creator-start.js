import { escapeHtml as e } from "../util.js";
import { clock } from "./creator-plan-model.js";

const PLATFORMS = [
  ["youtube_short", "YouTube"],
  ["instagram_reel", "Instagram"],
  ["tiktok_video", "TikTok"],
];

export function scriptLines(text) {
  return String(text || "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

/** A tools problem the person must fix before Studio can plan, or null when the tools are fine. */
export function toolsProblem(preflight) {
  if (!preflight) return null;
  if (preflight.ffmpeg?.available === false || preflight.ok === false) {
    return { warnings: preflight.warnings || [], version: preflight.ffmpeg?.version || "", checked: preflight.checked_at || "" };
  }
  return null;
}

function item(id, label, state, detail) {
  return { id, label, state, detail };
}

function decoderItem(preflight) {
  const hw = preflight?.hw_encoder;
  if (hw?.available && hw.selected) return item("decoder", "Decoder", "ok", `Hardware, ${hw.selected}`);
  return item("decoder", "Decoder", "ok", `Software, ${hw?.cpu_fallback || "libx264"}`);
}

function fpsItem(probes, selected) {
  const vfr = selected.some((path) => probes[path]?.vfr);
  return vfr
    ? item("fps", "Frame rate", "warn", "Variable. Fix it first")
    : item("fps", "Frame rate", "ok", "Constant");
}

function cameraItem(selected) {
  const n = selected.length;
  return item("cameras", "Cameras", "ok", n > 1 ? `${n} clips, sync them in the plan` : "One camera, no sync needed");
}

/** What the Script row of the checklist says for the script typed so far. */
export function scriptDetail(text) {
  const lines = scriptLines(text).length;
  return lines ? `${lines} line${lines === 1 ? "" : "s"}, used for caption emphasis` : "No script. Studio will propose from the footage";
}

export function preflightItems(m) {
  const tools = m.preflight?.ffmpeg?.available === false
    ? item("tools", "Video tools", "fail", "ffmpeg not found")
    : item("tools", "Video tools", "ok", `ffmpeg ${m.preflight?.ffmpeg?.version || ""} ready`.replace("  ", " "));
  return [
    tools,
    decoderItem(m.preflight),
    fpsItem(m.probes || {}, m.selected || []),
    cameraItem(m.selected || []),
    item("script", "Script", "ok", scriptDetail(m.script)),
  ];
}

function railItem(entry) {
  const mark = entry.state === "ok" ? "✓" : entry.state === "warn" ? "!" : "✕";
  return `<li class="start-check" data-state="${entry.state}" data-preflight="${entry.id}">
    <span class="start-mark" aria-hidden="true">${mark}</span>
    <span><strong>${e(entry.label)}</strong><small>${e(entry.detail)}</small></span></li>`;
}

function rail(m) {
  const items = preflightItems(m);
  const ok = items.filter((i) => i.state === "ok").length;
  const fix = items.length - ok;
  const summary = fix ? `${ok} ok · ${fix} to fix` : `${ok} ok`;
  const vfr = (m.selected || []).some((path) => m.probes?.[path]?.vfr);
  const normalize = vfr
    ? `<hutch-button kind="secondary" size="sm" data-creator-action="normalize-vfr">Make it 30 fps constant</hutch-button>
       <p class="studio-note">Creates a copy next to the original. The original is never changed.</p>`
    : "";
  return `<aside class="studio-panel start-rail" aria-label="Preflight">
    <div class="start-rail-head"><h2 class="studio-panel-title">Preflight</h2><span class="studio-note">${summary}</span></div>
    <ul class="start-checks">${items.map(railItem).join("")}</ul>${normalize}</aside>`;
}

function probeLine(probe) {
  if (!probe) return "Reading file details…";
  const dims = probe.video ? `${probe.video.width}×${probe.video.height}` : "audio only";
  const fps = probe.video?.fps_value ? ` · ${Number(probe.video.fps_value).toFixed(2)} fps${probe.vfr ? " variable" : ""}` : "";
  return `${dims} · ${clock(probe.duration_us)}${fps}`;
}

function footageRow(video, m) {
  const on = (m.selected || []).includes(video.path);
  const probe = m.probes?.[video.path];
  const warn = on && probe?.vfr ? `<span class="start-flag">Variable frame rate</span>` : "";
  const detail = on ? probeLine(probe) : `${video.kind} · ${video.size}`;
  return `<li><label class="start-clip${on ? " is-on" : ""}">
    <input type="checkbox" data-start-clip="${e(video.path)}"${on ? " checked" : ""}>
    <span class="start-clip-text"><strong>${e(video.name)}</strong><small>${e(detail)}</small></span>${warn}</label></li>`;
}

function footageCard(m) {
  const list = (m.videos || []).map((v) => footageRow(v, m)).join("");
  return `<section class="studio-panel start-card"><header class="start-card-head"><h2><span class="start-step">1</span>Your footage</h2><span class="studio-note">One clip, or several cameras</span></header>
    <ul class="start-clips">${list || `<li class="plan-none">No videos found in the workspace (.mp4, .mov, .webm, .mkv).</li>`}</ul>
    <p class="studio-note">Files stay on this computer.</p></section>`;
}

function scriptCard(m) {
  const n = scriptLines(m.script).length;
  return `<section class="studio-panel start-card"><header class="start-card-head"><h2><span class="start-step">2</span>The script</h2><span class="studio-note">Optional. Studio uses it to pick words to emphasise</span></header>
    <textarea class="start-script" rows="6" data-start-script aria-label="Script" placeholder="Paste the script, one line per beat">${e(m.script || "")}</textarea>
    <p class="studio-note" data-start-lines>${n} line${n === 1 ? "" : "s"}</p></section>`;
}

function styleLabel(style) {
  return `${style.name} · v${style.version}${style.confirmed_at ? " · confirmed" : " · not confirmed"}`;
}

function destinations(m) {
  return PLATFORMS.map(([id, label]) => {
    const on = Boolean(m.platforms?.[id]);
    return `<button type="button" class="start-platform" data-start-platform="${id}" aria-pressed="${on}">${e(label)}${on ? " ✓" : ""}</button>`;
  }).join("");
}

function styleCard(m) {
  const options = (m.styles || [])
    .map((s) => `<option value="${e(s.profile_id)}"${s.profile_id === m.styleId ? " selected" : ""}>${e(styleLabel(s))}</option>`)
    .join("");
  const select = options
    ? `<select data-start-style aria-label="Style">${options}</select>`
    : `<span class="studio-note">No style yet. Studio uses its defaults.</span>`;
  return `<section class="studio-panel start-card"><header class="start-card-head"><h2><span class="start-step">3</span>Style and where it is going</h2><span class="studio-note">You can change these on the plan</span></header>
    <div class="start-row"><span class="start-label">Style</span>${select}<a class="start-link" href="#/settings/video-editor">Video editor settings</a></div>
    <div class="start-row"><span class="start-label">Make drafts for</span><span class="start-platforms">${destinations(m)}</span></div>
    ${footer(m)}</section>`;
}

function footer(m) {
  const none = !(m.selected || []).length;
  const draft = m.draftFirst === false ? "" : `<li class="plan-chip">Draft renders at 480p first</li>`;
  return `<footer class="start-foot"><ul class="plan-chips"><li class="plan-chip">Nothing is cut or posted yet</li>${draft}</ul>
    ${none ? `<span class="studio-note">Pick at least one clip</span>` : ""}
    <hutch-button kind="primary" data-creator-action="ask-plan"${none ? " disabled" : ""}>Ask Studio for a plan</hutch-button></footer>`;
}

/** Start a video, from Figma `Desktop / 27a`. */
export function renderStartPage(m) {
  return `<div class="start-page" data-start-page>
    <div class="studio-head"><div><span class="studio-overline">NEW PROJECT</span>
      <h1 class="screen-heading" tabindex="-1">Start a video with Studio</h1>
      <p class="studio-subtitle">Give Studio a raw clip and a script. It proposes an edit plan and you approve it before anything is cut.</p></div></div>
    <div class="start-grid"><div class="start-main">${footageCard(m)}${scriptCard(m)}${styleCard(m)}</div>${rail(m)}</div>
  </div>`;
}

const STEP_LABEL = { done: "Done", working: "Working", waiting: "Waiting" };

/** Planning state from Figma `Desktop / 27i`. Steps are the calls Studio really makes. */
export function renderPlanningCard({ file = "your footage", steps = [] } = {}) {
  const done = steps.filter((s) => s.state === "done").length;
  const pct = steps.length ? Math.round((done / steps.length) * 100) : 0;
  const rows = steps
    .map((s) => `<li class="plan-step" data-state="${s.state}"><span class="plan-step-state">${STEP_LABEL[s.state]}</span><span>${e(s.label)}</span></li>`)
    .join("");
  return `<section class="studio-panel start-planning" role="status" aria-live="polite">
    <header class="start-card-head"><div><h2 class="studio-panel-title">Studio is reading ${e(file)}</h2>
      <p class="studio-note">Step ${Math.min(steps.length, done + 1)} of ${steps.length}. Nothing is cut yet</p></div>
      <hutch-button kind="ghost" size="sm" data-creator-action="cancel-plan">Cancel</hutch-button></header>
    <div class="creator-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><span class="creator-progress-fill" style="width:${pct}%"></span></div>
    <ol class="plan-steps">${rows}</ol>
    <ul class="plan-chips"><li class="plan-chip">Nothing is cut or posted</li><li class="plan-chip">You will be asked before anything renders</li></ul></section>`;
}

export function renderEmptyState() {
  return `<section class="studio-panel start-empty" data-start-empty>
    <h2 class="studio-panel-title">Start your first video</h2>
    <p class="studio-note">Give Studio a raw clip and a script. It proposes the cuts, Shorts and chapters, and you approve before anything renders.</p>
    <div class="start-empty-actions"><hutch-button kind="primary" data-creator-action="start-video">Start a video</hutch-button></div>
    <ul class="plan-chips"><li class="plan-chip">MP4, MOV and MKV</li><li class="plan-chip">Files stay on this computer</li></ul></section>`;
}

export function renderToolsMissing(preflight) {
  const problem = toolsProblem(preflight);
  if (!problem) return "";
  const why = problem.warnings.length ? problem.warnings.map((w) => `<li>${e(w)}</li>`).join("") : "<li>ffmpeg was not found or could not run.</li>";
  return `<section class="studio-panel start-alert" role="alert" data-start-alert>
    <header class="start-card-head"><div><h2 class="studio-panel-title">Studio can't find the video tools</h2>
      <p class="studio-note">Nothing was changed.</p></div><hutch-badge tone="error" label="Cannot start"></hutch-badge></header>
    <ul class="start-why">${why}</ul>
    <footer class="start-foot"><hutch-button kind="primary" size="sm" data-creator-action="recheck-tools">Check again</hutch-button></footer></section>`;
}

function toast(t) {
  const role = t.tone === "error" ? "alert" : "status";
  const action = t.action ? `<button type="button" class="start-link" data-toast-action="${e(t.action.id)}" data-toast-arg="${e(t.action.arg || "")}">${e(t.action.label)}</button>` : "";
  return `<li class="result-toast" data-tone="${e(t.tone || "info")}" data-toast="${e(t.id)}" role="${role}">
    <span class="result-text"><strong>${e(t.title)}</strong><small>${e(t.detail || "")}</small></span>${action}
    <button type="button" class="row-action" data-toast-dismiss="${e(t.id)}" aria-label="Dismiss ${e(t.title)}">✕</button></li>`;
}

/** Results toasts: stay 8 s, never hold the only copy of a result (Figma `Desktop / 27i`). */
export function renderResultToasts(toasts = []) {
  if (!toasts.length) return "";
  return `<section class="studio-panel result-toasts" aria-live="polite" aria-label="Results"><h2 class="studio-panel-title">Results</h2>
    <ul>${toasts.map(toast).join("")}</ul></section>`;
}
