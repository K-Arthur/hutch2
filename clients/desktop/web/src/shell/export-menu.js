import { escapeHtml, icon, kbd } from "./util.js";
import { detectMac, effectiveBindings, formatCombo } from "./shortcuts.js";

export const EXPORT_ACTIONS = {
  markdown: "export-markdown",
  json: "export-json",
};

export function exportShortcut(state, id, mac = detectMac()) {
  const bindings = effectiveBindings(state?.shortcutOverrides || {});
  const combo = bindings[id];
  return combo ? formatCombo(combo, mac) : "";
}

export function livePrivateRunId(doc = typeof document === "undefined" ? null : document) {
  const node = doc?.querySelector?.('[data-private-run][data-private-terminal="false"]');
  return node?.dataset?.privateRunId || "";
}

export function exportAvailability(state, livePrivate = "") {
  const route = state?.route || {};
  if (route.name === "private") {
    if (livePrivate) {
      return {
        available: true,
        target: {
          chatId: null,
          runId: livePrivate,
          title: "Private chat",
          kind: "chat",
          allowLivePrivate: true,
        },
      };
    }
    return {
      available: false,
      reason: "Private chats aren't saved — nothing to export.",
    };
  }
  if (route.name === "run") {
    const runId = route.id || "";
    if (!runId) return { available: false, reason: "No run is open to export." };
    const detail = state?.data?.detail;
    const title = (detail?.run?.prompt || state?.data?.receipts?.prompt || "Hutch run").slice(0, 80);
    return {
      available: true,
      target: { chatId: null, runId, title, kind: "job", allowLivePrivate: false },
    };
  }
  if (route.name === "chat") {
    const chat = state?.data?.chat;
    const summary = chat?.summary;
    if (!summary?.id) {
      return { available: false, reason: "This chat is still loading." };
    }
    const taskRunId = chat?.task?.run_id || chat?.task?.detail?.run?.id || "";
    const messages = Array.isArray(chat?.messages) ? chat.messages : [];
    if (summary.id !== "main" && taskRunId) {
      return {
        available: true,
        target: {
          chatId: null,
          runId: taskRunId,
          title: summary.title || "Chat",
          kind: "job",
          allowLivePrivate: false,
        },
      };
    }
    if (summary.id === "main") {
      if (/^0\s/.test(chat?.status_line || "")) {
        return { available: false, reason: "No saved runs in this chat to export yet." };
      }
      return {
        available: true,
        target: {
          chatId: "main",
          runId: null,
          title: summary.title || "Main chat",
          kind: "main",
          allowLivePrivate: false,
          scope: "Plain default-assistant runs",
        },
      };
    }
    if (String(summary.id).startsWith("local-") && !messages.length) {
      return { available: false, reason: "No saved runs in this chat to export yet." };
    }
    return {
      available: true,
      target: {
        chatId: summary.id,
        runId: null,
        title: summary.title || "Chat",
        kind: summary.kind || "chat",
        allowLivePrivate: false,
      },
    };
  }
  return { available: false, reason: "Open a chat or a run to export its transcript." };
}

export function renderExportMenu(state, livePrivate = "") {
  const route = state?.route?.name || "";
  if (!["chat", "private", "run"].includes(route)) return "";
  const availability = exportAvailability(state, livePrivate);
  const disabled = availability.available ? "" : " disabled";
  const titleAttr = availability.available
    ? ""
    : ` title="${escapeHtml(availability.reason)}" aria-disabled="true"`;
  const shortcut = exportShortcut(state, "export_markdown");
  const reason = availability.available
    ? ""
    : `<div class="menu-note" data-export-reason>${escapeHtml(availability.reason)}</div>`;
  const scope = availability.available && availability.target?.scope
    ? `<div class="menu-note" data-export-scope>${escapeHtml(availability.target.scope)}</div>`
    : "";
  return `<div class="menu-sep" aria-hidden="true"></div>
    <div class="menu-label">Export session</div>
    <button class="menu-item menu-item-row" type="button" data-action="${EXPORT_ACTIONS.markdown}"${disabled}${titleAttr}>
      ${icon("download", "sm")}<span>Export as Markdown (.md)</span>${shortcut ? kbd(shortcut) : ""}
    </button>
    <button class="menu-item menu-item-row" type="button" data-action="${EXPORT_ACTIONS.json}"${disabled}${titleAttr}>
      ${icon("download", "sm")}<span>Export as JSON (.json)</span>
    </button>
    ${scope}${reason}`;
}

export function exportRequestArgs(state, format, livePrivate = "") {
  if (format !== "markdown" && format !== "json") {
    return { error: "format must be markdown or json" };
  }
  const availability = exportAvailability(state, livePrivate);
  if (!availability.available) return { error: availability.reason };
  const target = availability.target;
  return {
    args: {
      format,
      chatId: target.chatId || null,
      runId: target.runId || null,
      title: target.title || "",
      kind: target.kind || "chat",
      allowLivePrivate: Boolean(target.allowLivePrivate),
    },
  };
}

export async function runSessionExport(
  state,
  format,
  { api, showError, showToast, livePrivate = livePrivateRunId() } = {},
) {
  const built = exportRequestArgs(state, format, livePrivate);
  if (built.error) {
    if (showToast) showToast(built.error);
    else if (showError) showError(new Error(built.error));
    return { ok: false, error: built.error };
  }
  try {
    const result = await api.exportSession(built.args);
    if (result?.cancelled) {
      if (showToast) showToast("Export cancelled.");
      return { ok: false, cancelled: true };
    }
    const path = result?.path || "";
    if (showToast) showToast(path ? `Exported to ${path}` : "Export saved.");
    return { ok: true, ...result };
  } catch (error) {
    if (showError) showError(error);
    return { ok: false, error };
  }
}
