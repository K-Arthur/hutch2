import { navigate } from "./router.js";
import { setTheme } from "./theme.js";
import { applyAppearance } from "./appearance.js";
import { openChannelModal, openRuleEditModal } from "./settings-modals.js";
import { bindSubscriptionEvents } from "./settings-subscriptions-bind.js";
import { bindVoiceSettings } from "./settings-voice-bind.js";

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
    button.addEventListener("click", async () => {
      const choice = button.dataset.themeChoice;
      setTheme(choice);
      ctx.state.theme = choice;
      main.querySelectorAll("[data-theme-choice]").forEach((item) => {
        item.setAttribute("aria-pressed", String(item === button));
      });
      try {
        ctx.state.preferences = await ctx.api.preferencesPatch({ appearance: { theme: choice } });
      } catch (_) {}
    });
  });
}

function setNested(obj, path, value) {
  const [head, tail] = String(path).split(".");
  if (!head || !tail) return obj;
  obj[head] = { [tail]: value };
  return obj;
}

function bindPreferencesEvents(main, ctx) {
  const view = main.querySelector("[data-settings-view]");
  if (!view) return;

  view.addEventListener("click", async (event) => {
    const sw = event.composedPath().find((n) => n?.dataset?.prefToggle);
    if (sw) {
      const next = sw.getAttribute("aria-checked") !== "true";
      sw.setAttribute("aria-checked", String(next));
      try {
        ctx.state.preferences = await ctx.api.preferencesPatch(setNested({}, sw.dataset.prefToggle, next));
      } catch (err) { ctx.showError?.(err); }
      return;
    }

    const prefSeg = event.composedPath().find((n) => n?.dataset?.prefChoice);
    if (prefSeg) {
      const path = prefSeg.dataset.prefChoice;
      const val = prefSeg.dataset.prefValue;
      try {
        ctx.state.preferences = await ctx.api.preferencesPatch(setNested({}, path, val));
        await ctx.refreshRoute();
      } catch (err) { ctx.showError?.(err); }
      return;
    }

    const appBtn = event.composedPath().find((n) => n?.dataset?.appearanceField);
    if (appBtn) {
      const field = appBtn.dataset.appearanceField;
      const val = appBtn.dataset.appearanceValue;
      const previous = ctx.state.preferences?.appearance || {};
      const nextAppearance = { ...previous, [field]: val };
      applyAppearance(nextAppearance);
      try {
        ctx.state.preferences = await ctx.api.preferencesPatch({ appearance: { [field]: val } });
        await ctx.refreshRoute();
        if (field === "screen_reader") await ctx.refreshScreenReader?.();
      } catch (err) {
        applyAppearance(previous);
        ctx.showError?.(err);
        await ctx.refreshRoute();
      }
      return;
    }

    const shareBtn = event.composedPath().find((n) => n?.dataset?.botMemoryShare);
    if (shareBtn) {
      const botId = shareBtn.dataset.botMemoryShare;
      const shared = shareBtn.dataset.shared === "true";
      const nextSharedWith = shared
        ? []
        : (ctx.state.assistants || [])
          .map((bot) => bot.id)
          .filter((id) => id && id !== botId);
      try {
        await ctx.api.botUpdate(botId, { memory: { shared_with: nextSharedWith } });
        ctx.state.assistants = await ctx.api.listAssistants();
        await ctx.refreshRoute();
      } catch (err) { ctx.showError?.(err); }
      return;
    }

    const dlBtn = event.composedPath().find((n) => n?.dataset?.action === "download-local-model");
    if (dlBtn) {
      try {
        await ctx.api.localDownload?.();
        await ctx.refreshRoute();
      } catch (err) { ctx.showError?.(err); }
    }
  });

  view.addEventListener("change", async (event) => {
    const input = event.target?.closest?.("[data-pref-input]");
    if (!input) return;
    const raw = input.value;
    const val = raw === "" ? null : raw;
    try {
      ctx.state.preferences = await ctx.api.preferencesPatch(setNested({}, input.dataset.prefInput, val));
    } catch (err) { ctx.showError?.(err); }
  });
}

