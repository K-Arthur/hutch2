import { escapeHtml } from "../util.js";
import { renderPlanCard } from "./creator-plan.js";
import { renderDeliveryCard, renderInspector } from "./creator-qc.js";
import { renderReviseDrawer } from "./creator-revise.js";
import { renderQueueDialog } from "./creator-queue.js";
import { renderEmptyState, renderResultToasts, renderStartPage, renderToolsMissing, toolsProblem } from "./creator-start.js";
import { draftItems } from "../creator-plan-actions.js";

function jobFor(creator) {
  const path = creator.qc?.path;
  return (creator.jobs || []).find((job) => job.output === path) || null;
}

const LOAD_ERRORS = [
  ["plans", "the edit plan"],
  ["qc", "the delivery check"],
  ["preflight", "the tools check"],
];

function loadErrors(errors = {}) {
  return LOAD_ERRORS.filter(([key]) => errors[key]).map(
    ([key, what]) => `<div class="plan-load-error" role="alert"><strong>Studio could not load ${what}.</strong><span>${escapeHtml(errors[key])}. Nothing was changed.</span></div>`,
  );
}

/** The edit plan, its delivery check and the states around them. Rendered above the timeline. */
export function renderPlanStack(creator = {}, ui = {}) {
  const parts = loadErrors(creator.errors);
  if (toolsProblem(creator.preflight)) parts.push(renderToolsMissing(creator.preflight));
  const draftFirst = creator.prefs?.draft_first !== false;
  if (creator.plan) {
    parts.push(renderPlanCard(creator.plan, { draftFirst, planDetailsOpen: ui.planDetailsOpen }));
  } else if (!(creator.projects || []).length && !creator.errors?.plans) {
    parts.push(renderEmptyState());
  }
  if (creator.qc) parts.push(renderDeliveryCard(creator.qc, jobFor(creator), ui));
  return `<div class="plan-stack" data-plan-stack>${parts.join("")}</div>`;
}

/** Drawers and dialogs, appended at the end of the view so focus can move into them. */
export function renderOverlays(creator = {}, ui = {}) {
  const out = [];
  if (ui.qcOpen && creator.qc) out.push(renderInspector(creator.qc, ui));
  if (ui.reviseOpen && creator.plan) out.push(renderReviseDrawer(creator.plan, ui));
  if (ui.queueOpen) out.push(renderQueueDialog({ drafts: draftItems(ui.platforms), busy: Boolean(ui.queueBusy), file: creator.qc?.path || "" }));
  return `<div data-creator-overlays>${out.join("")}</div>`;
}

export function renderToastRail(ui = {}) {
  return `<div data-result-toasts>${renderResultToasts(ui.toasts || [])}</div>`;
}

export function startModel(creator = {}, ui = {}) {
  const start = ui.start || {};
  return {
    videos: creator.videos || [],
    selected: start.selected || [],
    probes: start.probes || {},
    script: start.script || "",
    preflight: creator.preflight,
    styles: creator.styles || [],
    styleId: start.styleId || creator.styles?.[0]?.profile_id || "",
    platforms: ui.platforms || { youtube_short: true, instagram_reel: true, tiktok_video: true },
    draftFirst: creator.prefs?.draft_first !== false,
  };
}

export function renderStartMode(creator, ui) {
  return `<div class="creator-view" data-creator-view data-creator-mode="start" data-project-id="" data-selected-file="">
    <p class="studio-notice" data-creator-notice role="status"></p>
    ${toolsProblem(creator.preflight) ? renderToolsMissing(creator.preflight) : ""}
    ${renderStartPage(startModel(creator, ui))}
    ${renderToastRail(ui)}
  </div>`;
}
