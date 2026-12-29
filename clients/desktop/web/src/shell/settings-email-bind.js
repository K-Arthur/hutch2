import { openComposeModal } from "./mail-compose.js";
import {
  openAccountModal,
  openDisconnectModal,
  openImapModal,
  openOauthReviewModal,
  openProviderModal,
} from "./settings-mail-modals.js";

const POLL_MS = 1500;

function mailUi(ctx) {
  const settings = (ctx.state.settingsUi ||= {});
  return (settings.mail ||= {});
}

function messageOf(error) {
  return error?.message || String(error);
}

function findAccount(ctx, id) {
  return (ctx.data?.mail?.accounts || []).find((item) => item.id === id);
}

function findProvider(ctx, id) {
  return (ctx.data?.mail?.providers || []).find((item) => item.id === id);
}

function isOpen(attempt) {
  return ["pending", "exchanging"].includes(attempt?.status);
}

function revokeNote(account, result) {
  const revoke = result?.revoke || {};
  if (revoke.attempted && revoke.revoked) return "The provider was asked to revoke access.";
  if (revoke.attempted) return `Local credentials were removed, but provider revocation was not confirmed (${revoke.error || "no reason given"}); revoke access in the provider's security settings.`;
  return "Local credentials were removed. The provider has no revoke endpoint for this connection; its grant expires on its own.";
}

