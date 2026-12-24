import { announcer, approvalCue } from "./announcer.js";
import { applyAppearance, applyScreenReaderDetection } from "./appearance.js";
import { routeLabel } from "./router.js";

export function initialScreenReaderState(preferences) {
  const choice = preferences?.appearance?.screen_reader || "auto";
  return {
    choice,
    available: choice !== "auto",
    enabled: choice === "on",
    detected: false,
    source: "none",
  };
}

export function createScreenReaderController({ state, api, renderRoute }) {
  let sequence = 0;
  let seededApprovals = false;
  const inAppearance = () => state.route.name === "settings" && state.route.tab === "appearance";
  const applyCurrent = () => applyAppearance(state.preferences?.appearance || {});
  const rerenderAppearance = async () => {
    if (inAppearance() && renderRoute) await renderRoute();
  };

  async function refresh() {
    const appearance = state.preferences?.appearance || {};
    const stored = appearance.screen_reader;
    const choice = stored === "on" || stored === "off" || stored === "auto" ? stored : "auto";
    if (choice !== "auto") {
      sequence += 1;
      state.screenReader = {
        choice,
        available: true,
        enabled: choice === "on",
        detected: state.screenReader?.detected === true,
        source: "none",
      };
      applyCurrent();
      await rerenderAppearance();
      return;
    }
    const ticket = ++sequence;
    try {
      const result = await api.screenReaderDetect("auto");
      if (ticket !== sequence) return;
      if ((state.preferences?.appearance?.screen_reader || "auto") !== "auto") return;
      state.screenReader = { ...(result || {}), choice: "auto", detected: result?.enabled === true };
      applyScreenReaderDetection(result?.enabled === true);
      applyCurrent();
      await rerenderAppearance();
    } catch (error) {
      if (ticket !== sequence) return;
      if ((state.preferences?.appearance?.screen_reader || "auto") !== "auto") return;
      state.screenReader = {
        choice: "auto",
        available: false,
        enabled: false,
        detected: false,
        source: "none",
        error: error?.message || String(error),
      };
      applyScreenReaderDetection(false);
      applyCurrent();
    }
  }

  function routeKeyOf(route) {
    return [route?.name || "", route?.id || "", route?.tab || "", route?.query?.toString?.() || ""].join(":");
  }

  function announceRoute(route, data) {
    const title = routeLabel(route, data) || "Hutch";
    announcer.polite(title, { terminal: true });
  }

  function announcePendingApprovals() {
    const approvals = Array.isArray(state.presence?.approvals) ? state.presence.approvals : [];
    if (!seededApprovals) {
      seededApprovals = true;
      for (const approval of approvals) {
        if (approval?.id) announcer.markSeen(`approval:${approval.id}`);
      }
      return;
    }
    if (!announcer.enabled()) return;
    for (const approval of approvals) {
      if (!approval || approval.state !== "pending" || !approval.id) continue;
      const key = `approval:${approval.id}`;
      if (announcer.hasSeen(key)) continue;
      announcer.assertive(approvalCue(approval), { key });
    }
  }

  return { refresh, routeKeyOf, announceRoute, announcePendingApprovals };
}
