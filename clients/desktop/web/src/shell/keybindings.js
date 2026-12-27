import { effectiveBindings, findMatchedAction, screenReaderAllowsKey } from "./shortcuts.js";
import { openShortcutsModal } from "./views/shortcuts-modal.js";
import { openAddAssistantModal } from "./views/assistant-modals.js";
import { openNewRoutineModal } from "./views/routines.js";
import { chatWith, newChat, openPrivateChat, togglePrivateNew } from "./new-chat-action.js";
import { openCommandPalette } from "./command-palette.js";
import { livePrivateRunId, runSessionExport } from "./export-menu.js";
import { showToast } from "./composer-flows.js";

function openQuitConfirmDialog({ onQuit }) {
  document.querySelector("[data-quit-dialog]")?.remove();
  const dialog = document.createElement("dialog");
  dialog.className = "confirm-dialog";
  dialog.dataset.quitDialog = "true";
  dialog.innerHTML = `<div class="confirm-shell">
    <h2>A job is still running</h2>
    <p>Quitting stops active runs on this computer. Close Hutch anyway?</p>
    <footer class="confirm-actions">
      <button class="row-action" type="button" data-quit-cancel>Keep running</button>
      <button class="danger-action" type="button" data-quit-confirm>Quit Hutch</button>
    </footer>
  </div>`;
  dialog.addEventListener("click", (event) => {
    if (event.target?.closest?.("[data-quit-cancel]") || event.target === dialog) {
      dialog.close();
      dialog.remove();
      return;
    }
    if (event.target?.closest?.("[data-quit-confirm]")) {
      dialog.close();
      dialog.remove();
      onQuit();
    }
  });
  document.body.appendChild(dialog);
  dialog.showModal();
}

function confirmEndPrivateDialog({ onConfirm }) {
  document.querySelector("[data-end-private-dialog]")?.remove();
  const dialog = document.createElement("dialog");
  dialog.className = "confirm-dialog";
  dialog.dataset.endPrivateDialog = "true";
  dialog.innerHTML = `<div class="confirm-shell">
    <h2>End this private chat?</h2>
    <p>Everything in it is erased. Only the cost stays, as a record with no content.</p>
    <footer class="confirm-actions">
      <button class="row-action" type="button" data-end-private-cancel>Keep chatting</button>
      <button class="danger-action" type="button" data-end-private-confirm>End private chat</button>
    </footer>
  </div>`;
  dialog.addEventListener("click", (event) => {
    if (event.target?.closest?.("[data-end-private-cancel]") || event.target === dialog) {
      dialog.close();
      dialog.remove();
      return;
    }
    if (event.target?.closest?.("[data-end-private-confirm]")) {
      dialog.close();
      dialog.remove();
      onConfirm();
    }
  });
  document.body.appendChild(dialog);
  dialog.showModal();
}

function closePrivateScreen(navigate) {
  const close = document.querySelector('[data-private-screen] [data-action="close-private"]');
  if (close) close.click();
  else navigate("#/chat/main");
}

function cycleChat(state, navigate, step) {
  const chats = Array.isArray(state.chats) ? state.chats : [];
  if (!chats.length) return;
  const currentIdx = state.route.name === "chat"
    ? chats.findIndex((c) => c.id === state.route.id)
    : -1;
  const nextIdx = currentIdx < 0
    ? (step > 0 ? 0 : chats.length - 1)
    : (currentIdx + step + chats.length) % chats.length;
  const target = chats[nextIdx];
  if (target?.href) navigate(target.href);
}

function actionContext(deps) {
  const { state, api, refreshSidebar, navigate, showError } = deps;
  return { state, api, refreshSidebar, navigate, showError };
}

function showShortcuts(deps) {
  const { state, api, refreshSidebar, refreshTopbar } = deps;
  openShortcutsModal({
    bindings: state.shortcutOverrides || {},
    api,
    onUpdate: (next) => {
      state.shortcutOverrides = next;
      refreshSidebar();
      refreshTopbar();
    },
  });
}

function exportFromState(state, format, deps) {
  return runSessionExport(state, format, {
    api: deps.api,
    showError: deps.showError,
    showToast,
    livePrivate: livePrivateRunId(),
  });
}

