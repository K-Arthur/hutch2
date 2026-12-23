function subscriptionUi(ctx) {
  const ui = (ctx.state.settingsUi ||= {});
  ui.busy ||= {};
  ui.testResults ||= {};
  ui.notices ||= {};
  ui.subscriptionAttempts ||= {};
  return ui;
}

function stopSubscriptionPoll(ui) {
  if (ui.subscriptionTimer) {
    window.clearInterval(ui.subscriptionTimer);
    ui.subscriptionTimer = 0;
  }
}

function pollSubscription(ctx, planId) {
  const ui = subscriptionUi(ctx);
  stopSubscriptionPoll(ui);
  ui.subscriptionTimer = window.setInterval(async () => {
    if (!window.location.hash.startsWith("#/settings")) {
      stopSubscriptionPoll(ui);
      return;
    }
    try {
      const view = await ctx.api.subscriptionStatus(planId);
      ui.subscriptionAttempts[planId] = view.sign_in || null;
      if (view.status?.signed_in) {
        stopSubscriptionPoll(ui);
        ui.busy.subscription = null;
        ui.notices.providers = `Signed in to ${planId}${view.status.email ? ` as ${view.status.email}` : ""}. The daemon stored the login and its scopes.`;
        await ctx.refreshRoute();
        return;
      }
      const attempt = view.sign_in;
      if (attempt && ["failed", "expired", "cancelled"].includes(attempt.status)) {
        stopSubscriptionPoll(ui);
        ui.busy.subscription = null;
        ui.notices.providers = `Sign-in ${attempt.status} for ${planId}${attempt.error ? `: ${attempt.error}` : "."}`;
        await ctx.refreshRoute();
      }
    } catch (error) {
      stopSubscriptionPoll(ui);
      ui.busy.subscription = null;
      ui.notices.providers = `Sign-in status failed for ${planId}: ${error?.message || String(error)}`;
      await ctx.refreshRoute();
    }
  }, 1500);
}

async function startSubscriptionSignIn(ctx, planId) {
  const ui = subscriptionUi(ctx);
  ui.busy.subscription = planId;
  ui.notices.providers = "";
  await ctx.refreshRoute();
  try {
    const attempt = await ctx.api.subscriptionSignIn(planId);
    ui.subscriptionAttempts[planId] = attempt;
    if (attempt.browser_opened === false) {
      ui.notices.providers = `The sign-in page could not open (${attempt.open_error || "no browser"}). Open this page yourself: ${attempt.authorize_url || "no URL returned"}`;
    } else {
      ui.notices.providers = `Opened the browser for ${planId} sign-in. Finish signing in there; Hutch is waiting for the loopback callback.`;
    }
    ui.busy.subscription = null;
    await ctx.refreshRoute();
    if (attempt.authorize_url && attempt.status === "pending") pollSubscription(ctx, planId);
  } catch (error) {
    ui.busy.subscription = null;
    ui.notices.providers = `Sign-in failed for ${planId}: ${error?.message || String(error)}`;
    await ctx.refreshRoute();
  }
}

async function finishSubscriptionAction(ctx, planId, action) {
  const ui = subscriptionUi(ctx);
  ui.busy.subscription = planId;
  ui.notices.providers = "";
  await ctx.refreshRoute();
  try {
    if (action === "cancel") {
      stopSubscriptionPoll(ui);
      await ctx.api.subscriptionCancelSignIn(planId);
      ui.subscriptionAttempts[planId] = null;
      ui.notices.providers = `Cancelled the open ${planId} sign-in attempt.`;
    } else {
      const result = await ctx.api.subscriptionSignOut(planId);
      ui.notices.providers = `Signed out of ${planId}. Revoked at provider: ${Boolean(result.revoked)}.`;
    }
  } catch (error) {
    ui.notices.providers = `Subscription action failed for ${planId}: ${error?.message || String(error)}`;
  } finally {
    ui.busy.subscription = null;
    await ctx.refreshRoute();
  }
}

export function bindSubscriptionEvents(main, ctx) {
  const view = main.querySelector("[data-settings-providers]");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const node = event
      .composedPath()
      .find(
        (item) =>
          item?.dataset &&
          (item.dataset.subscriptionSignIn ||
            item.dataset.subscriptionSignOut ||
            item.dataset.subscriptionCancelSignIn),
      );
    if (!node) return;
    const ui = subscriptionUi(ctx);
    if (ui.busy.subscription) return;
    const data = node.dataset;
    if (data.subscriptionSignIn) await startSubscriptionSignIn(ctx, data.subscriptionSignIn);
    else if (data.subscriptionSignOut) await finishSubscriptionAction(ctx, data.subscriptionSignOut, "signout");
    else if (data.subscriptionCancelSignIn) {
      await finishSubscriptionAction(ctx, data.subscriptionCancelSignIn, "cancel");
    }
  });
}
