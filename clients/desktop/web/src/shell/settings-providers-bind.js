import { applyProviderFilters } from "./views/settings-providers.js";

function providerUi(ctx) {
  const ui = (ctx.state.settingsUi ||= {});
  ui.busy ||= {};
  ui.testResults ||= {};
  ui.notices ||= {};
  ui.providerResults ||= {};
  ui.providerFilters ||= { category: "all", capability: "", search: "" };
  return ui;
}

function inputValue(main, selector) {
  return main.querySelector(selector)?.value?.trim() || "";
}

async function runProviderAction(main, ctx, providerId, action) {
  const ui = providerUi(ctx);
  ui.busy.provider = providerId;
  ui.providerResults[providerId] = null;
  await ctx.refreshRoute();
  try {
    const result = await action();
    ui.providerResults[providerId] = result?.error
      ? { error: result.error }
      : {
          method: result?.result?.method || result?.verification?.method || "check",
          detail: result?.result?.detail || result?.verification?.detail || null,
        };
    ui.notices.providers = result?.verified === false || result?.verification_required
      ? result.message || "Key stored; connection check still required."
      : `Provider ${providerId} updated from the daemon.`;
  } catch (error) {
    ui.providerResults[providerId] = { error: error?.message || String(error) };
  } finally {
    ui.busy.provider = null;
    await ctx.refreshRoute();
  }
}

function applyFilters(main, ctx) {
  const ui = providerUi(ctx);
  const panel = main.querySelector("[data-provider-experience]");
  if (!panel) return;
  panel.querySelectorAll("[data-provider-category]").forEach((button) => {
    button.setAttribute("aria-pressed", String(button.dataset.providerCategory === ui.providerFilters.category));
  });
  applyProviderFilters(panel, ui.providerFilters);
}

