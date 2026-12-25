import { renderVideoGenDrawer } from "./views/creator-videogen-drawer.js";
import {
  buildGeneratePayload,
  defaultVideoGenDraft,
  estimateDraftUsd,
} from "./views/creator-videogen-model.js";

function ensureState(ui) {
  ui.videogen ||= {
    draft: defaultVideoGenDraft(),
    adapters: [],
    jobs: [],
    estimate: null,
  };
  ui.videogen.draft = defaultVideoGenDraft(ui.videogen.draft || {});
  return ui.videogen;
}

export function createVideoGenController(root, ctx, helpers) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});
  const state = ensureState(ui);

  function renderDrawer() {
    const existing = root.querySelector("[data-vgen-drawer]");
    const markup = renderVideoGenDrawer(state);
    if (!markup) {
      existing?.remove();
      return;
    }
    const tpl = document.createElement("template");
    tpl.innerHTML = markup;
    const next = tpl.content.firstElementChild;
    if (existing) existing.replaceWith(next);
    else root.appendChild(next);
  }

  async function refreshEstimate() {
    const payload = buildGeneratePayload(state.draft, state.adapters);
    if (!api.videogenEstimate) return;
    try {
      state.estimate = await api.videogenEstimate(payload);
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
    renderDrawer();
  }

  async function refreshMeta() {
    try {
      const [adaptersRes, jobsRes] = await Promise.all([
        api.videogenAdapters?.(),
        api.videogenJobsList?.(),
      ]);
      if (Array.isArray(adaptersRes?.adapters)) state.adapters = adaptersRes.adapters;
      if (Array.isArray(jobsRes?.jobs)) state.jobs = jobsRes.jobs;
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
    await refreshEstimate();
  }

  async function open() {
    state.draft.open = true;
    state.draft.promoteJobId = "";
    state.draft.stage = "draft";
    state.draft.resolution = "480p";
    state.draft.duration_s = Math.min(5, Number(state.draft.duration_s || 5));
    state.draft.confirmed = false;
    const selected = helpers.getSelectedFile?.() || "";
    if (selected && !state.draft.source_clip_path) {
      state.draft.source_clip_path = selected;
    }
    renderDrawer();
    await refreshMeta();
  }

  function close() {
    state.draft.open = false;
    state.draft.promoteJobId = "";
    state.draft.confirmed = false;
    renderDrawer();
  }

  function openPromote(jobId) {
    const job = state.jobs.find((j) => j.job_id === jobId);
    state.draft.open = true;
    state.draft.promoteJobId = jobId;
    state.draft.stage = "final";
    state.draft.resolution = "1080p";
    state.draft.confirmed = true;
    if (job?.seed != null) state.draft.seed = job.seed;
    if (job?.request?.prompt) state.draft.prompt = job.request.prompt;
    if (job?.request?.mode) state.draft.mode = job.request.mode;
    if (job?.request?.adapter) state.draft.adapter = job.request.adapter;
    renderDrawer();
    refreshEstimate();
  }

  function cancelPromote() {
    state.draft.promoteJobId = "";
    state.draft.stage = "draft";
    state.draft.resolution = "480p";
    state.draft.confirmed = false;
    renderDrawer();
    refreshEstimate();
  }

  async function submitDraft() {
    if (!String(state.draft.prompt || "").trim()) {
      helpers.setNotice("Enter a prompt before generating a 480p draft.", "error");
      return;
    }
    const payload = buildGeneratePayload(
      { ...state.draft, stage: "draft", resolution: "480p", confirmed: false },
      state.adapters,
    );
    try {
      const job = await api.videogenDraftSubmit(payload);
      if (job?.job_id) {
        state.jobs = [job, ...state.jobs.filter((j) => j.job_id !== job.job_id)];
        helpers.setNotice(`Submitted 480p draft ${job.job_id}.`);
      }
      await refreshEstimate();
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
  }

  async function confirmPromote() {
    const jobId = state.draft.promoteJobId;
    if (!jobId) return;
    const est = state.estimate?.estimate?.usd ?? estimateDraftUsd(state.draft, state.adapters);
    try {
      const promoted = await api.videogenJobPromote(jobId, {
        resolution: state.draft.resolution || "1080p",
        duration_s: Number(state.draft.duration_s || 5),
        confirmed: true,
        seed: state.draft.seed,
      });
      if (promoted?.job_id) {
        state.jobs = [promoted, ...state.jobs.filter((j) => j.job_id !== promoted.job_id)];
        helpers.setNotice(`Promoted ${jobId} → ${promoted.job_id} (${state.draft.resolution}, ~$${est.toFixed(2)}).`);
      }
      cancelPromote();
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
  }

  async function cancelJob(jobId) {
    try {
      const res = await api.videogenJobCancel(jobId);
      if (res?.job_id) {
        state.jobs = state.jobs.map((j) => (j.job_id === jobId ? res : j));
      }
      helpers.setNotice(`Cancelled generative job ${jobId}.`);
      renderDrawer();
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
  }

  async function insertJob(jobId) {
    try {
      const project = await helpers.ensureProject();
      await api.videogenJobInsert(jobId, {
        project_id: project.project_id,
        slot_kind: state.draft.slot_kind || "b_roll",
      });
      helpers.setNotice(`Inserted synthetic B-roll ${jobId} into timeline (provenance tagged).`);
      close();
      await ctx.refreshRoute();
    } catch (error) {
      helpers.setNotice(error?.message || String(error), "error");
    }
  }

  async function handleAction(action) {
    if (action === "close") close();
    else if (action === "cancel-promote") cancelPromote();
    else if (action === "submit-draft") await submitDraft();
    else if (action === "confirm-promote") await confirmPromote();
  }

  async function handleMode(mode) {
    state.draft.mode = mode;
    renderDrawer();
    await refreshEstimate();
  }

  function handleField(field, value, refresh = true) {
    state.draft[field] = value;
    if (refresh) refreshEstimate();
  }

  return {
    open,
    close,
    openPromote,
    cancelJob,
    insertJob,
    handleAction,
    handleMode,
    handleField,
  };
}
