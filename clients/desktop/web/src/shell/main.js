import "../components/index.js";
import { api, hasBridge } from "./state.js";
import { applyTheme, setTheme, themeChoice, watchSystem } from "./theme.js";
import { navigate, navForRoute, parseHash } from "./router.js";
import { renderSidebar, renderTopbar, shellSkeleton } from "./layout.js";
import { loadScreen } from "./screens.js";
import { bindScreen } from "./bindings.js";
import { runView } from "./run-view.js";
import { flushPendingHydration, hydrateDeferred } from "./hydration.js";
import {
  applyPresenceDom,
  applySnapshot,
  onPresenceChange,
  presenceFor,
  snapshotState,
} from "./presence.js";
import { connectionBanner, setupBanner } from "./setup-banner.js";
import { applyAppearance } from "./appearance.js";
import { bindGlobalClicks, bindKeyboard } from "./keybindings.js";
import { createScreenReaderController, initialScreenReaderState } from "./screen-reader-controller.js";
import { renderFatal, showError, showRouteError } from "./shell-feedback.js";
import { bindModalFocus } from "./modal-focus.js";
import { chatWith, newChat } from "./new-chat-action.js";
import { reportSkeletonStage, stageNow } from "./frame-stages.js";
import { applyDaemonUpdate, applyPresenceUpdate, handleDaemonEvent } from "./daemon-dom.js";
import { bindVoiceRuntime, handleVoiceRouteChange } from "./voice-mode.js";
const state = {
  info: null,
  chats: [],
  assistants: [],
  daemon: { connection: "connecting", state: "connecting", word: "Starting Hutch", detail: "Hutch is starting in the background…" },
  route: parseHash(),
  priorNav: "",
  folded: false,
  theme: "system",
  preferences: null,
  screenReader: null,
  shortcutOverrides: {},
  drawerOpen: false,
  composerUi: {},
  feedUi: {},
  activityBotFilter: "all",
  selectedSkill: null,
  data: null,
  spend: null,
  spendRequest: null,
  presence: null,
  approvalNotices: {},
  settingsUi: { busy: {}, testResults: {}, notices: {} },
  privateNewChat: false,
  onboardingUi: {
    step: null,
    path: "key",
    provider: "openrouter",
    model: "",
    local: null,
    size: null,
    download: null,
    busy: false,
    firstRun: null,
  },
};
let firstFrameSent = false, routeGeneration = 0;
let lastAnnouncedRoute = "";
const renderStats = { sidebar: 0, topbar: 0, route: 0, presence: 0, daemon: 0 };
const screenReader = createScreenReaderController({ state, api, renderRoute });
function foldSaved() {
  try {
    return localStorage.getItem("hutch.sidebar") === "folded";
  } catch {
    return false;
  }
}

function saveFold(value) {
  try {
    localStorage.setItem("hutch.sidebar", value ? "folded" : "open");
  } catch {
    // The fold still applies for this session when storage is unavailable.
  }
}

function root() {
  return document.getElementById("shell");
}

function main() {
  return document.getElementById("shell-main");
}

function refreshSidebar() {
  renderStats.sidebar += 1;
  const slot = document.getElementById("sidebar-slot");
  if (slot) slot.innerHTML = renderSidebar(state);
}

function refreshTopbar() {
  renderStats.topbar += 1;
  const old = document.getElementById("topbar-slot"); if (!old) return;
  if (state.route?.name !== "private") delete state.privateLiveRunId;
  const slot = old.cloneNode(false); old.replaceWith(slot);
  slot.innerHTML = renderTopbar(state);
}

function freshMain() {
  const old = main();
  if (!old) return null;
  const outlet = old.cloneNode(false);
  old.replaceWith(outlet);
  return outlet;
}

async function refreshAll() {
  try {
    state.chats = await api.listChats();
    state.assistants = await api.listAssistants();
    state.info = await api.appInfo();
    refreshSidebar();
    await renderRoute();
  } catch (error) {
    showError(error);
  }
}

