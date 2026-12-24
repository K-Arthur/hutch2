export const SHORTCUT_CATALOG = [
  { id: "search", section: "around", label: "Search everything", defaultCombo: "Mod+K", editable: true },
  { id: "command_palette", section: "around", label: "Command palette", defaultCombo: "Mod+Shift+K", editable: true },
  { id: "export_markdown", section: "around", label: "Export session as Markdown", defaultCombo: "Mod+Shift+E", editable: true },
  { id: "new_chat", section: "around", label: "New chat", defaultCombo: "Mod+N", editable: true },
  { id: "private_chat", section: "around", label: "Private chat", defaultCombo: "Mod+Shift+N", editable: true },
  { id: "nav_feed", section: "around", label: "Feed", defaultCombo: "Mod+1", editable: true },
  { id: "nav_activity", section: "around", label: "Activity", defaultCombo: "Mod+2", editable: true },
  { id: "nav_assistants", section: "around", label: "Assistants", defaultCombo: "Mod+3", editable: true },
  { id: "nav_routines", section: "around", label: "Routines", defaultCombo: "Mod+4", editable: true },
  { id: "nav_files", section: "around", label: "Files", defaultCombo: "Mod+5", editable: true },
  { id: "chat_next", section: "around", label: "Next chat", defaultCombo: "Alt+Mod+ArrowDown", editable: true },
  { id: "chat_prev", section: "around", label: "Previous chat", defaultCombo: "Alt+Mod+ArrowUp", editable: true },
  { id: "fold_sidebar", section: "around", label: "Fold the sidebar", defaultCombo: "Mod+\\", editable: true },
  { id: "run_details", section: "around", label: "Run details", defaultCombo: "Mod+J", editable: true },
  { id: "settings", section: "around", label: "Settings", defaultCombo: "Mod+,", editable: true },
  { id: "shortcuts_help", section: "around", label: "This list", defaultCombo: "Mod+/", editable: true },
  { id: "close_window", section: "windows", label: "Close the window, Hutch keeps running", defaultCombo: "Mod+W", editable: true },
  { id: "quit_app", section: "windows", label: "Quit, asks first if a job is running", defaultCombo: "Mod+Q", editable: true },
  { id: "send", section: "composer", label: "Send", defaultCombo: "Enter", editable: false },
  { id: "newline", section: "composer", label: "New line", defaultCombo: "Shift+Enter", editable: false },
  { id: "steer", section: "composer", label: "Steer a running job now", defaultCombo: "Alt+Enter", editable: true },
  { id: "stop_run", section: "composer", label: "Stop writing", defaultCombo: "Mod+.", editable: true },
  { id: "edit_last", section: "composer", label: "Edit your last message", defaultCombo: "ArrowUp", editable: false },
  { id: "attach_files", section: "composer", label: "Attach files", defaultCombo: "Mod+U", editable: true },
  { id: "change_model", section: "composer", label: "Change the model", defaultCombo: "Mod+Shift+M", editable: true },
  { id: "talk", section: "composer", label: "Talk with Hutch", defaultCombo: "Mod+Shift+T", editable: true },
  { id: "mention_or_cmd", section: "composer", label: "Bring in an assistant or run a command", defaultCombo: "@ or /", editable: false },
  { id: "approve_once", section: "approvals", label: "Approve the one in view, once", defaultCombo: "Mod+Enter", editable: true },
  { id: "deny_approval", section: "approvals", label: "Deny it", defaultCombo: "Mod+Backspace", editable: true },
  { id: "toggle_approval_details", section: "approvals", label: "Show exactly what leaves", defaultCombo: "Mod+I", editable: true },
  { id: "dismiss_without_deciding", section: "approvals", label: "Close without deciding", defaultCombo: "Escape", editable: false },
];

export function detectMac() {
  if (typeof navigator === "undefined") return false;
  return /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent || "");
}

export function effectiveBindings(overrides = {}) {
  const map = {};
  for (const item of SHORTCUT_CATALOG) {
    if (Object.prototype.hasOwnProperty.call(overrides, item.id)) {
      map[item.id] = overrides[item.id];
    } else {
      map[item.id] = item.defaultCombo;
    }
  }
  return map;
}

export function normalizeKey(rawKey) {
  if (!rawKey) return "";
  if (rawKey === " ") return "Space";
  if (rawKey.length === 1) return rawKey.toUpperCase();
  return rawKey;
}

