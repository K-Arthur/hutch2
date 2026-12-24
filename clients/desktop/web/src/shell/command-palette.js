import { escapeHtml, icon, kbd } from "./util.js";
import { detectMac, effectiveBindings, formatCombo } from "./shortcuts.js";
import { exportAvailability } from "./export-menu.js";

export function paletteEntries(state, { livePrivate = "", mac = detectMac() } = {}) {
  const availability = exportAvailability(state, livePrivate);
  const bindings = effectiveBindings(state?.shortcutOverrides || {});
  const combo = (id) => {
    const value = bindings[id];
    return value ? formatCombo(value, mac) : "";
  };
  const exportDisabled = !availability.available;
  const exportReason = availability.available ? "" : availability.reason;
  return [
    {
      id: "export-markdown",
      group: "Export",
      label: "Export this session as Markdown",
      hint: "Readable transcript, secrets removed",
      shortcut: combo("export_markdown"),
      action: "export-markdown",
      disabled: exportDisabled,
      reason: exportReason,
    },
    {
      id: "export-json",
      group: "Export",
      label: "Export this session as JSON",
      hint: "Complete versioned transcript for backup",
      shortcut: "",
      action: "export-json",
      disabled: exportDisabled,
      reason: exportReason,
    },
    {
      id: "search",
      group: "Go to",
      label: "Search everything",
      hint: "",
      shortcut: combo("search"),
      action: "search",
      disabled: false,
      reason: "",
    },
    {
      id: "new-chat",
      group: "Go to",
      label: "New chat",
      hint: "Saved, and Hutch can remember what helps",
      shortcut: combo("new_chat"),
      action: "new-chat",
      disabled: false,
      reason: "",
    },
    {
      id: "private-chat",
      group: "Go to",
      label: "Private chat",
      hint: "Not saved or remembered",
      shortcut: combo("private_chat"),
      action: "new-private-chat",
      disabled: false,
      reason: "",
    },
    {
      id: "shortcuts",
      group: "Go to",
      label: "Keyboard shortcuts",
      hint: "Every key and where it works",
      shortcut: combo("shortcuts_help"),
      action: "open-shortcuts",
      disabled: false,
      reason: "",
    },
    {
      id: "settings",
      group: "Go to",
      label: "Settings",
      hint: "Assistants, models, data and privacy",
      shortcut: combo("settings"),
      action: "settings",
      disabled: false,
      reason: "",
    },
  ];
}

export function filterPaletteEntries(entries, query) {
  const needle = String(query || "").trim().toLowerCase();
  if (!needle) return entries;
  return entries.filter((entry) =>
    `${entry.group} ${entry.label} ${entry.hint}`.toLowerCase().includes(needle),
  );
}