function openPalette(deps) {
  const { state, navigate, refreshSidebar } = deps;
  const ctx = actionContext(deps);
  openCommandPalette({
    state,
    livePrivate: livePrivateRunId(),
    onAction: (action) => {
      if (action === "export-markdown") exportFromState(state, "markdown", deps);
      else if (action === "export-json") exportFromState(state, "json", deps);
      else if (action === "search") navigate("#/search");
      else if (action === "new-chat") newChat(ctx);
      else if (action === "new-private-chat") openPrivateChat(state, refreshSidebar, navigate);
      else if (action === "open-shortcuts") showShortcuts(deps);
      else if (action === "settings") navigate("#/settings");
    },
  });
}

function approvalIdOf(node) {
  return node?.getAttribute?.("approval-id") || node?.dataset?.approvalId;
}

function handleApprovalShortcut(action, approvalNode) {
  if (!approvalNode) return;
  const id = approvalIdOf(approvalNode);
  if (!id) return;
  if (action === "approve_once" || action === "deny_approval") {
    approvalNode.dispatchEvent(new CustomEvent("hutch-approval", {
      bubbles: true,
      composed: true,
      detail: { approvalId: id, decision: action === "deny_approval" ? "deny" : "approve_once" },
    }));
    return;
  }
  if (action === "toggle_approval_details") {
    const details = approvalNode.shadowRoot?.querySelector("details") || approvalNode.querySelector("details");
    if (details) details.open = !details.open;
    else approvalNode.dispatchEvent(new CustomEvent("hutch-toggle-details", { bubbles: true, composed: true }));
  }
}

function handleGlobalAction(action, node, deps) {
  const { state, api, main, navigate, toggleFold, applyDaemon, renderRoute, refreshSidebar, refreshAll, showError } = deps;
  const ctx = actionContext(deps);
  if (action === "search") navigate("#/search");
  else if (action === "new-chat") newChat(ctx);
  else if (action === "new-private-chat") openPrivateChat(state, refreshSidebar, navigate);
  else if (action === "toggle-private-new") togglePrivateNew(state, refreshSidebar);
  else if (action === "end-private-chat") {
    confirmEndPrivateDialog({ onConfirm: () => closePrivateScreen(navigate) });
  } else if (action === "toggle-run-drawer") {
    state.drawerOpen = !state.drawerOpen;
    renderRoute();
  } else if (action === "open-shortcuts") showShortcuts(deps);
  else if (action === "export-markdown") exportFromState(state, "markdown", deps);
  else if (action === "export-json") exportFromState(state, "json", deps);
  else if (action === "open-add-assistant") {
    openAddAssistantModal({
      onCreated: async (bot) => {
        state.assistants = await api.listAssistants();
        refreshSidebar();
        navigate(`#/assistants/${encodeURIComponent(bot.id)}`);
      },
      onDescribeInChat: async (prompt) => {
        const run = await api.createRun("default", prompt);
        await refreshAll();
        navigate(`#/chat/${encodeURIComponent(run.id)}`);
      },
    });
  } else if (action === "open-new-agent") {
    import("./abc-bind-agents.js").then((m) => m.openNewAgent({ api, navigate, showError }));
  } else if (action === "open-new-conversation") {
    import("./abc-bind-conversation.js").then((m) => m.openNewConversation({ api, navigate, showError, state }));
  } else if (action === "save-feed-instructions") {
    import("./feed-editor-bind.js").then((m) => m.saveFeedInstructions({ api, main: main(), showError }));
  } else if (action === "open-new-routine") {
    openNewRoutineModal(state.assistants, { onCreated: () => renderRoute() });
  } else if (action === "settings") navigate("#/settings");
  else if (action === "fold") toggleFold();
  else if (action === "chat-with") chatWith(ctx, node.dataset.assistantId);
  else if (action === "why-engine") {
    const dialog = main()?.querySelector("[data-engine-dialog]");
    if (dialog?.showModal) dialog.showModal();
  } else if (action === "engine-restart") {
    api.daemonStart().then((view) => applyDaemon(view)).catch(showError);
  } else if (action === "engine-stop") {
    api.daemonStop().then((view) => applyDaemon(view)).catch(showError);
  } else if (action === "daemon-retry") {
    api
      .daemonRetry()
      .then(async (view) => {
        applyDaemon(view);
        await refreshAll();
      })
      .catch(showError);
  }
}

