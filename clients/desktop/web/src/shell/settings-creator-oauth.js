import { connectingInnerHtml } from "./views/settings-creator-cards.js";

const POLL_MS = 1500;
const NAMES = { youtube: "YouTube", instagram: "Instagram", tiktok: "TikTok" };
let active = null;

function creatorUi(ctx) {
  const settings = (ctx.state.settingsUi ||= {});
  return (settings.creator ||= {});
}

function defaultRepaint(platform, attempt) {
  const banner = document.querySelector(`[data-creator-attempt="${platform}"]`);
  if (banner) banner.innerHTML = connectingInnerHtml(platform, attempt);
}

/**
 * Browser sign-in for one platform at a time: start the daemon's loopback
 * attempt, poll its status while it is open, and stop the moment it ends or
 * the user leaves Creator & Social. Nothing polls when no sign-in is open.
 */
export function createConnectFlow(ctx, hooks = {}) {
  active?.dispose();
  const schedule = hooks.schedule || ((fn, ms) => setTimeout(fn, ms));
  const clear = hooks.clear || ((id) => clearTimeout(id));
  const onPage = hooks.onPage || (() => /^#\/settings\/creator/.test(globalThis.location?.hash || ""));
  const repaint = hooks.repaint || defaultRepaint;
  const timers = new Map();
  let disposed = false;

  const attempts = () => (creatorUi(ctx).attempts ||= {});
  const isOpen = (attempt) => ["pending", "exchanging"].includes(attempt?.status);

  function stop(platform) {
    if (timers.has(platform)) clear(timers.get(platform));
    timers.delete(platform);
  }

  async function finish(platform, attempt) {
    stop(platform);
    delete attempts()[platform];
    const name = NAMES[platform] || platform;
    const notices = {
      connected: `Connected ${attempt.label || name} (${platform}).`,
      failed: `${name} sign-in failed: ${attempt.error?.message || "unknown error"}`,
      cancelled: `${name} sign-in cancelled.`,
      expired: `${name} sign-in timed out. Start again when you are ready.`,
    };
    creatorUi(ctx).notice = notices[attempt.status] || `${name} sign-in ended (${attempt.status}).`;
    await ctx.refreshRoute();
  }

  async function tick(platform) {
    timers.delete(platform);
    if (disposed) return;
    const current = attempts()[platform];
    if (!current || !isOpen(current)) return;
    if (!onPage()) return;
    let next;
    try {
      next = await ctx.api.studioOauthStatus(current.attempt_id);
    } catch (error) {
      delete attempts()[platform];
      creatorUi(ctx).notice = `Lost track of the ${NAMES[platform] || platform} sign-in: ${error?.message || String(error)}`;
      await ctx.refreshRoute();
      return;
    }
    if (disposed) return;
    const merged = { ...current, ...next };
    attempts()[platform] = merged;
    if (!isOpen(merged)) {
      await finish(platform, merged);
      return;
    }
    repaint(platform, merged);
    poll(platform);
  }

  function poll(platform) {
    stop(platform);
    timers.set(platform, schedule(() => tick(platform), POLL_MS));
  }

  async function start(platform) {
    const attempt = await ctx.api.studioOauthStart(platform, {});
    attempts()[platform] = attempt;
    creatorUi(ctx).notice = attempt.browser_opened === false
      ? `Your browser could not be opened automatically${attempt.browser_error ? ` (${attempt.browser_error})` : ""}. Copy the sign-in link from the card.`
      : "";
    await ctx.refreshRoute();
    return attempt;
  }

  async function cancel(platform) {
    const current = attempts()[platform];
    if (!current) return;
    const result = await ctx.api.studioOauthCancel(current.attempt_id);
    await finish(platform, { ...current, ...result });
  }

  /** Called after each render: keeps polling any sign-in that is still open. */
  function resume() {
    for (const [platform, attempt] of Object.entries(attempts())) {
      if (isOpen(attempt) && !timers.has(platform)) poll(platform);
    }
  }

  function dispose() {
    disposed = true;
    for (const platform of [...timers.keys()]) stop(platform);
    if (active === flow) active = null;
  }

  const flow = { start, cancel, resume, dispose, attempts };
  active = flow;
  return flow;
}