export function bindProviderExperience(main, ctx) {
  const panel = main.querySelector("[data-provider-experience]");
  if (!panel) return;
  const ui = providerUi(ctx);
  applyProviderFilters(panel, ui.providerFilters);

  panel.querySelector("[data-provider-search]")?.addEventListener("input", (event) => {
    ui.providerFilters.search = event.target.value || "";
    applyProviderFilters(panel, ui.providerFilters);
  });

  panel.querySelector("[data-provider-capability]")?.addEventListener("change", async (event) => {
    ui.providerFilters.capability = event.target.value || "";
    await ctx.refreshRoute();
  });

  panel.addEventListener("click", async (event) => {
    const node = event.composedPath().find((item) => item?.dataset);
    if (!node) return;
    const data = node.dataset;
    if (data.providerCategory) {
      ui.providerFilters.category = data.providerCategory;
      await ctx.refreshRoute();
      return;
    }
    if (data.providerFocusKey) {
      const row = main.querySelector(`[data-provider-row="${CSS.escape(data.providerFocusKey)}"]`);
      if (row) {
        row.scrollIntoView({ block: "center", behavior: "smooth" });
        row.querySelector("[data-settings-key-input]")?.focus();
      }
      return;
    }
    if (ui.busy.provider) return;
    if (data.providerKeySave) {
      const providerId = data.providerKeySave;
      const key = inputValue(main, `[data-provider-key-input="${CSS.escape(providerId)}"]`);
      if (!key) {
        ui.providerResults[providerId] = { error: "Paste an API key before connecting." };
        await ctx.refreshRoute();
        return;
      }
      const input = main.querySelector(`[data-provider-key-input="${CSS.escape(providerId)}"]`);
      if (input) input.value = "";
      const accountId = inputValue(main, `[data-provider-account-input="${CSS.escape(providerId)}"]`) || null;
      const label = inputValue(main, `[data-provider-label-input="${CSS.escape(providerId)}"]`) || null;
      await runProviderAction(main, ctx, providerId, () =>
        ctx.api.providerMediaKeyStore(providerId, key, accountId, label),
      );
      return;
    }
    if (data.providerCheck) {
      const providerId = data.providerCheck;
      await runProviderAction(main, ctx, providerId, () => ctx.api.providerMediaCheck(providerId, null));
      return;
    }
    if (data.providerEndpointSave) {
      const providerId = data.providerEndpointSave;
      const baseUrl = inputValue(main, `[data-provider-endpoint-input="${CSS.escape(providerId)}"]`);
      if (!baseUrl) {
        ui.providerResults[providerId] = { error: "Enter a local endpoint before saving." };
        await ctx.refreshRoute();
        return;
      }
      await runProviderAction(main, ctx, providerId, () => ctx.api.providerMediaEndpoint(providerId, baseUrl));
      return;
    }
    if (data.providerAccountSelect) {
      if (data.providerScope !== "media") return;
      await runProviderAction(main, ctx, data.providerId, () =>
        ctx.api.providerMediaAccountSelect(data.providerId, data.providerAccountSelect),
      );
      return;
    }
    if (data.providerAccountRemove) {
      if (data.providerScope !== "media") return;
      await runProviderAction(main, ctx, data.providerId, () =>
        ctx.api.providerMediaAccountRemove(data.providerId, data.providerAccountRemove),
      );
      return;
    }
    if (data.providerSelectionSave !== undefined) {
      const payload = {};
      main.querySelectorAll("[data-provider-selection]").forEach((select) => {
        payload[select.dataset.providerSelection] = select.value ? select.value : null;
      });
      try {
        await ctx.api.providerMediaSelection(payload);
        ui.notices.providers = "Media provider selection saved.";
      } catch (error) {
        ui.notices.providers = `Media selection failed: ${error?.message || String(error)}`;
      }
      await ctx.refreshRoute();
      return;
    }
    if (data.searchKeySave) {
      const providerId = data.searchKeySave;
      const key = inputValue(main, `[data-search-key-input="${CSS.escape(providerId)}"]`);
      if (!key) {
        ui.notices.providers = "Paste a search provider key before storing it.";
        await ctx.refreshRoute();
        return;
      }
      const input = main.querySelector(`[data-search-key-input="${CSS.escape(providerId)}"]`);
      if (input) input.value = "";
      try {
        await ctx.api.providerSearchKey(providerId, key);
        ui.notices.providers = `Stored the ${providerId} search key in the OS keychain by reference.`;
      } catch (error) {
        ui.notices.providers = `Search key failed: ${error?.message || String(error)}`;
      }
      await ctx.refreshRoute();
      return;
    }
    if (data.searchKeyRemove) {
      try {
        await ctx.api.providerSearchKeyRemove(data.searchKeyRemove);
        ui.notices.providers = `Removed the ${data.searchKeyRemove} search key.`;
      } catch (error) {
        ui.notices.providers = `Search key removal failed: ${error?.message || String(error)}`;
      }
      await ctx.refreshRoute();
      return;
    }
    if (data.searchConfigSave !== undefined) {
      const payload = {};
      main.querySelectorAll("[data-search-config]").forEach((field) => {
        const value = field.value || "";
        payload[field.dataset.searchConfig] = value === "" ? null : value;
      });
      try {
        await ctx.api.providerSearchConfig(payload);
        ui.notices.providers = "Search provider configuration saved.";
      } catch (error) {
        ui.notices.providers = `Search configuration failed: ${error?.message || String(error)}`;
      }
      await ctx.refreshRoute();
      return;
    }
    if (data.providerRuntimeSave !== undefined) {
      const runtime = main.querySelector("[data-provider-runtime-select]")?.value || "";
      if (!runtime) return;
      try {
        await ctx.api.providerRuntimeSelect({ runtime });
        ui.notices.providers = `Default runtime set to ${runtime}.`;
      } catch (error) {
        ui.notices.providers = `Runtime selection failed: ${error?.message || String(error)}`;
      }
      await ctx.refreshRoute();
    }
  });
}