export function bindMailSettings(main, ctx) {
  const root = main.querySelector("[data-email-settings]");
  if (!root) return;
  const api = ctx.api;
  const ui = mailUi(ctx);
  if (ui.timer) window.clearTimeout(ui.timer);
  ui.timer = 0;

  const notice = (text, tone = "") => {
    ui.notice = text;
    ui.noticeTone = tone;
  };
  const done = async (text, tone = "") => {
    notice(text, tone);
    await ctx.refreshRoute();
  };

  async function tick(attemptId) {
    const current = ui.attempt;
    if (!current || current.attempt_id !== attemptId) return;
    if (!document.querySelector("[data-email-settings]")) return;
    try {
      const next = await api.mailOauthStatus(attemptId);
      if (!ui.attempt || ui.attempt.attempt_id !== attemptId) return;
      ui.attempt = { ...current, ...next };
      if (!isOpen(ui.attempt)) {
        const ended = ui.attempt;
        ui.attempt = null;
        const provider = findProvider(ctx, ended.provider);
        const name = provider?.label || ended.provider || "Email";
        if (ended.status === "connected") {
          const account = findAccount(ctx, ended.account_id);
          notice(`Connected ${account?.email || account?.display_name || ended.account_id}. Mail can read, search and draft; sending always asks for approval first.`);
        } else if (ended.status === "failed") {
          notice(`${name} sign-in failed: ${ended.error?.message || "unknown error"}`, "error");
        } else {
          notice(`${name} sign-in ${ended.status}. Nothing was connected.`, "error");
        }
        await ctx.refreshRoute();
        return;
      }
      await ctx.refreshRoute();
    } catch (error) {
      ui.attempt = null;
      notice(`Lost track of the sign-in: ${messageOf(error)}`, "error");
      await ctx.refreshRoute();
    }
  }

  function schedule(attemptId) {
    if (ui.timer) window.clearTimeout(ui.timer);
    ui.timer = window.setTimeout(() => tick(attemptId), POLL_MS);
  }

  const beginAttempt = async (attempt, account, provider) => {
    ui.attempt = { ...attempt, account_id: attempt.account_id || account.id, provider: attempt.provider || provider.id };
    if (attempt.browser_opened === false) {
      notice(`Your browser could not be opened automatically${attempt.browser_error ? ` (${attempt.browser_error})` : ""}. Use Reopen sign-in page below.`, "error");
    } else {
      notice(`Waiting for ${provider.label}. Finish in the browser tab Hutch opened.`);
    }
    await ctx.refreshRoute();
    schedule(ui.attempt.attempt_id);
  };

  const startOauth = (provider, account) => {
    openOauthReviewModal(provider, account, {
      onStarted: (attempt) => beginAttempt(attempt, account, provider),
    });
  };

  const reconnect = async (account) => {
    const provider = findProvider(ctx, account.provider);
    if (account.provider === "imap_smtp") {
      openImapModal({
        prefill: { ...account, account_id: account.id },
        onSaved: async (saved) => {
          const warnings = (saved.warnings || []).join(" ");
          await done(`Connected ${saved.email || account.email}.${warnings ? ` ${warnings}` : ""}`);
        },
      });
      return;
    }
    if (!provider) {
      await done("The provider catalogue is unavailable; retry when the daemon is reachable.", "error");
      return;
    }
    startOauth(provider, account);
  };

  root.addEventListener("click", async (event) => {
    const target = event.composedPath().find((node) => node?.dataset && (
      node.dataset.mailAdd !== undefined || node.dataset.mailCompose !== undefined ||
      node.dataset.mailManage || node.dataset.mailReconnect || node.dataset.mailTest ||
      node.dataset.mailDefault || node.dataset.mailDisconnect || node.dataset.mailCancelAttempt !== undefined
    ));
    if (!target) return;
    const data = target.dataset;
    try {
      if (data.mailAdd !== undefined) {
        openProviderModal(ctx.data?.mail?.providers || [], {
          onChoose: async (providerId) => {
            try {
              if (providerId === "imap_smtp") {
                openImapModal({
                  onSaved: async (saved) => {
                    const warnings = (saved.warnings || []).join(" ");
                    await done(`Connected ${saved.email}.${warnings ? ` ${warnings}` : ""}`);
                  },
                });
                return;
              }
              const account = await api.mailAccountCreate({ provider: providerId });
              const provider = findProvider(ctx, providerId);
              if (!provider) throw new Error("The provider catalogue is unavailable.");
              startOauth(provider, account);
            } catch (error) {
              await done(messageOf(error), "error");
            }
          },
        });
        return;
      }
      if (data.mailCompose !== undefined) {
        openComposeModal({
          api,
          accounts: ctx.data?.mail?.accounts || [],
          prefill: {},
          onSaved: (draft) => done(`Saved draft ${draft.id}.`),
          onRequested: async (requested) => {
            await done(`Send request ${requested.approval_id} parked for approval. Review it in Approvals; nothing was sent until you approve once.`);
          },
        });
        return;
      }
      if (data.mailManage) {
        const account = findAccount(ctx, data.mailManage);
        if (!account) throw new Error("Account not found.");
        const provider = findProvider(ctx, account.provider);
        openAccountModal(account, provider, {
          onTest: async () => {
            try {
              const view = await api.mailAccountTest(account.id);
              await done(`Connection test finished for ${view.email || account.email}: ${view.status}.`, view.status === "connected" ? "" : "error");
            } catch (error) { await done(messageOf(error), "error"); }
          },
          onDefault: async () => {
            try { await api.mailAccountDefault(account.id); await done(`${account.email || account.id} is now the default sender.`); }
            catch (error) { await done(messageOf(error), "error"); }
          },
          onReconnect: () => reconnect(account),
          onDisconnect: () => openDisconnectModal(account, {
            onConfirm: async () => {
              const result = await api.mailAccountDisconnect(account.id);
              await done(`Disconnected ${account.email || account.id}. ${revokeNote(account, result)}`);
              return true;
            },
          }),
        });
        return;
      }
      if (data.mailReconnect) {
        const account = findAccount(ctx, data.mailReconnect);
        if (account) await reconnect(account);
        return;
      }
      if (data.mailTest) {
        const account = findAccount(ctx, data.mailTest);
        if (!account) return;
        const view = await api.mailAccountTest(account.id);
        await done(`Connection test finished for ${view.email || account.email}: ${view.status}.`, view.status === "connected" ? "" : "error");
        return;
      }
      if (data.mailDefault) {
        await api.mailAccountDefault(data.mailDefault);
        await done("Default sending account updated.");
        return;
      }
      if (data.mailDisconnect) {
        const account = findAccount(ctx, data.mailDisconnect);
        if (!account) return;
        openDisconnectModal(account, {
          onConfirm: async () => {
            const result = await api.mailAccountDisconnect(account.id);
            await done(`Disconnected ${account.email || account.id}. ${revokeNote(account, result)}`);
            return true;
          },
        });
        return;
      }
      if (data.mailCancelAttempt !== undefined) {
        const attemptId = data.mailCancelAttempt;
        const result = await api.mailOauthCancel(attemptId);
        ui.attempt = null;
        await done(`Sign-in ${result.status}. Nothing was connected.`, "error");
      }
    } catch (error) {
      await done(messageOf(error), "error");
    }
  });

  if (ui.attempt && isOpen(ui.attempt)) schedule(ui.attempt.attempt_id);
}
