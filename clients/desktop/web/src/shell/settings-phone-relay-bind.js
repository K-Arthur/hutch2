import { navigate } from "./router.js";

function settingsUi(ctx) {
  const ui = (ctx.state.settingsUi ||= {});
  ui.busy ||= {};
  ui.testResults ||= {};
  ui.notices ||= {};
  return ui;
}

export function bindRelayEvents(main, ctx) {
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
      settingsUi(ctx).relayDismissed = true;
      await ctx.refreshRoute();
    }
  });
}

export function bindPhoneEvents(main, ctx) {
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
      try {
        await ctx.api.pairingRemove(confirmBtn.dataset.phoneRemoveConfirm);
        ui.phoneRemoveId = null;
        ui.pairingSession = null;
      } catch (err) {
        ctx.showError?.(err);
      }
      await ctx.refreshRoute();
    }
  });
}
