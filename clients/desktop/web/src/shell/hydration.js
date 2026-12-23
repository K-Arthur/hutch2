import { api } from "./state.js";
import { applySnapshot, snapshotState } from "./presence.js";
import { hydrateChatBrief, updateChatCaps } from "./views/chat.js";

// Applies the non-blocking chat reads (brief, caps) once the first frame has
// been marked, so they never delay the initial paint.
export function flushPendingHydration(state, root) {
  const pending = state.pendingHydration;
  state.pendingHydration = null;
  if (!pending) return;
  const chatId = state.data?.chat?.summary?.id || null;
  const sameChat = () =>
    state.route.name === "chat" && (state.data?.chat?.summary?.id || null) === chatId;
  if (pending.brief) {
    pending.brief
      .then((brief) => {
        if (!sameChat()) return;
        if (state.data) state.data.brief = brief;
        hydrateChatBrief(root, brief, state.daemon);
      })
      .catch(() => {});
  }
  if (pending.capsView) {
    pending.capsView
      .then((capsView) => {
        if (!sameChat()) return;
        if (state.composerUi) state.composerUi.capsView = capsView;
        updateChatCaps(root, capsView);
      })
      .catch(() => {});
  }
  if (pending.approvals) {
    pending.approvals
      .then((approvals) => {
        if (!sameChat()) return;
        if (state.data) state.data.approvals = approvals;
      })
      .catch(() => {});
  }
}

// Loads secondary boot state (presence snapshot, shortcut overrides) after
// the first frame; the live presence monitor may already have delivered it.
export function hydrateDeferred(state, hooks) {
  api
    .presenceSnapshot()
    .then((presence) => {
      applySnapshot(presence);
      state.presence = snapshotState();
      hooks.updatePresenceView();
    })
    .catch(() => {});
  api
    .shortcutsGet()
    .then((shortcuts) => {
      state.shortcutOverrides = shortcuts?.bindings || {};
      hooks.refreshSidebar();
    })
    .catch(() => {});
}
