import { deliveryCheckRequest, toastsAfter } from "./creator-plan-actions.js";
import { findingRows } from "./views/creator-plan-model.js";

const MAX_FRAME_PREVIEWS = 8;

/**
 * Delivery check and the frame inspector. QC contact sheets live in the app
 * data folder, so they are shown through the confined preview server and each
 * preview token is closed when the page is left.
 */
export function createQcController(root, ctx, hooks) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});
  const openPreviews = new Set();

  function report() {
    return hooks.getQc();
  }

  async function check(path) {
    hooks.setNotice(`Checking ${path}…`);
    const zone = ui.safeZone || "none";
    const result = await api.mediaDeliveryCheck(deliveryCheckRequest(path, hooks.getProject(), zone));
    ui.qcId = result.qc_id;
    ui.qcProjectId = hooks.getProject()?.project_id || "";
    ui.qcIndex = 0;
    ui.frameUrls = {};
    await hooks.refresh(result.ready_for_delivery ? "Delivery check passed." : "Delivery check found things to look at.");
  }

  async function onJob(job) {
    const tracked = ui.planJobs?.[job.job_id];
    if (!tracked) return;
    if (job.state === "completed" && job.output && !tracked.checked) {
      ui.planJobs[job.job_id] = { ...tracked, checked: true };
      await check(job.output);
    } else if (job.state === "failed") {
      hooks.toast(toastsAfter("render_failed", { job_id: job.job_id, message: job.error?.message }));
    }
  }

  async function loadFrames() {
    const rows = findingRows(report()).slice(0, MAX_FRAME_PREVIEWS);
    const urls = (ui.frameUrls ||= {});
    for (const row of rows) {
      if (urls[row.id] || !row.sheet) continue;
      const opened = await api.mediaQcFrameOpen(row.sheet);
      if (opened?.ok) {
        urls[row.id] = opened.url;
        openPreviews.add(opened.preview_id);
      }
    }
    hooks.repaintCards();
  }

  async function openInspector(findingId) {
    const rows = findingRows(report());
    const index = Math.max(0, rows.findIndex((row) => row.id === findingId));
    ui.qcIndex = index;
    ui.qcOpen = true;
    hooks.repaintOverlays();
    await loadFrames();
  }

  async function resolve(resolution) {
    const rows = findingRows(report());
    const row = rows[ui.qcIndex || 0];
    if (!row) return;
    const note = root.querySelector("[data-qc-note]")?.value?.trim();
    await api.mediaQcResolve(report().qc_id, { finding_id: row.id, resolution, ...(note ? { note } : {}) });
    await hooks.refresh(resolution === "pending" ? "Decision cleared." : "Decision saved.");
  }

  function step(delta) {
    const total = findingRows(report()).length;
    ui.qcIndex = Math.max(0, Math.min(total - 1, (ui.qcIndex || 0) + delta));
    hooks.repaintOverlays();
  }

  async function handle(action) {
    if (action === "recheck") return check(report().path);
    if (action === "open-report") return openInspector(findingRows(report())[0]?.id);
    if (action === "previous") return step(-1);
    if (action === "next") return step(1);
    if (action === "close") {
      ui.qcOpen = false;
      return hooks.repaintOverlays();
    }
    if (action === "confirm") return resolve("confirmed_defect");
    if (action === "dismiss") return resolve("dismissed_intentional");
    if (action === "reset") return resolve("pending");
    return undefined;
  }

  function dispose() {
    for (const id of openPreviews) Promise.resolve(api.mediaPreviewClose?.(id)).catch(() => {});
    openPreviews.clear();
  }

  return { handle, openInspector, onJob, check, resolve, loadFrames, dispose };
}
