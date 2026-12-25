import { createConnectFlow } from "./settings-creator-oauth.js";
import { openAppModal, openStagingKeyModal, openTokenModal } from "./settings-creator-modals.js";

const NAMES = { youtube: "YouTube", instagram: "Instagram", tiktok: "TikTok" };
const STAGING_FIELDS = ["endpoint", "bucket", "region", "key_prefix"];

function creatorUi(ctx) {
  const settings = (ctx.state.settingsUi ||= {});
  return (settings.creator ||= {});
}

function messageOf(error) {
  return error?.message || String(error);
}

function disconnectNotice(id, result) {
  const revoke = result?.revoke || {};
  if (revoke.attempted && revoke.revoked) return `Disconnected ${id}. The platform was told to revoke access.`;
  if (revoke.attempted) {
    return `Disconnected ${id} and removed its stored tokens, but the platform did not confirm revocation (${revoke.error || "no reason given"}). Revoke access in its security settings.`;
  }
  return `Disconnected ${id} and removed stored tokens.`;
}

function stagingFields(root) {
  const values = {};
  for (const name of STAGING_FIELDS) {
    values[name] = String(root.querySelector(`[data-staging-field="${name}"]`)?.value || "").trim();
  }
  return values;
}

/** Click handlers for Creator & Social. Each runs one daemon call and reports the daemon's own result. */
export function bindCreatorSettings(main, ctx) {
  const root = main.querySelector("[data-creator-settings]");
  if (!root) return;
  const flow = createConnectFlow(ctx);
  flow.resume();

  const showNotice = (text, tone = "") => {
    const el = root.querySelector("[data-creator-settings-notice]");
    if (!el) return;
    el.textContent = text;
    el.dataset.tone = tone;
    el.hidden = !text;
  };
  const done = async (text) => {
    creatorUi(ctx).notice = text;
    await ctx.refreshRoute();
  };
  const guarded = async (work) => {
    try {
      await work();
    } catch (error) {
      showNotice(messageOf(error), "error");
    }
  };
  const app = (platform) => (ctx.data?.creator?.apps || []).find((item) => item.platform === platform);

  const editApp = (platform, andConnect) =>
    openAppModal(platform, app(platform), {
      label: NAMES[platform],
      onSave: async (payload) => {
        await ctx.api.studioOauthAppPut(platform, payload);
        if (andConnect) await flow.start(platform);
        else await done(`Saved ${NAMES[platform]} OAuth app credentials.`);
      },
      onRemove: async () => {
        await ctx.api.studioOauthAppDelete(platform);
        await done(`Removed ${NAMES[platform]} OAuth app credentials from the keychain.`);
      },
    });

  const connect = (platform) =>
    guarded(async () => {
      if (!app(platform)?.configured) editApp(platform, true);
      else await flow.start(platform);
    });

  const saveStaging = (extra) => ctx.api.studioStagingPut({ tier: "s3", ...stagingFields(root), ...extra });

  const actions = {
    creatorAccountConnect: () =>
      openTokenModal({
        onSave: async (payload) => {
          await ctx.api.studioAccountConnect(payload);
          await done(`Connected ${payload.account_id} (${payload.platform}).`);
        },
      }),
    creatorConnect: (node) => connect(node.dataset.creatorConnect),
    creatorConnectCancel: (node) => guarded(() => flow.cancel(node.dataset.creatorConnectCancel)),
    creatorCopyLink: (node) =>
      guarded(async () => {
        const url = flow.attempts()[node.dataset.creatorCopyLink]?.authorize_url;
        if (!url || !navigator.clipboard?.writeText) throw new Error("The sign-in link cannot be copied from this window.");
        await navigator.clipboard.writeText(url);
        showNotice("Sign-in link copied. Open it in a browser on this computer.");
      }),
    creatorEditApp: (node) => editApp(node.dataset.creatorEditApp, false),
    creatorAccountRefresh: (node) =>
      guarded(async () => {
        const id = node.dataset.creatorAccountRefresh;
        await ctx.api.studioAccountRefresh(id);
        await done(`Checked and refreshed token health for ${id}.`);
      }),
    creatorAccountDisconnect: (node) =>
      guarded(async () => {
        const id = node.dataset.creatorAccountDisconnect;
        await done(disconnectNotice(id, await ctx.api.studioAccountDisconnect(id)));
      }),
    creatorStagingTier: (node) => {
      creatorUi(ctx).stagingTier = node.dataset.creatorStagingTier;
      return ctx.refreshRoute();
    },
    creatorStagingKey: () =>
      openStagingKeyModal({
        onSave: async (keys) => {
          await saveStaging(keys);
          await done("Saved staging settings and access key.");
        },
      }),
    creatorStagingTest: () =>
      guarded(async () => {
        const result = await ctx.api.studioStagingTest();
        await done(result?.ok ? "Staging test passed: upload, read-back and delete all worked." : `Staging test failed: ${result?.message || "no detail"}`);
      }),
    creatorStagingRemove: () =>
      guarded(async () => {
        await ctx.api.studioStagingDelete();
        creatorUi(ctx).stagingTier = "export";
        await done("Removed staging settings and the access key from the OS keychain.");
      }),
    creatorSetting: (node) =>
      guarded(async () => {
        const key = node.dataset.creatorSetting;
        const next = node.getAttribute("aria-checked") !== "true";
        await ctx.api.studioSettingsPut({ [key]: next });
        node.setAttribute("aria-checked", String(next));
        showNotice(next ? "New TikTok posts will go to Inbox Draft." : "New TikTok posts will start as a Dry run.");
      }),
  };

  root.addEventListener("click", async (event) => {
    for (const node of event.composedPath()) {
      const key = Object.keys(actions).find((name) => node?.dataset?.[name] !== undefined);
      if (key) {
        await actions[key](node);
        return;
      }
    }
  });

  root.addEventListener("change", (event) => {
    const field = event.target?.closest?.("[data-staging-field]");
    if (!field || !ctx.data?.creator?.staging?.configured) return;
    guarded(async () => {
      await saveStaging({});
      showNotice("Saved staging settings.");
    });
  });
}
