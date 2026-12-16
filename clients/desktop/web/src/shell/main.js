import "../components/index.js";
import { api, hasBridge } from "./state.js";
import { applyTheme, setTheme, themeChoice, watchSystem } from "./theme.js";
import { navigate, navForRoute, parseHash } from "./router.js";
import { renderSidebar, renderTopbar, shellSkeleton } from "./layout.js";
import { loadScreen } from "./screens.js";
import { bindScreen } from "./bindings.js";
import { emptyState } from "./rows.js";
import { runView } from "./run-view.js";
import {
  applyPresenceDom,
  applySnapshot,
  onPresenceChange,
  presenceFor,
  snapshotState,
} from "./presence.js";
import { escapeHtml } from "./util.js";
import { setupBanner } from "./setup-banner.js";
import { chatWith, newChat, openPrivateChat, togglePrivateNew } from "./new-chat-action.js";

const state = {
  info: null,
  chats: [],
  assistants: [],
  daemon: { state: "stopped", word: "Engine stopped", detail: "" },
  route: parseHash(),
  priorNav: "",
  folded: false,
  theme: "system",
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
  const slot = document.getElementById("sidebar-slot");
  if (slot) slot.innerHTML = renderSidebar(state);
}

function refreshTopbar() {
  const slot = document.getElementById("topbar-slot");
  if (slot) slot.innerHTML = renderTopbar(state);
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
  const generation = ++routeGeneration;
  state.route = parseHash();
  try {
    const { data, html } = await loadScreen(state.route, state, api);
    if (generation !== routeGeneration) return;
    state.data = data;
    if (state.route.name === "spend" && data.spend) {
      state.spend = data.spend;
      refreshSidebar();
    }
    const outlet = main();
    if (!outlet) return;
    outlet.innerHTML = setupBanner(state) + html;
    applyPresenceDom(outlet);
    refreshTopbar();
    outlet.scrollTop = 0;
    focusScreen();
    bindScreen({ route: state.route, state, data, api, refreshAll, refreshRoute: renderRoute, navigate, showError });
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
  state.route = parseHash();
  updatePriorNav();
  refreshSidebar();
  refreshTopbar();
  await renderRoute();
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
  state.daemon = view;
  document.querySelectorAll("[data-engine-badge]").forEach((badge) => {
    badge.dataset.daemonState = view.state;
    const word = badge.querySelector("[data-engine-word]");
    if (word) word.textContent = view.word;
  });
  document.querySelectorAll("[data-engine-word]").forEach((node) => {
    if (!node.closest("[data-engine-badge]")) node.textContent = view.word;
  });
  if (state.route.name === "chat" || state.route.name === "settings") renderRoute();
}

function showError(error) {
  const outlet = main();
  const message = error?.message || String(error);
  if (!outlet) return;
  const node = document.createElement("p");
  node.className = "form-error";
  node.setAttribute("role", "alert");
  node.textContent = message;
  outlet.prepend(node);
  window.setTimeout(() => node.remove(), 7000);
}

function showRouteError(error) {
  const outlet = main();
  const message = error?.message || String(error);
  if (!outlet) return;
  outlet.innerHTML = `<div class="view-narrow">${emptyState("That screen could not load", message)}</div>`;
}

function bindGlobalClicks() {
  document.addEventListener("click", (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action);
    if (!node) return;
    const action = node.dataset.action;
    const ctx = { state, api, refreshSidebar, navigate, showError };
    if (action === "search") navigate("#/search");
    else if (action === "new-chat") newChat(ctx);
    else if (action === "new-private-chat") openPrivateChat(state, refreshSidebar, navigate);
    else if (action === "toggle-private-new") togglePrivateNew(state, refreshSidebar);
    else if (action === "settings") navigate("#/settings");
    else if (action === "fold") toggleFold();
    else if (action === "chat-with") chatWith(ctx, node.dataset.assistantId);
    else if (action === "why-engine") {
      const dialog = main()?.querySelector("[data-engine-dialog]");
      if (dialog?.showModal) dialog.showModal();
    } else if (action === "engine-restart") {
      api.daemonStart().then((view) => applyDaemon(view)).catch(showError);
    } else if (action === "engine-stop") {
      api.daemonStop().then((view) => applyDaemon(view)).catch(showError);
    }
  });
}

function bindKeyboard() {
  document.addEventListener("keydown", (event) => {
    if (!event.metaKey && !event.ctrlKey) return;
    const editable = event.composedPath().some(
      (node) => node?.tagName === "INPUT" || node?.tagName === "TEXTAREA" || node?.isContentEditable,
    );
    const key = event.key;
    if (key.toLowerCase() === "k") {
      event.preventDefault();
      navigate("#/search");
      return;
    }
    if (key.toLowerCase() === "n") {
      event.preventDefault();
      newChat({ state, api, refreshSidebar, navigate, showError });
      return;
    }
    if (key === "\\") {
      event.preventDefault();
      toggleFold();
      return;
    }
    if (key === ",") {
      event.preventDefault();
      navigate("#/settings");
      return;
    }
    if (editable) return;
    const routes = {
      1: "#/feed",
      2: "#/activity",
      3: "#/assistants",
      4: "#/routines",
      5: "#/files",
      6: "#/approvals",
    };
    if (routes[key]) {
      event.preventDefault();
      navigate(routes[key]);
    }
  });
}

function sendFirstFrame() {
  if (firstFrameSent) return;
  firstFrameSent = true;
  window.requestAnimationFrame(() =>
    window.requestAnimationFrame(() => {
      api.firstFrame(performance.timeOrigin + performance.now()).catch(() => {});
    }),
  );
}

function renderFatal(message) {
  const outlet = root();
  if (!outlet) return;
  outlet.innerHTML = `<main class="fatal"><div class="fatal-card"><h1>Hutch could not open</h1><p>${escapeHtml(
    message,
  )}</p><p class="view-note">The design gallery is still available at <code>web/index.html</code>.</p></div></main>`;
}

function updatePresenceView() {
  state.presence = snapshotState();
  refreshSidebar();
  refreshTopbar();
  applyPresenceDom(main());
}

async function boot() {
  if (!hasBridge()) {
    renderFatal("This build must run inside the Hutch app.");
    return;
  }
  applyTheme();
  state.theme = themeChoice();
  state.folded = foldSaved();
  try {
    const [info, chats, assistants, daemon, presence] = await Promise.all([
      api.appInfo(),
      api.listChats(),
      api.listAssistants(),
      api.daemonStatus(),
      api.presenceSnapshot().catch((error) => ({
        available: false,
        reason: error?.message || String(error),
        runs: [],
        approvals: [],
      })),
    ]);
    Object.assign(state, { info, chats, assistants, daemon });
    applySnapshot(presence);
    state.presence = snapshotState();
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
  const outlet = root();
  outlet.innerHTML = shellSkeleton();
  outlet.dataset.folded = String(state.folded);
  refreshSidebar();
  refreshTopbar();
  await renderRoute();
  bindGlobalClicks();
  bindKeyboard();
  watchSystem(() => {
    if (state.route.name === "gallery") renderRoute();
  });
  api.onDaemon((view) => applyDaemon(view)).catch((error) => showError(error));
  api.onRunRecord((record) => runView.onRecord(record)).catch((error) => showError(error));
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
  if (!state.spend && state.route.name !== "spend") {
    window.setTimeout(() => loadSpendSummary(), 0);
  }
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
    presence: { snapshot: snapshotState, forBot: presenceFor },
  };
}

boot();