export function bindGlobalClicks(deps) {
  document.addEventListener("click", (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action);
    if (!node) return;
    handleGlobalAction(node.dataset.action, node, deps);
    if (node.closest("details.menu, details.new-chat-more")) {
      node.closest("details.menu, details.new-chat-more").removeAttribute("open");
    }
  });
}

export function bindKeyboard(deps) {
  const { state, api, navigate, toggleFold, renderRoute, refreshSidebar, runView, showError } = deps;
  document.addEventListener("keydown", (event) => {
    if (document.querySelector("dialog[open], .modal-backdrop")) return;
    const match = findMatchedAction(event, effectiveBindings(state.shortcutOverrides || {}));
    if (!match) return;
    const { action, approvalNode } = match;
    const screenReaderOn = document.documentElement?.dataset?.screenReader === "on";
    if (!screenReaderAllowsKey(event, screenReaderOn, approvalNode)) return;
    if (["send", "newline", "edit_last", "steer", "mention_or_cmd"].includes(action)) return;
    event.preventDefault();
    const routes = {
      search: "#/search",
      nav_feed: "#/feed",
      nav_activity: "#/activity",
      nav_assistants: "#/assistants",
      nav_routines: "#/routines",
      nav_files: "#/files",
      settings: "#/settings",
    };
    if (routes[action]) { navigate(routes[action]); return; }
    const ctx = actionContext(deps);
    if (action === "new_chat") { newChat(ctx); return; }
    if (action === "private_chat") { openPrivateChat(state, refreshSidebar, navigate); return; }
    if (action === "chat_next") { cycleChat(state, navigate, 1); return; }
    if (action === "chat_prev") { cycleChat(state, navigate, -1); return; }
    if (action === "fold_sidebar") { toggleFold(); return; }
    if (action === "run_details") { state.drawerOpen = !state.drawerOpen; renderRoute(); return; }
    if (action === "shortcuts_help") { showShortcuts(deps); return; }
    if (action === "command_palette") { openPalette(deps); return; }
    if (action === "export_markdown") { exportFromState(state, "markdown", deps); return; }
    if (action === "close_window") { api.windowCloseOrHide?.().catch(() => {}); return; }
    if (action === "quit_app") {
      const privateActive = Boolean(document.querySelector('[data-private-run][data-private-terminal="false"]'));
      const hasActive = runView.isActive() || privateActive || (state.presence?.runs || []).some((r) => !r.terminal);
      if (hasActive) openQuitConfirmDialog({ onQuit: () => api.appQuitNow?.().catch(() => {}) });
      else api.appQuitNow?.().catch(() => {});
      return;
    }
    if (action === "stop_run") {
      const privateStop = document.querySelector('[data-action="private-stop-run"]');
      if (privateStop) privateStop.click();
      else if (runView.isActive()) runView.cancel();
      return;
    }
    if (action === "attach_files") {
      const composer = document.querySelector("hutch-composer");
      const trigger = composer?.shadowRoot?.querySelector('[data-composer-action="attach"], [data-attach]');
      trigger?.click();
      return;
    }
    if (action === "change_model") {
      if (state.openModelPicker) state.openModelPicker();
      else {
        const select = document.querySelector("[data-private-model], [data-composer-action='model']");
        select?.focus?.();
        select?.click?.();
      }
      return;
    }
    if (action === "talk") {
      document.querySelector("hutch-composer")?.dispatchEvent(
        new CustomEvent("hutch-composer-talk", {
          bubbles: true,
          composed: true,
          detail: { mode: "hands_free" },
        }),
      );
      return;
    }
    if (action === "dismiss_without_deciding") { approvalNode?.blur?.(); return; }
    handleApprovalShortcut(action, approvalNode);
  });
}
