import { setTheme } from "./theme.js";

function settingsUi(ctx) {
  const ui = (ctx.state.settingsUi ||= {});
  ui.busy ||= {};
  ui.testResults ||= {};
  ui.notices ||= {};
  return ui;
}

async function saveProviderKey(main, ctx, providerId) {
  const ui = settingsUi(ctx);
  const keyInput = main.querySelector(`[data-settings-key-input="${providerId}"]`);
  const modelInput = main.querySelector(`[data-settings-model-input="${providerId}"]`);
  const key = keyInput?.value || "";
  const model = modelInput?.value || "";
  if (keyInput) keyInput.value = "";
  if (!key.trim()) {
    ui.notices.providers = "Paste a provider key before adding or replacing it.";
    await ctx.refreshRoute();
    return;
  }
  ui.busy.provider = providerId;
  ui.notices.providers = "";
  await ctx.refreshRoute();
  try {
    await ctx.api.settingsSaveKey(providerId, key, model);
    delete ui.testResults[providerId];
    ui.notices.providers = `Stored the key for ${providerId} in the OS keychain and proved it with a real test call.`;
  } catch (error) {
    delete ui.testResults[providerId];
    ui.notices.providers = `Key save failed for ${providerId}: ${error?.message || String(error)}`;
  } finally {
    ui.busy.provider = null;
    await ctx.refreshRoute();
  }
}

async function testProviderKey(ctx, providerId) {
  const ui = settingsUi(ctx);
  ui.busy.provider = providerId;
  ui.notices.providers = "";
  await ctx.refreshRoute();
  try {
    ui.testResults[providerId] = await ctx.api.settingsTestKey(providerId);
  } catch (error) {
    ui.testResults[providerId] = { error: error?.message || String(error) };
  } finally {
    ui.busy.provider = null;
    await ctx.refreshRoute();
  }
}

async function removeProviderKey(ctx, providerId) {
  const ui = settingsUi(ctx);
  ui.busy.provider = providerId;
  ui.notices.providers = "";
  await ctx.refreshRoute();
  try {
    const result = await ctx.api.settingsRemoveKey(providerId);
    delete ui.testResults[providerId];
    ui.notices.providers = `Removed the key reference for ${providerId}; key material left the OS keychain (${(result.removed_keys || []).length} entr${
      (result.removed_keys || []).length === 1 ? "y" : "ies"
    }).`;
  } catch (error) {
    ui.notices.providers = `Key removal failed for ${providerId}: ${error?.message || String(error)}`;
  } finally {
    ui.busy.provider = null;
    await ctx.refreshRoute();
  }
}

async function runExport(ctx) {
  const ui = settingsUi(ctx);
  ui.busy.export = true;
  ui.exportError = "";
  await ctx.refreshRoute();
  try {
    ui.exportResult = await ctx.api.exportEverything();
  } catch (error) {
    ui.exportResult = null;
    ui.exportError = error?.message || String(error);
  } finally {
    ui.busy.export = false;
    await ctx.refreshRoute();
  }
}

async function runDelete(main, ctx) {
  const ui = settingsUi(ctx);
  const phrase = ctx.data?.settings?.delete_confirmation || "DELETE EVERYTHING";
  const input = main.querySelector("[data-delete-confirm-input]");
  const typed = input?.value || "";
  if (typed !== phrase) {
    ui.deleteError = `Type ${phrase} exactly to confirm. Nothing was deleted.`;
    await ctx.refreshRoute();
    return;
  }
  ui.busy.delete = true;
  ui.deleteError = "";
  await ctx.refreshRoute();
  try {
    const result = await ctx.api.deleteEverything(phrase);
    ui.deleteResult = result;
    if (ctx.state.info) ctx.state.info.onboarding = result.status;
    ui.notices.providers = "";
    ui.testResults = {};
    ui.exportResult = null;
    ui.busy.delete = false;
    ctx.state.settingsUi = ui;
    await ctx.refreshAll();
  } catch (error) {
    ui.deleteError = error?.message || String(error);
    ui.busy.delete = false;
    await ctx.refreshRoute();
  }
}

function bindProviderEvents(main, ctx) {
  const view = main.querySelector("[data-settings-providers]");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const node = event
      .composedPath()
      .find((item) => item?.dataset && (item.dataset.settingsSaveKey || item.dataset.settingsTestKey || item.dataset.settingsRemoveKey));
    if (!node) return;
    const ui = settingsUi(ctx);
    if (ui.busy.provider) return;
    const data = node.dataset;
    if (data.settingsSaveKey) await saveProviderKey(main, ctx, data.settingsSaveKey);
    else if (data.settingsTestKey) await testProviderKey(ctx, data.settingsTestKey);
    else if (data.settingsRemoveKey) await removeProviderKey(ctx, data.settingsRemoveKey);
  });
}

function bindExportEvents(main, ctx) {
  const panel = main.querySelector("[data-settings-export]");
  if (!panel) return;
  panel.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action === "export-everything");
    if (!node) return;
    const ui = settingsUi(ctx);
    if (ui.busy.export) return;
    await runExport(ctx);
  });
}

function bindDeleteEvents(main, ctx) {
  const panel = main.querySelector("[data-settings-delete]");
  if (!panel) return;
  const phrase = ctx.data?.settings?.delete_confirmation || "DELETE EVERYTHING";
  const input = panel.querySelector("[data-delete-confirm-input]");
  const button = panel.querySelector('[data-action="delete-everything"]');
  const sync = () => {
    if (!button) return;
    if (input?.value === phrase) button.removeAttribute("disabled");
    else button.setAttribute("disabled", "");
  };
  input?.addEventListener("input", sync);
  sync();
  panel.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action === "delete-everything");
    if (!node) return;
    const ui = settingsUi(ctx);
    if (ui.busy.delete) return;
    await runDelete(main, ctx);
  });
}

function bindThemeEvents(main, ctx) {
  main.querySelectorAll("[data-theme-choice]").forEach((button) => {
    button.addEventListener("click", () => {
      const choice = button.dataset.themeChoice;
      setTheme(choice);
      ctx.state.theme = choice;
      main.querySelectorAll("[data-theme-choice]").forEach((item) => {
        item.setAttribute("aria-pressed", String(item === button));
      });
    });
  });
}

export function bindSettings(main, ctx) {
  if (!main.querySelector("[data-settings-view]")) return;
  bindProviderEvents(main, ctx);
  bindExportEvents(main, ctx);
  bindDeleteEvents(main, ctx);
  bindThemeEvents(main, ctx);
}
