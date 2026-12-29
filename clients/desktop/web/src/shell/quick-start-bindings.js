import { readyMadeTask } from "./ready-made-tasks.js";

// The quick start's steps are the same daemon calls the full setup makes:
// default workspace, Ollama detection and download, a tested local
// connection (or a tested Groq key), then onboarding_complete. The chosen
// ready-made task is then sent in the main chat like any typed message.

const OLLAMA_BASE = "http://127.0.0.1:11434/v1";
const timers = { download: 0, watch: 0 };

function stop(name) {
  if (timers[name]) {
    window.clearInterval(timers[name]);
    timers[name] = 0;
  }
}

function onOnboarding() {
  return window.location.hash.startsWith("#/onboarding");
}

function message(error) {
  return `Hutch couldn't finish getting ready: ${error?.message || String(error)}`;
}

export async function loadQuickStart(ctx) {
  const quick = ctx.state.onboardingUi.quick;
  if (quick.starter || quick.loading) return;
  quick.loading = true;
  try {
    quick.starter = await ctx.api.onboardingStarter();
    quick.size = await ctx.api.localSize(quick.starter.model).catch(() => null);
  } catch (error) {
    quick.error = message(error);
  }
  quick.loading = false;
  await ctx.refreshRoute();
}

function hasModel(detected, model) {
  return (detected?.ollama?.models || []).some((item) => item.id === model || item.id === `${model}:latest`);
}

function startTask(ctx, quick) {
  stop("download");
  stop("watch");
  ctx.state.pendingStart = { taskId: quick.taskId || "plan-week" };
  ctx.state.onboardingUi = {};
  ctx.navigate("#/chat/main");
}

async function finish(ctx, quick, connectResult) {
  quick.connected = true;
  ctx.state.info.onboarding = connectResult.status;
  const done = await ctx.api.completeOnboarding();
  ctx.state.info.onboarding = done.status;
  startTask(ctx, quick);
}

async function ensureWorkspace(ctx, quick) {
  if (quick.workspace) return;
  const result = await ctx.api.useDefaultWorkspace();
  quick.workspace = result.path;
  ctx.state.info.onboarding = result.status;
}

function watchForOllama(ctx, quick) {
  stop("watch");
  timers.watch = window.setInterval(async () => {
    if (!onOnboarding() || quick.phase !== "need-app") return stop("watch");
    const detected = await ctx.api.detectLocal().catch(() => null);
    if (detected?.ollama?.running) {
      stop("watch");
      await prepare(ctx, quick);
    }
  }, 4000);
}

function showDownload(main, snapshot) {
  const bar = main.querySelector(".quick-start .onboarding-progress");
  const fill = main.querySelector(".quick-start .onboarding-progress-fill");
  const note = main.querySelector("[data-quick-download-note]");
  if (bar) bar.setAttribute("aria-valuenow", String(snapshot.percent ?? 0));
  if (fill) fill.style.width = `${snapshot.percent ?? 0}%`;
  if (note && snapshot.message) note.textContent = snapshot.message;
}

function waitForDownload(ctx, quick) {
  return new Promise((resolve, reject) => {
    stop("download");
    timers.download = window.setInterval(async () => {
      if (!onOnboarding()) {
        stop("download");
        reject(new Error("Setup was left before the starter AI finished downloading."));
        return;
      }
      try {
        const snapshot = await ctx.api.downloadStatus();
        quick.download = snapshot;
        const main = document.querySelector("main") || document;
        showDownload(main, snapshot);
        if (snapshot.status === "downloaded") {
          stop("download");
          resolve();
        } else if (snapshot.status === "failed") {
          stop("download");
          reject(new Error(snapshot.message || "The starter AI download failed."));
        }
      } catch (error) {
        stop("download");
        reject(error);
      }
    }, 700);
  });
}

async function prepare(ctx, quick) {
  quick.phase = "preparing";
  quick.error = "";
  await ctx.refreshRoute();
  try {
    await ensureWorkspace(ctx, quick);
    await ctx.refreshRoute();
    const detected = await ctx.api.detectLocal();
    if (!detected?.ollama?.running) {
      quick.phase = "need-app";
      await ctx.refreshRoute();
      watchForOllama(ctx, quick);
      return;
    }
    const model = quick.starter.model;
    if (!hasModel(detected, model)) {
      quick.download = await ctx.api.localDownload(model);
      await ctx.refreshRoute();
      await waitForDownload(ctx, quick);
    }
    const result = await ctx.api.connectLocal("ollama", OLLAMA_BASE, model);
    await finish(ctx, quick, result);
  } catch (error) {
    quick.error = message(error);
    await ctx.refreshRoute();
  }
}

async function connectGroq(main, ctx, quick) {
  const key = main.querySelector("[data-quick-groq-key]")?.value || "";
  if (!key.trim()) {
    quick.error = "Paste the key from Groq first.";
    await ctx.refreshRoute();
    return;
  }
  quick.busy = true;
  quick.error = "";
  await ctx.refreshRoute();
  try {
    await ensureWorkspace(ctx, quick);
    const result = await ctx.api.connectOwnKey("groq", key, "");
    quick.busy = false;
    await finish(ctx, quick, result);
  } catch (error) {
    quick.busy = false;
    quick.error = `Hutch couldn't connect to Groq with that key: ${error?.message || String(error)}`;
    await ctx.refreshRoute();
  }
}

function leaveForFullSetup(ctx, path) {
  stop("watch");
  const ui = ctx.state.onboardingUi;
  ui.advanced = true;
  ui.path = path;
  ui.step = 1;
}

export function bindQuickStart(main, ctx) {
  const ui = ctx.state.onboardingUi;
  const quick = ui.quick;
  const view = main.querySelector("[data-quick-start]");
  if (!view) return;
  if (!quick.starter && !quick.error) loadQuickStart(ctx);
  view.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset && Object.keys(item.dataset).some((key) => key.startsWith("quick")));
    if (!node || quick.busy) return;
    const data = node.dataset;
    if (data.quickTask) {
      quick.taskId = data.quickTask;
      await ctx.refreshRoute();
    } else if (data.quickGo !== undefined) {
      if (quick.starter && readyMadeTask(quick.taskId || "plan-week")) await prepare(ctx, quick);
    } else if (data.quickOpen) {
      await ctx.api.onboardingOpenSite(data.quickOpen).catch((error) => ctx.showError(error));
    } else if (data.quickGroq !== undefined) {
      stop("watch");
      quick.phase = "groq";
      quick.error = "";
      await ctx.refreshRoute();
    } else if (data.quickGroqCheck !== undefined) {
      await connectGroq(main, ctx, quick);
    } else if (data.quickNeedApp !== undefined) {
      stop("download");
      quick.phase = "need-app";
      quick.error = "";
      await ctx.refreshRoute();
      watchForOllama(ctx, quick);
    } else if (data.quickBack !== undefined) {
      stop("watch");
      quick.phase = "welcome";
      await ctx.refreshRoute();
    } else if (data.quickPaid !== undefined || data.quickAdvanced !== undefined || data.quickChange !== undefined) {
      leaveForFullSetup(ctx, data.quickChange !== undefined ? "local" : "key");
      await ctx.refreshRoute();
    }
  });
}