export function renderCommandPalette(state, query = "", activeIndex = 0, options = {}) {
  const entries = filterPaletteEntries(
    paletteEntries(state, options),
    query,
  );
  const enabled = entries.filter((entry) => !entry.disabled);
  const safeIndex = Math.max(0, Math.min(activeIndex, Math.max(0, enabled.length - 1)));
  let enabledCursor = -1;
  const groups = [];
  for (const entry of entries) {
    let group = groups.find((item) => item.name === entry.group);
    if (!group) {
      group = { name: entry.group, entries: [] };
      groups.push(group);
    }
    group.entries.push(entry);
  }
  const groupsHtml = groups
    .map((group) => {
      const rows = group.entries
        .map((entry) => {
          let selected = false;
          if (!entry.disabled) {
            enabledCursor += 1;
            selected = enabledCursor === safeIndex;
          }
          const disabled = entry.disabled ? " disabled" : "";
          const reasonAttr = entry.reason
            ? ` title="${escapeHtml(entry.reason)}" aria-disabled="true"`
            : "";
          return `<button class="palette-row${selected ? " is-selected" : ""}${entry.disabled ? " is-disabled" : ""}" type="button" role="option" data-palette-action="${escapeHtml(entry.action)}" aria-selected="${selected}"${disabled}${reasonAttr}>
            <span class="palette-main">
              <span class="palette-title">${escapeHtml(entry.label)}</span>
              ${entry.hint ? `<span class="palette-sub">${escapeHtml(entry.hint)}</span>` : ""}
            </span>
            ${entry.shortcut ? kbd(entry.shortcut) : ""}
          </button>`;
        })
        .join("");
      return `<section class="palette-group" aria-label="${escapeHtml(group.name)}">
        <div class="palette-group-label">${escapeHtml(group.name)}</div>
        ${rows}
      </section>`;
    })
    .join("");
  const empty = entries.length
    ? ""
    : `<p class="palette-empty" role="status">No commands match that search.</p>`;
  return `<div class="command-palette" role="dialog" aria-label="Command palette" data-command-palette>
    <label class="palette-search">
      ${icon("search", "sm")}
      <input type="search" value="${escapeHtml(query)}" placeholder="Type a command or search…" aria-label="Search commands" autocomplete="off" data-palette-input>
      ${kbd("Esc")}
    </label>
    <div class="palette-list" role="listbox" aria-label="Commands" data-palette-list>
      ${groupsHtml}${empty}
    </div>
    <div class="palette-foot">↑↓ choose · ↵ run · Esc close</div>
  </div>`;
}

export function openCommandPalette({
  state,
  onAction,
  livePrivate = "",
  initialQuery = "",
} = {}) {
  document.querySelector("[data-command-palette-dialog]")?.remove();
  const previousFocus = document.activeElement;
  const dialog = document.createElement("dialog");
  dialog.className = "command-palette-dialog";
  dialog.dataset.commandPaletteDialog = "true";
  let query = initialQuery;
  let active = 0;
  const currentEntries = () =>
    filterPaletteEntries(paletteEntries(state, { livePrivate }), query).filter(
      (entry) => !entry.disabled,
    );
  const close = () => {
    dialog.close();
    dialog.remove();
    previousFocus?.focus?.();
  };
  const draw = () => {
    dialog.innerHTML = renderCommandPalette(state, query, active, { livePrivate });
    const enabled = currentEntries();
    const selected = enabled[Math.max(0, Math.min(active, enabled.length - 1))];
    dialog.querySelectorAll("[data-palette-action]").forEach((row) => {
      const isSelected = Boolean(selected && row.dataset.paletteAction === selected.action);
      row.classList.toggle("is-selected", isSelected);
      row.setAttribute("aria-selected", String(isSelected));
    });
    const input = dialog.querySelector("[data-palette-input]");
    if (input) {
      input.focus();
      const end = input.value.length;
      input.setSelectionRange(end, end);
    }
  };
  const runSelected = (action) => {
    const entries = currentEntries();
    const target = action
      ? entries.find((entry) => entry.action === action)
      : entries[Math.max(0, Math.min(active, entries.length - 1))];
    if (!target || target.disabled) return;
    close();
    onAction?.(target.action);
  };
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) return close();
    const row = event.composedPath().find((node) => node?.dataset?.paletteAction);
    if (row) runSelected(row.dataset.paletteAction);
  });
  dialog.addEventListener("input", (event) => {
    if (event.target?.dataset?.paletteInput === undefined) return;
    query = event.target.value;
    active = 0;
    draw();
  });
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      return close();
    }
    const entries = currentEntries();
    if (event.key === "ArrowDown") {
      event.preventDefault();
      active = entries.length ? (active + 1) % entries.length : 0;
      draw();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      active = entries.length ? (active - 1 + entries.length) % entries.length : 0;
      draw();
    } else if (event.key === "Enter") {
      event.preventDefault();
      runSelected();
    }
  });
  document.body.appendChild(dialog);
  draw();
  dialog.showModal();
  return dialog;
}
