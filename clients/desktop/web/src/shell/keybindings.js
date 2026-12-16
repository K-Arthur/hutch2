import { effectiveBindings, findMatchedAction } from "./shortcuts.js";
import { openShortcutsModal } from "./views/shortcuts-modal.js";
import { clearPrivateSession, confirmEndPrivateDialog, createPrivateSession } from "./private-chat.js";
import { openAddAssistantModal } from "./views/assistant-modals.js";
import { openNewRoutineModal } from "./views/routines.js";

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

function openPrivateChat(deps) {
  const { state, refreshSidebar, navigate } = deps;
  state.privateSession ||= createPrivateSession();
  refreshSidebar();
  navigate("#/private");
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

function handleApprovalShortcut(action, approvalNode) {
  if (!approvalNode) return;
  if (action === "approve_once") {
    const id = approvalNode.getAttribute("approval-id") || approvalNode.dataset?.approvalId;
    if (id) {
      approvalNode.dispatchEvent(new CustomEvent("hutch-approval", {
        bubbles: true,
        composed: true,
        detail: { approvalId: id, decision: "allow-once" },
      }));
    }
    return;
  }
  if (action === "deny_approval") {
    const id = approvalNode.getAttribute("approval-id") || approvalNode.dataset?.approvalId;
    if (id) {
      approvalNode.dispatchEvent(new CustomEvent("hutch-approval", {
        bubbles: true,
        composed: true,
        detail: { approvalId: id, decision: "deny" },
      }));
    }
    return;
  }
  if (action === "toggle_approval_details") {
    const details = approvalNode.shadowRoot?.querySelector("details") || approvalNode.querySelector("details");
    if (details) details.open = !details.open;
  }
}

export function bindGlobalClicks(deps) {
  const { state, api, main, navigate, newChat, chatWith, toggleFold, applyDaemon, renderRoute, refreshSidebar, refreshAll, showError } = deps;
  document.addEventListener("click", (event) => {
    const node = event.composedPath().find((item) => item?.dataset?.action);
    if (!node) return;
    const action = node.dataset.action;
    if (action === "search") navigate("#/search");
    else if (action === "new-chat") newChat();
    else if (action === "new-private-chat") openPrivateChat(deps);
    else if (action === "end-private-chat") {
      confirmEndPrivateDialog({
        onConfirm: () => {
          clearPrivateSession(state);
          refreshSidebar();
          navigate("#/chat/main");
        },
      });
    } else if (action === "toggle-run-drawer") {
      state.drawerOpen = !state.drawerOpen;
      renderRoute();
    } else if (action === "open-shortcuts") showShortcuts(deps);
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
    } else if (action === "open-new-routine") {
      openNewRoutineModal(state.assistants, { onCreated: () => renderRoute() });
    } else if (action === "settings") navigate("#/settings");
    else if (action === "fold") toggleFold();
    else if (action === "chat-with") chatWith(node.dataset.assistantId);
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

export function bindKeyboard(deps) {
  const { state, api, navigate, newChat, toggleFold, renderRoute, runView } = deps;
  document.addEventListener("keydown", (event) => {
    if (document.querySelector("dialog[open], .modal-backdrop")) return;
    const match = findMatchedAction(event, effectiveBindings(state.shortcutOverrides || {}));
    if (!match) return;
    const { action, approvalNode } = match;
    if (action === "send" || action === "newline" || action === "edit_last" || action === "steer" || action === "mention_or_cmd") {
      return;
    }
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
    if (action === "new_chat") { newChat(); return; }
    if (action === "private_chat") { openPrivateChat(deps); return; }
    if (action === "chat_next") { cycleChat(state, navigate, 1); return; }
    if (action === "chat_prev") { cycleChat(state, navigate, -1); return; }
    if (action === "fold_sidebar") { toggleFold(); return; }
    if (action === "run_details") { state.drawerOpen = !state.drawerOpen; renderRoute(); return; }
    if (action === "shortcuts_help") { showShortcuts(deps); return; }
    if (action === "close_window") { api.windowCloseOrHide?.().catch(() => {}); return; }
    if (action === "quit_app") {
      const hasActive = runView.isActive() || (state.presence?.runs || []).some((r) => !r.terminal);
      if (hasActive) openQuitConfirmDialog({ onQuit: () => api.appQuitNow?.().catch(() => {}) });
      else api.appQuitNow?.().catch(() => {});
      return;
    }
    if (action === "stop_run") { if (runView.isActive()) runView.cancel(); return; }
    if (action === "attach_files") { document.querySelector("hutch-composer")?.shadowRoot?.querySelector("[data-attach]")?.click(); return; }
    if (action === "change_model") { state.openModelPicker?.(); return; }
    if (action === "talk") { document.querySelector("hutch-composer")?.dispatchEvent(new CustomEvent("hutch-composer-mic", { bubbles: true, composed: true })); return; }
    if (action === "dismiss_without_deciding") { approvalNode?.blur?.(); return; }
    handleApprovalShortcut(action, approvalNode);
  });
}
