import { attempt } from "./load-attempt.js";
import { escapeHtml } from "./util.js";
import { jobKind, newestJobFor, stoppedKey, studioCalls, studioIds, studioStage } from "./chat-studio-model.js";
import { deliveryCheckRequest, draftRenderOptions, planOutputPath } from "./creator-plan-actions.js";
import { keyIntent } from "./creator-plan-keys.js";
import { renderStudioCard } from "./views/chat-studio-card.js";
import { planPhase } from "./views/creator-plan-model.js";
import { projectSourcePath } from "./views/creator-video-model.js";

const FINAL = new Set(["completed", "failed", "cancelled"]);
const baseName = (path) => String(path || "").split("/").pop() || "";
const stemOf = (file) => file.replace(/\.[^.]+$/, "") || "Draft";

/**
 * The Studio card in a chat. It reads which plan, render and delivery report the
 * run touched from the run's own transcript, then reads each of them from the
 * daemon, so it is right when the chat is opened again. It approves nothing by
 * itself: the plan is approved only by a click or key from the person, and a
 * render is only started after that or from "Looks good".
 *
 * `host` gives it the run: `getRecords()`, `getRun()`, `assistantName()` and
 * `cancel()`.
 */
export function bindStudioCard(main, ctx, host) {
  const thread = main.querySelector("[data-studio-slot]");
  const dock = main.querySelector("[data-studio-dock]");
  if (!thread || !dock) return null;
  const api = ctx.api;
  const memory = (ctx.state.studioCards ||= { dismissed: new Set(), qc: {}, watch: {}, ui: {} });
  const live = { plan: null, project: null, jobs: [], job: null, qc: null, error: "", signature: "" };
  const shown = { thread: "", dock: "" };
  const events = { listening: false, subscribed: false, unlisten: null };
  const preview = { id: "", url: "", output: "" };
  let notice = "";
  let busy = false;
  let disposed = false;

  function context(stage) {
    const file = baseName(projectSourcePath(live.project)) || live.project?.name || "your clip";
    const drafts = live.jobs.filter((job) => job.project_id === live.project?.project_id && jobKind(job) === "draft");
    return {
      assistant: host.assistantName(),
      fileName: file,
      stem: stemOf(file),
      draftNumber: Math.max(1, drafts.length),
      notice,
      preview: stage?.job?.output && preview.output === stage.job.output ? preview.url : "",
      ui: { draftFirst: ctx.state.preferences?.creator?.draft_first !== false, detailsOpen: memory.ui.detailsOpen },
    };
  }

  function currentStage() {
    const records = host.getRecords();
    return studioStage({
      ids: studioIds(records),
      calls: studioCalls(records),
      plan: live.plan,
      job: live.job,
      qc: live.qc,
      run: host.getRun(),
      dismissed: memory.dismissed,
    });
  }

  function paint() {
    if (disposed) return;
    const stage = currentStage();
    const card = stage ? renderStudioCard(stage, context(stage)) : "";
    const problem = live.error ? `<p class="sc-status" data-tone="error" role="alert">${escapeHtml(live.error)}</p>` : "";
    const next = { dock: stage?.kind === "plan" ? card : "", thread: (stage?.kind === "plan" ? "" : card) + problem };
    for (const slot of ["dock", "thread"]) {
      if (shown[slot] === next[slot]) continue;
      shown[slot] = next[slot];
      (slot === "dock" ? dock : thread).innerHTML = next[slot];
    }
  }

  async function readQc(output, ids) {
    const id = memory.qc[output] || (ids.output && ids.output === output ? ids.qcId : "");
    if (!id) return { value: null, error: "" };
    return attempt(api.mediaQcGet(id), null);
  }

  async function load(ids) {
    const errors = [];
    const planRead = ids.planId ? await attempt(api.editPlanGet(ids.planId), null) : { value: null, error: "" };
    if (planRead.error) errors.push(`The edit plan could not be read: ${planRead.error}`);
    live.plan = planRead.value;
    const projectId = live.plan?.project_id || ids.projectId;
    const [project, jobs] = projectId
      ? await Promise.all([attempt(api.mediaProjectGet(projectId), null), attempt(api.mediaJobsList(), [])])
      : [{ value: null, error: "" }, { value: [], error: "" }];
    if (project.error) errors.push(`The project could not be read: ${project.error}`);
    if (jobs.error) errors.push(`The renders could not be listed: ${jobs.error}`);
    live.project = project.value;
    live.jobs = Array.isArray(jobs.value) ? jobs.value : jobs.value?.jobs || [];
    live.job = projectId ? newestJobFor(live.jobs, projectId) : null;
    const qc = live.job ? await readQc(live.job.output, ids) : { value: null, error: "" };
    if (qc.error) errors.push(`The delivery check could not be read: ${qc.error}`);
    live.qc = qc.value;
    live.error = errors.join(" ");
  }

  async function refresh(force = false) {
    if (disposed) return;
    const records = host.getRecords();
    const ids = studioIds(records);
    const signature = [ids.planId, ids.projectId, ids.jobId, ids.qcId, studioCalls(records).length, host.getRun()?.terminal ? 1 : 0].join("|");
    if (force || signature !== live.signature) {
      live.signature = signature;
      await load(ids);
      if (disposed) return;
      await watchRender();
    }
    paint();
  }

  async function watchRender() {
    const active = live.job && !FINAL.has(live.job.state);
    if (!active || events.listening || disposed) return;
    events.listening = true;
    events.unlisten = await api.onMediaEvent((payload) => onMedia(payload));
    await api.mediaSubscribeEvents(0);
    events.subscribed = true;
  }

  async function stopWatching() {
    const { unlisten, subscribed } = events;
    Object.assign(events, { listening: false, subscribed: false, unlisten: null });
    if (typeof unlisten === "function") unlisten();
    if (subscribed) await api.mediaUnsubscribeEvents().catch(() => {});
  }

  function onMedia(payload) {
    const job = payload?.data;
    if (payload?.event !== "media.job" || !job || job.job_id !== live.job?.job_id) return;
    live.job = { ...live.job, ...job };
    if (FINAL.has(live.job.state)) safely(finished);
    paint();
  }

  async function finished() {
    await stopWatching();
    const job = live.job;
    const watched = memory.watch[job.job_id];
    delete memory.watch[job.job_id];
    if (job.state === "completed" && watched && job.output) await checkOutput(job.output);
    else await refresh(true);
  }

  async function checkOutput(output) {
    if (!output) throw new Error("There is no render to check yet.");
    notice = "Checking sound, sync and the safe zone…";
    paint();
    const zone = ctx.state.creatorUi?.safeZone || "none";
    const report = await api.mediaDeliveryCheck(deliveryCheckRequest(output, live.project, zone));
    memory.qc[output] = report.qc_id;
    notice = report.ready_for_delivery ? "Delivery check passed." : "Delivery check found things to look at.";
    await refresh(true);
  }

  async function startRender(planId, kind) {
    const hw = ctx.state.preferences?.creator?.hw_encoding || "auto";
    const result = await api.editPlanCutAndRender(planId, {
      output: planOutputPath(live.project, kind),
      options: kind === "draft" ? draftRenderOptions(live.project, hw) : { hw },
    });
    memory.watch[result.job.job_id] = true;
    notice = kind === "draft" ? "Draft render at 480p started." : "Final render started.";
    await refresh(true);
  }

  function openPlan(wanted) {
    const plan = live.plan;
    if (!plan || planPhase(plan) !== wanted) {
      throw new Error(wanted === "needs_you" ? "This plan is not waiting for your approval." : "Approve the plan first.");
    }
    return plan;
  }

  async function approveAndRender(kind) {
    const plan = openPlan("needs_you");
    if (plan.hard_no_audit?.passed === false) throw new Error("This plan breaks a hard-no rule, so it can't be approved yet.");
    await api.editPlanApprove(plan.edit_plan_id, { approved: true, decided_by: "user" });
    await startRender(plan.edit_plan_id, kind);
  }

  async function reject() {
    const plan = openPlan("needs_you");
    await api.editPlanApprove(plan.edit_plan_id, { approved: false, decided_by: "user" });
    notice = "";
    await refresh(true);
  }

  function composerHandoff(text) {
    const composer = main.querySelector("hutch-composer");
    if (text) composer?.setValue?.(text);
    composer?.focusInput?.();
  }

  function stop() {
    if (!host.getRun()?.terminal) host.cancel();
    if (live.plan) memory.dismissed.add(stoppedKey(live.plan));
    notice = "";
  }

  function openVideoStudio(findingId = "", inspect = false) {
    const projectId = live.project?.project_id || live.plan?.project_id || "";
    const ui = (ctx.state.creatorUi ||= {});
    ui.selectedProjectId = projectId;
    if (live.qc?.qc_id) Object.assign(ui, { qcId: live.qc.qc_id, qcProjectId: projectId });
    if (findingId) {
      const index = (live.qc?.findings || []).findIndex((finding) => finding.finding_id === findingId);
      ui.qcIndex = Math.max(0, index);
      ui.qcOpen = inspect && index >= 0;
    }
    ctx.navigate(`#/creator/${encodeURIComponent(projectId)}`);
  }

  async function play() {
    const output = live.job?.output;
    if (!output) return;
    if (preview.id) await api.mediaPreviewClose(preview.id).catch(() => {});
    const opened = await api.mediaPreviewOpen(output);
    if (!opened?.ok) throw new Error(opened?.error?.message || "The draft could not be opened for playback.");
    Object.assign(preview, { id: opened.preview_id, url: opened.url, output });
  }

  const ACTIONS = {
    "approve-draft": () => approveAndRender("draft"),
    "approve-render": () => approveAndRender("final"),
    "render-draft": () => startRender(openPlan("approved").edit_plan_id, "draft"),
    "render-final": () => startRender(openPlan("approved").edit_plan_id, "final"),
    "looks-good": () => startRender(openPlan("approved").edit_plan_id, "final"),
    reject,
    stop: async () => stop(),
    change: async () => composerHandoff(""),
    say: async (node) => composerHandoff(node.dataset.say || ""),
    "check-now": () => checkOutput(live.job?.output),
    "show-finding": async (node) => openVideoStudio(node.dataset.findingId, true),
    "open-check": async () => openVideoStudio(),
    "open-studio": async () => openVideoStudio(),
    play,
    "toggle-details": async () => {
      memory.ui.detailsOpen = memory.ui.detailsOpen === false;
    },
  };

  async function safely(task) {
    try {
      await task();
    } catch (error) {
      notice = error?.message || String(error);
    } finally {
      paint();
    }
  }

  async function guarded(task) {
    if (busy) return;
    busy = true;
    notice = "";
    await safely(task);
    busy = false;
  }

  const onClick = (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.studioAction);
    const run = node && ACTIONS[node.dataset.studioAction];
    if (run) guarded(() => run(node));
  };

  const onKey = (event) => {
    const card = event.target?.closest?.('[data-studio-card][data-studio-kind="plan"]');
    const intent = keyIntent({
      key: event.key, tag: event.target?.tagName, meta: event.metaKey, ctrl: event.ctrlKey, shift: event.shiftKey,
      onPlanCard: Boolean(card), planPhase: live.plan ? planPhase(live.plan) : "none", draftFirst: context().ui.draftFirst,
    });
    if (intent?.type !== "plan" || !ACTIONS[intent.action]) return;
    event.preventDefault();
    guarded(ACTIONS[intent.action]);
  };

  dock.addEventListener("click", onClick);
  thread.addEventListener("click", onClick);
  dock.addEventListener("keydown", onKey);

  refresh(true).catch((error) => {
    live.error = error?.message || String(error);
    paint();
  });

  return {
    update: () => refresh(false),
    dispose() {
      disposed = true;
      dock.removeEventListener("click", onClick);
      thread.removeEventListener("click", onClick);
      dock.removeEventListener("keydown", onKey);
      stopWatching();
      if (preview.id) api.mediaPreviewClose(preview.id).catch(() => {});
    },
  };
}
