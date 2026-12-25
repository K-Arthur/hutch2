import { formatTimeUs, renderJobList } from "./views/creator-video.js";
import { createVideoGenController } from "./creator-videogen-controller.js";
import { createStageController } from "./creator-stage-controller.js";
import { planSilenceRemoval } from "./creator-silence.js";
import { stashNotice, takeNotice } from "./creator-notice.js";
import { findProjectForFile } from "./creator-project.js";
import { reframeOps } from "./creator-reframe.js";
import { upsertJob } from "./creator-jobs.js";
import { projectMatchesFile, projectSourcePath } from "./views/creator-video-model.js";

function isActiveJob(job) {
  return ["queued", "probing", "rendering"].includes(String(job?.state || ""));
}

/**
 * Releases `<video>` decoder buffers, blob URLs, caption tracks, and loopback
 * preview server tokens immediately so WebKitGTK RAM returns to baseline.
 */
export function releaseVideoElement(video, activeState, api) {
  if (video) {
    try {
      video.pause();
    } catch {
      // Ignore pause errors on detached elements.
    }
    video.querySelectorAll?.("track")?.forEach((track) => track.remove());
    video.removeAttribute?.("src");
    try {
      video.load?.();
    } catch {
      // Ignore load errors in non-DOM test stubs.
    }
  }
  if (activeState.blobUrl && typeof URL !== "undefined" && URL.revokeObjectURL) {
    try {
      URL.revokeObjectURL(activeState.blobUrl);
    } catch {
      // Ignore already-revoked blob URLs.
    }
    activeState.blobUrl = "";
  }
  if (activeState.previewId) {
    const id = activeState.previewId;
    activeState.previewId = "";
    Promise.resolve(api?.mediaPreviewClose?.(id)).catch(() => {});
  }
}

