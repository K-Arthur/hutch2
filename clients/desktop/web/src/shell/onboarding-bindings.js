import { providerById, providerModel, resolveStep } from "./onboarding-model.js";

let downloadTimer = 0;

function stopDownloadPoll() {
  if (downloadTimer) {
    window.clearInterval(downloadTimer);
    downloadTimer = 0;
  }
}

function uiFor(ctx) {
  const ui = (ctx.state.onboardingUi ||= {});
  ui.step = resolveStep(ctx.data.status, ui.step);
  ui.path ||= "key";
  return ui;
}

function setBusy(main, busy) {
  main.dataset.onboardingBusy = busy ? "true" : "false";
  main.querySelectorAll("hutch-button, button").forEach((button) => {
    if (busy) button.setAttribute("disabled", "");
  });
}

function downloadDom(main, snapshot) {
  const bar = main.querySelector(".onboarding-progress");
  const fill = main.querySelector(".onboarding-progress-fill");
  const message = main.querySelector("[data-download-message]");
  if (bar) bar.setAttribute("aria-valuenow", String(snapshot.percent ?? 0));
  if (fill) fill.style.width = `${snapshot.percent ?? 0}%`;
  if (message) message.textContent = snapshot.message || snapshot.status || "";
}

async function pollDownload(main, ctx) {
  stopDownloadPoll();
  downloadTimer = window.setInterval(async () => {
    if (!window.location.hash.startsWith("#/onboarding")) {
      stopDownloadPoll();
      return;
    }
    try {
      const snapshot = await ctx.api.downloadStatus();
      ctx.state.onboardingUi.download = snapshot;
      if (snapshot.status === "downloaded" || snapshot.status === "failed") {
        stopDownloadPoll();
        if (snapshot.status === "downloaded") {
          try {
            ctx.state.onboardingUi.local = await ctx.api.detectLocal();
          } catch (error) {
            ctx.showError(error);
          }
        }
        await ctx.refreshRoute();
        return;
      }
      downloadDom(main, snapshot);
    } catch (error) {
      stopDownloadPoll();
      ctx.showError(error);
    }
  }, 700);
}

async function connectKey(main, ctx, ui) {
  const provider = main.querySelector("[data-provider-select]")?.value || ui.provider || "openrouter";
  const model = main.querySelector("[data-provider-model]")?.value.trim() || providerModel(ctx.data.options, provider);
  const key = main.querySelector("[data-provider-key]")?.value || "";
  if (!key.trim()) {
    ctx.showError(new Error("Paste the provider key before connecting."));
    return;
  }
  ui.provider = provider;
  ui.model = model;
  ui.busy = true;
  setBusy(main, true);
  try {
    const result = await ctx.api.connectOwnKey(provider, key, model);
    ui.step = 2;
    ui.busy = false;
    ctx.state.info.onboarding = result.status;
    await ctx.refreshRoute();
  } catch (error) {
    ui.busy = false;
    await ctx.refreshRoute();
    ctx.showError(error);
  }
}

async function connectLocal(main, ctx, ui, node) {
  const provider = node.dataset.localUse;
  const model = node.dataset.localModel;
  const apiBase = node.dataset.localBase;
  ui.busy = true;
  setBusy(main, true);
  try {
    const result = await ctx.api.connectLocal(provider, apiBase, model);
    ui.step = 2;
    ui.busy = false;
    ctx.state.info.onboarding = result.status;
    await ctx.refreshRoute();
  } catch (error) {
    ui.busy = false;
    await ctx.refreshRoute();
    ctx.showError(error);
  }
}

async function saveWorkspace(main, ctx, ui) {
  const path = main.querySelector("[data-workspace-path]")?.value.trim();
  if (!path) {
    ctx.showError(new Error("Choose or type a workspace folder."));
    return;
  }
  ui.busy = true;
  setBusy(main, true);
  try {
    const result = await ctx.api.setWorkspace(path);
    ui.step = 3;
    ui.busy = false;
    ctx.state.info.onboarding = result.status;
    await ctx.refreshRoute();
  } catch (error) {
    ui.busy = false;
    await ctx.refreshRoute();
    ctx.showError(error);
  }
}

async function startPractice(main, ctx, ui) {
  ui.busy = true;
  setBusy(main, true);
  try {
    const result = await ctx.api.practiceStart();
    ui.busy = false;
    ui.step = 4;
    ctx.state.info.onboarding = result.status;
    await ctx.refreshRoute();
    ctx.navigate("#/approvals?practice=1");
  } catch (error) {
    ui.busy = false;
    await ctx.refreshRoute();
    ctx.showError(error);
  }
}