async function renderRoute() {
  renderStats.route += 1;
  const generation = ++routeGeneration;
  state.route = parseHash();
  try {
    if (state.route.name === "approvals" && !main()?.querySelector("[data-approvals-view]")) await (await import("./approvals-loading.js")).showApprovalsLoading(main());
    const { data, html, pending } = await loadScreen(state.route, state, api);
    if (generation !== routeGeneration) return;
    state.data = data;
    if (state.route.name === "spend" && data.spend) {
      state.spend = data.spend;
      refreshSidebar();
    }
    const outlet = freshMain();
    if (!outlet) return;
    outlet.innerHTML = `<div data-connection-slot>${connectionBanner(state.daemon)}</div>${setupBanner(state)}${html}`;
    const isSplit = Boolean(
      outlet.querySelector(".chat-shell-split, .abc-thread-layout, .assistants-layout, .settings-layout, .feed-layout, .file-layout, hutch-private-chat"),
    );
    outlet.dataset.layout = isSplit ? "split" : "scroll";
    applyPresenceDom(outlet);
    refreshTopbar();
    outlet.scrollTop = 0;
    outlet.querySelectorAll(".assistant-detail, .settings-content, .feed-main, .file-article").forEach((el) => {
      el.scrollTop = 0;
    });
    const thread = outlet.querySelector(".chat-thread");
    if (thread) thread.scrollTop = thread.scrollHeight;
    focusScreen();
    await bindScreen({
      route: state.route,
      state,
      data,
      api,
      refreshAll,
      refreshSidebar, refreshTopbar,
      refreshRoute: renderRoute,
      refreshScreenReader: () => screenReader.refresh(),
      navigate,
      showError,
    });
    const routeKey = screenReader.routeKeyOf(state.route);
    if (lastAnnouncedRoute && lastAnnouncedRoute !== routeKey) {
      screenReader.announceRoute(state.route, state.data);
    }
    lastAnnouncedRoute = routeKey;
    state.pendingHydration = pending || null;
    if (firstFrameSent) {
      window.setTimeout(() => flushPendingHydration(state, main()), 0);
    }
  } catch (error) {
    if (generation !== routeGeneration) return;
    showRouteError(error);
  }
}

function loadSpendSummary() {
  if (state.spend || state.spendRequest) return state.spendRequest;
  state.spendRequest = api
    .spendView()
    .then((view) => {
      state.spend = view;
      state.spendRequest = null;
      refreshSidebar();
      if (state.route.name === "spend" && state.data) state.data.spend = view;
    })
    .catch((error) => {
      state.spend = { available: false, unavailable_reason: error?.message || String(error) };
      state.spendRequest = null;
      refreshSidebar();
    });
  return state.spendRequest;
}

function focusScreen() {
  const outlet = main();
  if (!outlet) return;
  if (state.route.name === "search") {
    const input = outlet.querySelector("[data-search-input]");
    if (input) {
      input.focus();
      const end = input.value.length;
      input.setSelectionRange(end, end);
      return;
    }
  }
  const heading = outlet.querySelector("h1[tabindex='-1'], .view-title[tabindex='-1'], .search-query[tabindex='-1']");
  (heading || outlet).focus({ preventScroll: true });
}

function updatePriorNav() {
  const nav = navForRoute(state.route, state.priorNav);
  if (state.route.name !== "search" && nav) state.priorNav = nav;
}

async function onHashChange() {
  const previous = state.route;
  state.route = parseHash();
  await handleVoiceRouteChange(previous, state.route);
  updatePriorNav(); refreshSidebar(); refreshTopbar();
  await renderRoute();
  if (state.route.name === "settings" && state.route.tab === "appearance") {
    await screenReader.refresh();
  }
}

function toggleFold() {
  state.folded = !state.folded;
  saveFold(state.folded);
  const outlet = root();
  if (outlet) outlet.dataset.folded = String(state.folded);
  refreshSidebar();
  refreshTopbar();
}

function applyDaemon(view) {
  applyDaemonUpdate(state, view, renderStats);
}

function hydrationHooks() {
  return { updatePresenceView, refreshSidebar, refreshScreenReader: () => screenReader.refresh() };
}

