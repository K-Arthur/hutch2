let ctxRef = null;
let apiRef = null;
let modelSubscribed = false;

function voiceUi(ctx) {
  const ui = (ctx.state.settingsUi ||= {});
  ui.voice ||= { jobs: {}, notice: "", error: "", busy: null };
  ui.voice.jobs ||= {};
  return ui.voice;
}

function setNotice(ctx, text) {
  const ui = voiceUi(ctx);
  ui.notice = text || "";
  ui.error = "";
}

function setError(ctx, message) {
  const ui = voiceUi(ctx);
  ui.error = message || "";
  ui.notice = "";
}

function subscribeModels(ctx) {
  if (modelSubscribed) return;
  modelSubscribed = true;
  ctx.api.voiceSubscribeModels?.(0).catch((error) => {
    modelSubscribed = false;
    setNotice(ctx, `Model progress stream unavailable: ${error?.message || error}`);
  });
}

export function stopVoiceModelStream() {
  ctxRef = null;
  if (!modelSubscribed) return;
  modelSubscribed = false;
  apiRef?.voiceUnsubscribeModels?.().catch(() => {});
}

function mb(bytes) {
  return Math.max(1, Math.round(Number(bytes || 0) / (1024 * 1024)));
}

function phaseText(job, percent) {
  if (job.phase === "verifying") return "Verifying checksum…";
  if (job.phase === "extracting") return "Extracting…";
  if (job.phase === "installed") return "Installed";
  if (job.phase === "failed" || job.state === "failed") return `Install failed: ${job.error || "unknown error"}`;
  return `Downloading ${mb(job.bytes_done)} MB of ${mb(job.bytes_total)} MB (${percent}%)`;
}

function updateModelDom(job, ctx) {
  const root = document.querySelector("[data-voice-settings]");
  if (!root) return;
  const row = [...root.querySelectorAll("[data-voice-model-row]")].find(
    (node) => node.dataset.voiceModelRow === job.model_id,
  );
  if (!row) return;
  const percent = job.bytes_total > 0
    ? Math.min(100, Math.round((job.bytes_done / job.bytes_total) * 100))
    : 0;
  const failed = job.state === "failed" || job.phase === "failed";
  const bar = row.querySelector("[data-voice-progress]");
  if (bar) {
    bar.style.width = `${failed ? 100 : percent}%`;
    bar.classList.toggle("is-error", failed);
  }
  const track = bar?.parentElement;
  if (track) track.setAttribute("aria-valuenow", String(failed ? 0 : percent));
  const label = row.querySelector("[data-voice-progress-label]");
  if (label) label.textContent = phaseText(job, percent);
  const status = row.querySelector("[data-voice-model-status]");
  if (status) {
    status.textContent = failed ? "Install failed" : `${job.phase || job.state || "downloading"} · ${percent}%`;
    status.dataset.tone = failed ? "error" : "primary";
  }
}

export function handleVoiceModelEvent(payload) {
  if (payload?.stream !== "model") return;
  const data = payload.data || {};
  if (!data.model_id) return;
  const job = {
    job_id: data.job_id || "",
    model_id: data.model_id,
    state: data.state || data.phase || "",
    phase: data.phase || data.state || "",
    bytes_done: Number(data.bytes_done || 0),
    bytes_total: Number(data.bytes_total || 0),
    error: data.error || null,
  };
  const ctx = ctxRef;
  if (ctx) {
    const ui = voiceUi(ctx);
    if (["installed", "failed"].includes(job.state)) delete ui.jobs[job.model_id];
    else ui.jobs[job.model_id] = job;
    updateModelDom(job, ctx);
    if (["installed", "failed"].includes(job.state)) {
      ctx.refreshRoute?.().catch?.(() => {});
    }
  }
}

async function handlePrefChoice(ctx, choice) {
  if (choice.disabled) return;
  const field = choice.dataset.voicePrefChoice;
  const value = choice.dataset.voicePrefValue;
  try {
    ctx.state.preferences = await ctx.api.preferencesPatch({ voice: { [field]: value } });
    setNotice(ctx, field === "session_mode" ? "Saved conversation mode for the next voice session." : "Saved voice provider.");
  } catch (error) {
    setError(ctx, `Could not save voice preference: ${error?.message || error}`);
  }
  await ctx.refreshRoute();
}

async function handleInstall(ctx, modelId) {
  const ui = voiceUi(ctx);
  if (ui.busy) return;
  ui.busy = modelId;
  setNotice(ctx, `Starting opt-in install for ${modelId}…`);
  await ctx.refreshRoute();
  try {
    const job = await ctx.api.voiceInstallModel(modelId);
    ui.jobs[modelId] = {
      ...job,
      model_id: job?.model_id || modelId,
      state: job?.state || "downloading",
      phase: job?.phase || "downloading",
    };
    subscribeModels(ctx);
    setNotice(ctx, `Installing ${modelId}. Progress is streamed from the daemon; nothing else downloads.`);
  } catch (error) {
    setError(ctx, `Install failed: ${error?.message || error}`);
  } finally {
    ui.busy = null;
    await ctx.refreshRoute();
  }
}

async function handleDeviceChange(ctx, root) {
  const input = root.querySelector('[data-voice-device="input"]')?.value || null;
  const output = root.querySelector('[data-voice-device="output"]')?.value || null;
  try {
    await ctx.api.voiceSelectDevices(input, output);
    setNotice(ctx, "Saved audio devices. The next voice session uses them.");
  } catch (error) {
    setError(ctx, `Could not select devices: ${error?.message || error}`);
  }
  await ctx.refreshRoute();
}

export function bindVoiceSettings(main, ctx) {
  const root = main.querySelector("[data-voice-settings]");
  if (!root) return;
  ctxRef = ctx;
  apiRef = ctx.api;
  voiceUi(ctx);
  subscribeModels(ctx);
  root.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const choice = path.find((node) => node?.dataset?.voicePrefChoice);
    if (choice) return handlePrefChoice(ctx, choice);
    const install = path.find((node) => node?.dataset?.voiceInstallModel);
    if (install) return handleInstall(ctx, install.dataset.voiceInstallModel);
    if (path.find((node) => node?.dataset?.voiceRefresh !== undefined)) {
      setNotice(ctx, "Checking the live daemon voice state…");
      await ctx.refreshRoute();
    }
  });
  root.addEventListener("change", async (event) => {
    if (event.target?.closest?.("[data-voice-device]")) await handleDeviceChange(ctx, root);
  });
}
