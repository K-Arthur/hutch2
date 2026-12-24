import { formatTimeUs, renderJobList } from "./views/creator-video.js";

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

  function setDecoder(label) {
    if (decoderPill) decoderPill.textContent = `Decoder: ${label}`;
  }

  function releaseMedia() {
    releaseVideoElement(video, activeState, api);
    setDecoder("released");
  }

  async function openPreview(target) {
    if (!target || activeState.disposed) return;
    releaseMedia();
    activeState.selectedFile = target;
    ui.selectedFile = target;
    setNotice(`Opening ${target}…`);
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
      setNotice(`Previewing ${opened.path || target} via HTTP Range 206.`);
    } catch (error) {
      setNotice(error?.message || String(error), "error");
    }
  }

  async function ensureProject() {
    if (activeState.project?.project_id) return activeState.project;
    if (!activeState.selectedFile) throw new Error("Select a workspace video first.");
    const name = activeState.selectedFile.split("/").pop() || "Video project";
    const created = await api.mediaProjectCreate({
      name,
      assets: [{ path: activeState.selectedFile }],
    });
    activeState.project = created;
    ui.selectedProjectId = created.project_id;
    return created;
  }

  async function applyOp(op, label) {
    const project = await ensureProject();
    const updated = await api.mediaProjectOp(project.project_id, {
      expected_revision: project.revision,
      op,
    });
    activeState.project = updated;
    ui.selectedProjectId = updated.project_id;
    setNotice(`${label} applied (revision ${updated.revision}).`);
    await ctx.refreshRoute();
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
    const idx = activeState.jobs.findIndex((item) => item.job_id === job.job_id);
    if (idx >= 0) activeState.jobs[idx] = { ...activeState.jobs[idx], ...job };
    else activeState.jobs.unshift(job);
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

  async function runAction(action) {
    try {
      if (action === "toggle-play" && video) {
        if (video.paused) await video.play?.();
        else video.pause?.();
      } else if (action === "toggle-mute" && video) {
        video.muted = !video.muted;
      } else if (action === "new-project") {
        await ensureProject();
        await ctx.refreshRoute();
      } else if (action === "trim-silence") {
        await applyOp({ type: "remove_silence", detect: true }, "Silence trim");
      } else if (action === "reframe-916") {
        const project = await ensureProject();
        const r1 = await api.mediaProjectOp(project.project_id, {
          expected_revision: project.revision,
          op: { type: "set_canvas", width: 1080, height: 1920, fps: "30/1" },
        });
        await api.mediaProjectOp(r1.project_id, {
          expected_revision: r1.revision,
          op: { type: "set_reframe", mode: "center" },
        });
        ui.safeZone = "vertical_universal";
        await ctx.refreshRoute();
        setNotice("Reframed canvas to 9:16 (1080×1920) with universal safe zone.");
      } else if (action === "generate-captions") {
        const project = await ensureProject();
        const src = activeState.selectedFile || project.assets?.[0]?.path;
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
        await ctx.refreshRoute();
        setNotice("Undid last timeline revision.");
      } else if (action === "render-export") {
        const project = await ensureProject();
        const hw = ctx.state.preferences?.creator?.hw_encoding || "auto";
        const stem = (activeState.selectedFile || "output").replace(/\.[^.]+$/, "").split("/").pop();
        const output = `renders/${stem}-studio.mp4`;
        const job = await api.mediaProjectRender(project.project_id, {
          kind: "final",
          output,
          options: { hw, captions: "both" },
        });
        activeState.jobs.unshift(job);
        updateJobList();
        await startSseIfNeeded();
        setNotice(`Render queued: ${output} (live SSE progress active).`);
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
  }

  function dispose() {
    if (activeState.disposed) return;
    activeState.disposed = true;
    stopSse();
    releaseMedia();
  }

  return {
    state: activeState,
    openPreview,
    releaseMedia,
    startSseIfNeeded,
    handleMediaEvent,
    runAction,
    cancelJob,
    updateTimecode,
    dispose,
  };
}

function isVerticalCanvas(project) {
  return Number(project?.canvas?.height || 0) > Number(project?.canvas?.width || 0);
}
