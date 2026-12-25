// Pure helpers for the Creator plan flow: what to send to the daemon, and what
// to tell the person afterwards. No DOM and no daemon calls live here.

import { extractCaptions } from "./views/creator-video-model.js";

export const DRAFT_PLATFORMS = [
  { id: "youtube_short", label: "YouTube Short", detail: "Draft for your channel", mode: "dry_run" },
  { id: "instagram_reel", label: "Instagram Reel", detail: "Draft for your account", mode: "dry_run" },
  { id: "tiktok_video", label: "TikTok inbox draft", detail: "Waits for you to send it to your TikTok inbox", mode: "inbox" },
];

export function newestPlanFor(plans, projectId) {
  if (!Array.isArray(plans) || !projectId) return null;
  const mine = plans.filter((plan) => plan.project_id === projectId);
  mine.sort((a, b) => String(b.created_at || "").localeCompare(String(a.created_at || "")));
  return mine[0] || null;
}

/** The project whose plan is waiting for the person, so opening the Video studio lands on it. */
export function projectWithOpenPlan(plans, projects) {
  if (!Array.isArray(plans)) return "";
  const known = new Set((projects || []).map((project) => project.project_id));
  const waiting = plans.filter((plan) => known.has(plan.project_id) && plan.approval?.state === "pending" && plan.state === "awaiting_confirmation");
  waiting.sort((a, b) => String(b.created_at || "").localeCompare(String(a.created_at || "")));
  return waiting[0]?.project_id || "";
}

/** The daemon keys a project's assets by id; older fixtures use an array. */
function firstAssetPath(project) {
  const assets = project?.assets;
  if (!assets) return "";
  if (Array.isArray(assets)) return assets[0]?.path || "";
  const used = project?.tracks?.[0]?.clips?.[0]?.asset;
  return assets[used]?.path || Object.values(assets)[0]?.path || "";
}

function sourceStem(project) {
  const first = firstAssetPath(project) || project?.name || "video";
  const file = String(first).split("/").pop() || "video";
  return file.replace(/\.[^.]+$/, "").replace(/[^A-Za-z0-9_-]+/g, "-") || "video";
}

export function planOutputPath(project, kind, now = Date.now()) {
  const tag = Math.floor(now / 1000).toString(36);
  const label = kind === "draft" ? "draft-480p" : "final";
  return `renders/${sourceStem(project)}-${label}-${tag}.mp4`;
}

export function draftRenderOptions(project, hw) {
  const vertical = Number(project?.canvas?.height || 0) > Number(project?.canvas?.width || 0);
  return { hw: hw || "auto", preview_max_width: vertical ? 480 : 854 };
}

const MAX_SCRIPT_WORDS = 2000;

export function scriptWords(script) {
  const words = String(script || "").split(/\s+/).filter(Boolean);
  return words.slice(0, MAX_SCRIPT_WORDS).map((text) => ({ text }));
}

const START_ORDER = ["Checked the video tools", "Prepared the project", "Proposed cuts, Shorts and chapters", "Checked your hard-no rules", "Saved the plan"];
const STAGES = { tools: 0, project: 1, planning: 2, done: START_ORDER.length };

export function startSteps(stage) {
  const at = STAGES[stage] ?? 0;
  const active = Math.min(at, START_ORDER.length - 1);
  return START_ORDER.map((label, index) => {
    const state = index < at ? "done" : index === active && stage !== "done" ? "working" : "waiting";
    return { label, state };
  });
}

export function deliveryCheckRequest(path, project, zone) {
  const request = { path };
  const cues = extractCaptions(project).map((cue) => ({ id: cue.id || "", start_us: cue.start_us, end_us: cue.end_us, text: cue.text }));
  if (zone && zone !== "none" && cues.length) {
    request.safe_zone = zone;
    request.cues = cues;
  }
  return request;
}

export function draftItems(platforms) {
  return DRAFT_PLATFORMS.filter((platform) => platforms?.[platform.id]).map((platform) => ({
    ...platform,
    when: "Time is set in the calendar",
  }));
}

export function toastsAfter(kind, info = {}) {
  if (kind === "nle") {
    const n = (info.formats || []).length;
    return {
      tone: "success",
      title: "NLE timeline exported",
      detail: `${n} timeline file${n === 1 ? "" : "s"} and a cut report in ${info.output_dir}`,
      action: { id: "show-nle", label: "Show", arg: info.output_dir },
    };
  }
  if (kind === "queued") {
    const n = info.count || 0;
    return { tone: "success", title: `${n} draft${n === 1 ? "" : "s"} queued`, detail: "They wait in your calendar for approval", action: { id: "open-calendar", label: "Open" } };
  }
  if (kind === "approved") {
    return { tone: "info", title: "Plan approved", detail: info.draft ? "Draft render at 480p started" : "Render started", action: { id: "view-jobs", label: "View" } };
  }
  if (kind === "render_failed") {
    return { tone: "error", title: "Render failed", detail: `${info.message || info.job_id}. Nothing posted`, action: { id: "retry-render", label: "Retry", arg: info.job_id } };
  }
  return { tone: "info", title: String(info.title || "Done"), detail: String(info.detail || "") };
}