async function firstRun(main, ctx, ui) {
  const prompt = main.querySelector("[data-first-run-prompt]")?.value.trim();
  if (!prompt) {
    ctx.showError(new Error("Write a prompt for the first run."));
    return;
  }
  ui.busy = true;
  setBusy(main, true);
  try {
    const result = await ctx.api.firstRun(prompt);
    ui.busy = false;
    ui.firstRun = result;
    ui.step = 5;
    ctx.state.info.onboarding = result.status;
    await ctx.refreshRoute();
  } catch (error) {
    ui.busy = false;
    await ctx.refreshRoute();
    ctx.showError(error);
  }
}

export function bindOnboarding(main, ctx) {
  const ui = uiFor(ctx);
  const view = main.querySelector("[data-onboarding-view]");
  if (!view) return;
  main.dataset.onboardingBusy = ui.busy ? "true" : "false";
  main.querySelector("[data-provider-select]")?.addEventListener("change", async (event) => {
    ui.provider = event.target.value;
    ui.model = providerModel(ctx.data.options, ui.provider);
    await ctx.refreshRoute();
  });
  view.addEventListener("click", async (event) => {
    if (ui.busy) return;
    const keys = [
      "onboardingPlan",
      "onboardingPath",
      "onboardingGo",
      "connectKey",
      "detectLocal",
      "localSize",
      "localDownload",
      "localUse",
      "workspaceChoose",
      "onboardingWorkspaceNext",
      "onboardingPermissionsNext",
      "practiceStart",
      "practiceRefresh",
      "onboardingPracticeNext",
      "firstRun",
      "onboardingFinish",
      "onboardingSettings",
      "onboardingSkip",
    ];
    const node = event
      .composedPath()
      .find((item) => item?.dataset && keys.some((key) => item.dataset[key] !== undefined));
    if (!node) return;
    const data = node.dataset;
    if (data.onboardingPlan) {
      ui.path = "key";
      ui.step = 1;
      ui.provider = data.onboardingPlan;
      ui.model = providerModel(ctx.data.options, ui.provider);
      await ctx.refreshRoute();
      return;
    }
    if (data.onboardingPath !== undefined) {
      ui.path = data.onboardingPath;
      ui.step = data.onboardingPath === "key" ? 1 : ui.step;
      await ctx.refreshRoute();
      return;
    }
    if (data.onboardingGo) {
      ui.step = Number(data.onboardingGo);
      await ctx.refreshRoute();
      return;
    }
    if (data.connectKey !== undefined) {
      await connectKey(main, ctx, ui);
      return;
    }
    if (data.detectLocal !== undefined) {
      ui.busy = true;
      setBusy(main, true);
      try {
        ui.local = await ctx.api.detectLocal();
      } catch (error) {
        ctx.showError(error);
      }
      ui.busy = false;
      await ctx.refreshRoute();
      return;
    }
    if (data.localSize !== undefined) {
      const model = main.querySelector("[data-local-model-input]")?.value.trim();
      if (!model) {
        ctx.showError(new Error("Type an Ollama model name first."));
        return;
      }
      ui.localModel = model;
      try {
        ui.size = await ctx.api.localSize(model);
        ui.download = null;
        await ctx.refreshRoute();
      } catch (error) {
        ctx.showError(error);
      }
      return;
    }
    if (data.localDownload !== undefined) {
      const model = ui.size?.model || main.querySelector("[data-local-model-input]")?.value.trim();
      if (!model) return;
      const snapshot = await ctx.api.localDownload(model);
      ui.download = snapshot;
      await ctx.refreshRoute();
      await pollDownload(main, ctx);
      return;
    }
    if (data.localUse) {
      await connectLocal(main, ctx, ui, node);
      return;
    }
    if (data.workspaceChoose !== undefined) {
      try {
        const result = await ctx.api.chooseWorkspace();
        const input = main.querySelector("[data-workspace-path]");
        if (input) input.value = result.path;
      } catch (error) {
        ctx.showError(error);
      }
      return;
    }
    if (data.onboardingWorkspaceNext !== undefined) {
      await saveWorkspace(main, ctx, ui);
      return;
    }
    if (data.onboardingPermissionsNext !== undefined) {
      ui.step = 4;
      await ctx.refreshRoute();
      return;
    }
    if (data.practiceStart !== undefined) {
      await startPractice(main, ctx, ui);
      return;
    }
    if (data.practiceRefresh !== undefined) {
      await ctx.refreshRoute();
      return;
    }
    if (data.onboardingPracticeNext !== undefined) {
      ui.step = 5;
      await ctx.refreshRoute();
      return;
    }
    if (data.firstRun !== undefined) {
      await firstRun(main, ctx, ui);
      return;
    }
    if (data.onboardingFinish !== undefined || data.onboardingSettings !== undefined) {
      ctx.navigate(data.onboardingFinish !== undefined ? "#/chat/main" : "#/settings");
      return;
    }
    if (data.onboardingSkip !== undefined) {
      try {
        const result = await ctx.api.skipOnboarding();
        ctx.state.info.onboarding = result.status;
        ctx.navigate("#/chat/main");
      } catch (error) {
        ctx.showError(error);
      }
    }
  });
}