export function comboFromEvent(event) {
  const ignore = new Set(["Meta", "Control", "Shift", "Alt", "OS", "Dead"]);
  if (ignore.has(event.key)) return null;
  const parts = [];
  if (event.altKey) parts.push("Alt");
  if (event.metaKey || event.ctrlKey) parts.push("Mod");
  if (event.shiftKey) parts.push("Shift");
  parts.push(normalizeKey(event.key));
  return parts.join("+");
}

export function matchCombo(event, combo) {
  if (!combo || combo.includes(" or ")) return false;
  const parts = combo.split("+");
  const key = parts[parts.length - 1];
  const needMod = parts.includes("Mod");
  const needShift = parts.includes("Shift");
  const needAlt = parts.includes("Alt");
  const hasMod = Boolean(event.metaKey || event.ctrlKey);
  if (hasMod !== needMod) return false;
  if (Boolean(event.shiftKey) !== needShift) return false;
  if (Boolean(event.altKey) !== needAlt) return false;
  return normalizeKey(event.key) === normalizeKey(key);
}

export function findConflict(actionId, combo, bindings) {
  if (!combo) return null;
  for (const item of SHORTCUT_CATALOG) {
    if (item.id === actionId) continue;
    if (bindings[item.id] === combo) return item;
  }
  return null;
}

export function formatCombo(combo, mac = detectMac()) {
  if (!combo) return "Not set";
  if (combo === "@ or /") return "@ or /";
  const parts = combo.split("+");
  const mapPart = (part) => {
    if (part === "Mod") return mac ? "⌘" : "Ctrl";
    if (part === "Alt") return mac ? "⌥" : "Alt";
    if (part === "Shift") return mac ? "⇧" : "Shift";
    if (part === "Enter") return mac ? "↵" : "Enter";
    if (part === "Backspace") return mac ? "⌫" : "Backspace";
    if (part === "Escape") return "Esc";
    if (part === "ArrowDown") return "↓";
    if (part === "ArrowUp") return "↑";
    return part;
  };
  return mac ? parts.map(mapPart).join("") : parts.map(mapPart).join("+");
}

export function isEditableTarget(event) {
  const path = typeof event.composedPath === "function" ? event.composedPath() : [event.target];
  return path.some(
    (node) =>
      node?.tagName === "INPUT" ||
      node?.tagName === "TEXTAREA" ||
      node?.tagName === "SELECT" ||
      node?.isContentEditable,
  );
}

export function isApprovalFocused(event) {
  if (isEditableTarget(event)) return null;
  const path = typeof event.composedPath === "function" ? event.composedPath() : [event.target];
  const active = typeof document !== "undefined" ? document.activeElement : null;
  const candidates = [...path, active].filter(Boolean);
  for (const node of candidates) {
    if (node?.tagName === "HUTCH-COMPOSER") return null;
    if (node?.tagName === "HUTCH-APPROVAL-CARD" || node?.dataset?.approvalCard) {
      return node;
    }
    const card = node?.closest?.("hutch-approval-card, [data-approval-card]");
    if (card) return card;
  }
  return null;
}

// Browse-mode guard: when Screen reader mode is resolved On, plain arrow,
// Space, Enter and letter keys stay with the screen reader's virtual cursor.
// Mod/Alt shortcuts still fire; Escape only reaches an approval card's blur.
export function screenReaderAllowsKey(event, screenReaderOn, approvalNode = null) {
  if (!screenReaderOn) return true;
  if (event?.metaKey || event?.ctrlKey || event?.altKey) return true;
  return event?.key === "Escape" && Boolean(approvalNode);
}

export function findMatchedAction(event, bindings) {
  const editable = isEditableTarget(event);
  const approvalNode = isApprovalFocused(event);
  const approvalActions = new Set(["approve_once", "deny_approval", "toggle_approval_details"]);
  for (const item of SHORTCUT_CATALOG) {
    const combo = bindings[item.id];
    if (!combo || !matchCombo(event, combo)) continue;
    if (approvalActions.has(item.id)) {
      if (!approvalNode || editable) continue;
      return { action: item.id, approvalNode };
    }
    if (editable && !combo.includes("Mod")) continue;
    return { action: item.id, approvalNode: null };
  }
  return null;
}