function sendFirstFrame() {
  if (firstFrameSent) return;
  firstFrameSent = true;
  window.requestAnimationFrame(() =>
    window.requestAnimationFrame(() => {
      api
        .firstFrame(performance.timeOrigin + performance.now())
        .catch(() => {})
        .then(() => {
          flushPendingHydration(state, main());
          hydrateDeferred(state, hydrationHooks());
          screenReader.refresh();
          if (!state.spend && state.route.name !== "spend") {
            window.setTimeout(() => loadSpendSummary(), 0);
          }
        });
    }),
  );
}

function updatePresenceView() {
  state.presence = snapshotState();
  applyPresenceUpdate(state, root(), renderStats);
  screenReader.announcePendingApprovals();
}

async function boot() {
  if (!hasBridge()) {
    renderFatal("This build must run inside the Hutch app.");
    return;
  }
  applyTheme();
  state.theme = themeChoice();
  state.folded = foldSaved();
  state.route = parseHash();
  updatePriorNav();
  const shell = root();
  if (shell && !shell.querySelector("#shell-main")) {
    shell.innerHTML = shellSkeleton();
    shell.dataset.layout = "scroll";
  }
  if (shell) shell.dataset.folded = String(state.folded);
  reportSkeletonStage();
  try {
    const [info, chats, assistants, daemon, preferences] = await Promise.all([
      api.appInfo(),
      api.listChats(),
      api.listAssistants(),
      api.daemonStatus(),
      api.preferencesGet().catch(() => null),
    ]);
    Object.assign(state, {
      info,
      chats,
      assistants,
      daemon,
      preferences,
    });
    if (preferences?.appearance) {
      state.screenReader = initialScreenReaderState(preferences);
      applyAppearance(preferences.appearance);
      if (preferences.appearance.theme) {
        setTheme(preferences.appearance.theme);
        state.theme = preferences.appearance.theme;
      }
    }
  } catch (error) {
    renderFatal(error?.message || String(error));
    return;
  }
  if (!window.location.hash) {
    const initial = state.info?.initial_route;
    const fallback =
      state.info?.onboarding?.show_onboarding && !state.info?.selftest_active
        ? "#/onboarding"
        : "#/chat/main";
    const route = typeof initial === "string" && initial.startsWith("#/") ? initial : fallback;
    window.history.replaceState(null, "", route);
  }
  state.route = parseHash();
  updatePriorNav();
  refreshSidebar();
  refreshTopbar();
  stageNow("boot");
  await renderRoute();
  const keyDeps = {
    state,
    api,
    main,
    navigate,
    newChat,
    chatWith,
    toggleFold,
    applyDaemon,
    renderRoute,
    refreshSidebar,
    refreshTopbar,
    refreshAll,
    showError,
    runView,
  };
  bindGlobalClicks(keyDeps);
  bindKeyboard(keyDeps);
  bindModalFocus();
  let focusTimer = 0;
  window.addEventListener("focus", () => {
    window.clearTimeout(focusTimer);
    focusTimer = window.setTimeout(() => {
      if ((state.preferences?.appearance?.screen_reader || "auto") === "auto") {
        screenReader.refresh();
      }
    }, 500);
  });
  watchSystem(() => {
    if (state.route.name === "gallery") renderRoute();
  });
  api.onDaemon((view) => handleDaemonEvent(state, view, renderStats, refreshAll)).catch((error) => showError(error));
  bindVoiceRuntime({ state, api, navigate, showError, refreshAll, runView });
  api.onRunState((state) => runView.onState(state)).catch((error) => showError(error));
  api
    .onRunError((error) => {
      if (state.route.name === "private") return;
      runView.onError(error);
    })
    .catch((error) => showError(error));
  api
    .onPresence((payload) => applySnapshot(payload))
    .catch((error) => showError(error));
  onPresenceChange(updatePresenceView);
  sendFirstFrame();
  window.addEventListener("hashchange", onHashChange);
  try {
    const mode = await api.selftestMode();
    if (mode?.active) {
      const { runSelftest } = await import("./selftest.js");
      runSelftest(mode, { state, api, navigate, refreshAll, renderRoute });
    }
  } catch (error) {
    showError(error);
  }
  window.hutch = {
    state,
    api,
    runView,
    setTheme,
    navigate,
    refreshTopbar,
    refreshScreenReader: () => screenReader.refresh(),
    renders: renderStats,
    presence: { snapshot: snapshotState, forBot: presenceFor },
  };
}
boot();
