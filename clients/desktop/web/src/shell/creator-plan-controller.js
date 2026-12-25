import { draftRenderOptions, planOutputPath, toastsAfter } from "./creator-plan-actions.js";
import { reviseChanges } from "./views/creator-plan-model.js";

/**
 * Plan decisions: approve, reject, render and revise. Approval is only ever
 * reached from the person's own click here; the agent tool bridge never offers
 * it, and nothing in this file approves on a timer or from a message.
 */
export function createPlanController(root, ctx, hooks) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});

  function plan() {
    const current = hooks.getPlan();
    if (!current) throw new Error("There is no edit plan to act on.");
    return current;
  }

  async function startRender(planId, kind) {
    const project = hooks.getProject();
    const hw = ctx.state.preferences?.creator?.hw_encoding || "auto";
    const draft = kind === "draft";
    const result = await api.editPlanCutAndRender(planId, {
      output: planOutputPath(project, kind),
      options: draft ? draftRenderOptions(project, hw) : { hw },
    });
    ui.planJobs = { ...(ui.planJobs || {}), [result.job.job_id]: { kind, planId } };
    hooks.trackJob(result.job);
    return result;
  }

  async function approveAndRender(kind) {
    const current = plan();
    await api.editPlanApprove(current.edit_plan_id, { approved: true, decided_by: "user" });
    await startRender(current.edit_plan_id, kind);
    hooks.toast(toastsAfter("approved", { draft: kind === "draft" }));
    await hooks.refresh(kind === "draft" ? "Plan approved. Draft render at 480p started." : "Plan approved. Render started.");
  }

  async function renderApproved(kind) {
    const current = plan();
    await startRender(current.edit_plan_id, kind);
    await hooks.refresh(kind === "draft" ? "Draft render at 480p started." : "Final render started.");
  }

  async function reject() {
    const current = plan();
    await api.editPlanApprove(current.edit_plan_id, { approved: false, decided_by: "user" });
    await hooks.refresh("Plan rejected. Nothing was cut.");
  }

  function toggleDetails() {
    ui.planDetailsOpen = ui.planDetailsOpen === false;
    const card = root.querySelector("[data-plan-card]");
    const details = card?.querySelector(".plan-details");
    const toggle = card?.querySelector('[data-plan-action="toggle-details"]');
    if (!details || !toggle) return;
    details.hidden = !ui.planDetailsOpen;
    toggle.setAttribute("aria-expanded", String(ui.planDetailsOpen));
    toggle.textContent = ui.planDetailsOpen ? "Hide details" : "Show details";
  }

  async function sendRevision(approveDiff) {
    const current = plan();
    const changes = reviseChanges(current, ui.revise || {});
    if (!changes.length) throw new Error("Change something first, then send it.");
    const result = await api.editPlanRevise(current.edit_plan_id, {
      base_plan_hash: current.plan_hash,
      changes,
      approve_diff: approveDiff,
      decided_by: "user",
    });
    ui.reviseOpen = false;
    ui.revise = {};
    const n = result?.diff?.affected_segments?.length ?? 0;
    const render = n ? `${n} segment${n === 1 ? "" : "s"} will re-render` : "no video needs to re-render";
    await hooks.refresh(`Plan updated: ${render}, ${approveDiff ? "you approved the difference" : "waiting for your approval"}.`);
  }

  async function handle(action) {
    if (action === "toggle-details") return toggleDetails();
    if (action === "approve-draft") return approveAndRender("draft");
    if (action === "approve-render") return approveAndRender("final");
    if (action === "render-draft") return renderApproved("draft");
    if (action === "render-final") return renderApproved("final");
    if (action === "reject") return reject();
    if (action === "request-changes") {
      ui.reviseOpen = true;
      return hooks.repaintOverlays();
    }
    return undefined;
  }

  return { handle, sendRevision, startRender };
}