function bindRulesAndChannels(main, ctx) {
  const view = main.querySelector("[data-settings-view]");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const filterBtn = event.composedPath().find((n) => n?.dataset?.rulesFilter);
    if (filterBtn) {
      const ui = settingsUi(ctx);
      ui.rulesFilter = filterBtn.dataset.rulesFilter;
      await ctx.refreshRoute();
      return;
    }
    const revokeBtn = event.composedPath().find((n) => n?.dataset?.ruleRevoke);
    if (revokeBtn) {
      try {
        await ctx.api.standingRuleRevoke(revokeBtn.dataset.ruleRevoke);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError?.(err); }
      return;
    }
    const editBtn = event.composedPath().find((n) => n?.dataset?.ruleEdit);
    if (editBtn) {
      const list = ctx.data?.standingRules || [];
      const rule = list.find((r) => String(r.id) === editBtn.dataset.ruleEdit);
      if (rule) openRuleEditModal(rule, { onSaved: () => ctx.refreshRoute() });
      return;
    }
    const chanBtn = event.composedPath().find((n) => n?.dataset?.channelOpen);
    if (chanBtn) {
      openChannelModal(chanBtn.dataset.channelOpen, ctx.data?.channels || {}, {
        onSaved: () => ctx.refreshRoute(),
      });
    }
  });
}

function bindRelayEvents(main, ctx) {
  const view = main.querySelector("[data-settings-view]");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const node = event.composedPath().find(
      (item) =>
        item?.dataset &&
        (item.dataset.relayRefresh !== undefined ||
          item.dataset.relayDismiss !== undefined ||
          item.dataset.relaySeePhones !== undefined),
    );
    if (!node) return;
    if (node.dataset.relaySeePhones !== undefined) {
      navigate("#/settings/phone");
    } else if (node.dataset.relayRefresh !== undefined) {
      try {
        await ctx.api.accountRefresh();
        await ctx.refreshRoute();
      } catch (err) {
        ctx.showError?.(err);
      }
    } else if (node.dataset.relayDismiss !== undefined) {
      const ui = settingsUi(ctx);
      ui.relayDismissed = true;
      await ctx.refreshRoute();
    }
  });
}

function bindPhoneEvents(main, ctx) {
  const view = main.querySelector("[data-settings-view]");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const ui = settingsUi(ctx);
    const pairBtn = event.composedPath().find((n) => n?.dataset?.phonePair !== undefined);
    if (pairBtn) {
      try {
        ui.pairingSession = await ctx.api.pairingStart();
        ui.phoneRemoveId = null;
      } catch (err) {
        ctx.showError?.(err);
      }
      await ctx.refreshRoute();
      return;
    }
    const removeBtn = event.composedPath().find((n) => n?.dataset?.phoneRemove);
    if (removeBtn) {
      ui.phoneRemoveId = removeBtn.dataset.phoneRemove;
      await ctx.refreshRoute();
      return;
    }
    const cancelBtn = event.composedPath().find((n) => n?.dataset?.phoneRemoveCancel !== undefined);
    if (cancelBtn) {
      ui.phoneRemoveId = null;
      await ctx.refreshRoute();
      return;
    }
    const confirmBtn = event.composedPath().find((n) => n?.dataset?.phoneRemoveConfirm);
    if (confirmBtn) {
      const deviceId = confirmBtn.dataset.phoneRemoveConfirm;
      try {
        await ctx.api.pairingRemove(deviceId);
        ui.phoneRemoveId = null;
        ui.pairingSession = null;
      } catch (err) {
        ctx.showError?.(err);
      }
      await ctx.refreshRoute();
    }
  });
}

export function bindSettings(main, ctx) {
  if (!main.querySelector("[data-settings-view]")) return;
  bindProviderEvents(main, ctx);
  bindSubscriptionEvents(main, ctx);
  bindExportEvents(main, ctx);
  bindDeleteEvents(main, ctx);
  bindThemeEvents(main, ctx);
  bindPreferencesEvents(main, ctx);
  bindRulesAndChannels(main, ctx);
  bindVoiceSettings(main, ctx);
  bindPhoneEvents(main, ctx);
  bindRelayEvents(main, ctx);
}