export function createCreatorVideoController(root, ctx) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});
  const creator = ctx.data?.creator || {};
  const video = root.querySelector("[data-creator-video]");
  const notice = root.querySelector("[data-creator-notice]");
  const decoderPill = root.querySelector("[data-creator-decoder]");
  const timecode = root.querySelector("[data-creator-timecode]");
  const seek = root.querySelector("[data-creator-seek]");
  const jobListEl = root.querySelector("[data-creator-job-list]");
  const emptyEl = root.querySelector("[data-creator-stage-empty]");
  const activeState = {
    previewId: "",
    blobUrl: "",
    disposed: false,
    sseActive: false,
    jobs: Array.isArray(creator.jobs) ? [...creator.jobs] : [],
    project: creator.activeProject || null,
    selectedFile: root.dataset.selectedFile || "",
  };

  function setNotice(text, tone = "") {
    if (!notice) return;
    notice.textContent = text;
    notice.dataset.tone = tone;
  }

  // A confirmation set just before a route refresh would vanish with the old DOM,
  // so it is stashed and shown by the next controller. Preview chatter must not
  // overwrite it.
  const restored = takeNotice(ui);
  let holdNotice = Boolean(restored);
  if (restored) setNotice(restored.text, restored.tone);

  function previewNotice(text) {
    if (!holdNotice) setNotice(text);
  }

  async function refreshWithNotice(text, tone = "") {
    stashNotice(ui, text, tone);
    setNotice(text, tone);
    await ctx.refreshRoute();
  }

  function setDecoder(label) {
    if (decoderPill) decoderPill.textContent = `Decoder: ${label}`;
  }

  const videogen = createVideoGenController(root, ctx, {
    ensureProject,
    setNotice,
    getSelectedFile: () => activeState.selectedFile,
  });

  const stage = createStageController(root, ctx, {
    getProject: () => activeState.project,
    getSelectedFile: () => activeState.selectedFile,
    setNotice,
  });

  function releaseMedia() {
    releaseVideoElement(video, activeState, api);
    setDecoder("released");
  }

  async function openPreview(target) {
    if (!target || activeState.disposed) return;
    releaseMedia();
    activeState.selectedFile = target;
    ui.selectedFile = target;
    previewNotice(`Opening ${target}…`);
    try {
      const opened = await api.mediaPreviewOpen(target);
      if (activeState.disposed) {
        if (opened?.preview_id) api.mediaPreviewClose?.(opened.preview_id);
        return;
      }
      if (!opened?.ok || !opened.url) {
        setNotice(opened?.message || "Could not preview that media file.", "error");
        if (emptyEl) emptyEl.hidden = false;
        return;
      }
      activeState.previewId = opened.preview_id;
      if (video) {
        video.src = opened.url;
        video.load?.();
      }
      if (emptyEl) emptyEl.hidden = true;
      const lbl = root.querySelector("[data-creator-active-label]");
      if (lbl) lbl.textContent = opened.path || target;
      setDecoder("ready");
      previewNotice(`Previewing ${opened.path || target} via HTTP Range 206.`);
      holdNotice = false;
    } catch (error) {
      setNotice(error?.message || String(error), "error");
    }
  }

  async function ensureProject() {
    const file = activeState.selectedFile;
    if (activeState.project?.project_id && projectMatchesFile(activeState.project, file)) {
      return activeState.project;
    }
    if (!file) throw new Error("Select a workspace video first.");
    const name = file.split("/").pop() || "Video project";
    const project =
      (await findProjectForFile(api, creator.projects, file)) ||
      (await api.mediaProjectCreate({ name, assets: [{ path: file }] }));
    activeState.project = project;
    ui.selectedProjectId = project.project_id;
    return project;
  }

  async function applyOp(op, label) {
    const project = await ensureProject();
    const updated = await api.mediaProjectOp(project.project_id, {
      expected_revision: project.revision,
      op,
    });
    activeState.project = updated;
    ui.selectedProjectId = updated.project_id;
    await refreshWithNotice(`${label} applied (revision ${updated.revision}).`);
  }

  // Applies ops in order, chaining revisions. The route is refreshed even when an
  // op fails midway so the screen always shows what the daemon really holds.
  async function applyOps(ops, doneText) {
    let project = await ensureProject();
    let failure = null;
    try {
      for (const op of ops) {
        project = await api.mediaProjectOp(project.project_id, { expected_revision: project.revision, op });
      }
    } catch (error) {
      failure = error;
    }
    activeState.project = project;
    ui.selectedProjectId = project.project_id;
    if (failure) {
      await refreshWithNotice(`${failure.message || failure} (the timeline kept the steps that succeeded).`, "error");
      return;
    }
    await refreshWithNotice(doneText);
  }

  async function startSseIfNeeded() {
    if (activeState.disposed || activeState.sseActive) return;
    if (!activeState.jobs.some(isActiveJob)) return;
    activeState.sseActive = true;
    try {
      await api.mediaSubscribeEvents(0);
    } catch {
      activeState.sseActive = false;
    }
  }

  function stopSse() {
    if (!activeState.sseActive) return;
    activeState.sseActive = false;
    Promise.resolve(api.mediaUnsubscribeEvents?.()).catch(() => {});
  }

  function updateJobList() {
    if (jobListEl) jobListEl.innerHTML = renderJobList(activeState.jobs);
  }

  function handleMediaEvent(payload) {
    if (activeState.disposed || !payload?.data) return;
    if (payload.event !== "media.job") return;
    const job = payload.data;
    activeState.jobs = upsertJob(activeState.jobs, job);
    updateJobList();
    if (job.state === "completed" && job.output) {
      setNotice(`Render completed: ${job.output}.`);
    } else if (job.state === "cancelled") {
      setNotice(`Render cancelled: ${job.job_id}.`);
    } else if (job.state === "failed") {
      setNotice(`Render failed: ${job.error?.message || job.job_id}.`, "error");
    }
    if (!activeState.jobs.some(isActiveJob)) stopSse();
  }

  async function runAction(action, source) {
    holdNotice = false;
    try {
      if (action === "toggle-keep-safe") {
        stage.toggleKeepSafe();
      } else if (action === "extract-thumbnail") {
        await stage.extractThumbnail(video);
      } else if (action === "dismiss-thumbnail") {
        stage.dismissThumbnail();
      } else if (action === "copy-thumbnail-path") {
        await stage.copyThumbnailPath(source?.dataset?.path || "");
      } else if (action === "toggle-play" && video) {
        if (video.paused) await video.play?.();
        else video.pause?.();
      } else if (action === "toggle-mute" && video) {
        video.muted = !video.muted;
      } else if (action === "new-project") {
        await ensureProject();
        await ctx.refreshRoute();
      } else if (action === "trim-silence") {
        const project = await ensureProject();
        setNotice("Detecting silences…");
        const plan = await planSilenceRemoval(api, projectSourcePath(project) || activeState.selectedFile);
        if (!plan.op) {
          setNotice(plan.message);
          return;
        }
        await applyOp(plan.op, plan.label);
      } else if (action === "reframe-916") {
        const project = await ensureProject();
        ui.safeZone = "vertical_universal";
        await applyOps(reframeOps(project), "Reframed canvas to 9:16 (1080×1920) with universal safe zone.");
      } else if (action === "generate-captions") {
        const project = await ensureProject();
        const src = projectSourcePath(project) || activeState.selectedFile;
        setNotice("Analyzing audio for captions…");
        const analysis = await api.mediaAnalyze({ path: src });
        const words = analysis?.words || analysis?.transcript?.words || [];
        if (!words.length) {
          setNotice("Whisper returned no word timestamps (model may not be installed). Configure whisper_bin/whisper_model or add cues manually.", "error");
          return;
        }
        await applyOp({ type: "set_captions", words }, "Generated captions");
      } else if (action === "undo") {
        const project = await ensureProject();
        await api.mediaProjectUndo(project.project_id, { expected_revision: project.revision });
        await refreshWithNotice("Undid last timeline revision.");
      } else if (action === "open-videogen") {
        await videogen.open();
      } else if (action === "render-export") {
        const request = stage.exportRequest();
        const project = await ensureProject();
        const job = await api.mediaProjectRender(project.project_id, {
          kind: "final",
          output: request.output,
          options: request.options,
        });
        activeState.jobs = upsertJob(activeState.jobs, job);
        updateJobList();
        await startSseIfNeeded();
        setNotice(`${request.preset.label} render queued: ${request.output} (live SSE progress active).`);
      } else if (action === "schedule-post") {
        const completed = activeState.jobs.find((j) => j.state === "completed" && j.output);
        const mediaPath = completed?.output || activeState.selectedFile;
        const plan = await api.studioPlanCreate({
          campaign: { name: `Video: ${mediaPath.split("/").pop() || "Cut"}` },
        });
        await api.studioItemAdd(plan.plan_id, {
          platform: isVerticalCanvas(activeState.project) ? "youtube_short" : "youtube_long",
          publish_mode: "dry_run",
          copy: { title: mediaPath.split("/").pop() || "Studio cut", description: "" },
          media: { path: mediaPath },
        });
        ctx.state.studioUi = { planId: plan.plan_id };
        ctx.navigate?.("#/studio");
      }
    } catch (error) {
      setNotice(error?.message || String(error), "error");
    }
  }

  async function cancelJob(jobId) {
    try {
      await api.mediaJobCancel(jobId);
      setNotice(`Requested cancel for ${jobId}.`);
    } catch (error) {
      setNotice(error?.message || String(error), "error");
    }
  }

  function updateTimecode() {
    if (!timecode || !video) return;
    const cur = formatTimeUs((video.currentTime || 0) * 1_000_000);
    const dur = formatTimeUs(Number.isFinite(video.duration) ? video.duration * 1_000_000 : 0);
    timecode.textContent = `${cur} / ${dur}`;
    if (seek && Number.isFinite(video.duration) && video.duration > 0) {
      seek.value = String(Math.round((video.currentTime / video.duration) * 1000));
    }
  }

  function seekTo(permille) {
    if (!video || !Number.isFinite(video.duration) || video.duration <= 0) return;
    video.currentTime = (Number(permille) / 1000) * video.duration;
  }

  function dispose() {
    if (activeState.disposed) return;
    activeState.disposed = true;
    stopSse();
    releaseMedia();
  }

  return {
    state: activeState,
    stage,
    videogen,
    openPreview,
    releaseMedia,
    startSseIfNeeded,
    handleMediaEvent,
    runAction,
    cancelJob,
    updateTimecode,
    seekTo,
    dispose,
  };
}

function isVerticalCanvas(project) {
  return Number(project?.canvas?.height || 0) > Number(project?.canvas?.width || 0);
}
