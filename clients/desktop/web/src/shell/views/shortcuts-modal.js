import { escapeHtml, icon } from "../util.js";
import {
  SHORTCUT_CATALOG,
  comboFromEvent,
  detectMac,
  effectiveBindings,
  findConflict,
  formatCombo,
} from "../shortcuts.js";

const LEFT_SECTIONS = [
  ["around", "GETTING AROUND"],
  ["windows", "WINDOWS"],
];
const RIGHT_SECTIONS = [
  ["composer", "MESSAGE BOX"],
  ["approvals", "APPROVALS"],
];

function renderCaps(combo, mac) {
  if (!combo) return `<span class="shortcut-unset">None</span>`;
  if (combo === "@ or /") {
    return `<span class="shortcut-caps"><hutch-kbd>@</hutch-kbd><span class="shortcut-or">or</span><hutch-kbd>/</hutch-kbd></span>`;
  }
  return `<span class="shortcut-caps"><hutch-kbd>${escapeHtml(formatCombo(combo, mac))}</hutch-kbd></span>`;
}

function renderRow(item, bindings, state, mac) {
  const combo = bindings[item.id];
  const capturing = state.capturingId === item.id;
  const conflict = state.conflict && state.conflict.actionId === item.id ? state.conflict : null;
  const rowCls = `shortcut-row${capturing || conflict ? " is-active" : ""}`;
  return `<div class="${rowCls}" data-shortcut-row="${escapeHtml(item.id)}">
    <span class="shortcut-label">${escapeHtml(item.label)}</span>
    <span class="shortcut-right">
      ${
        item.editable && !capturing
          ? `<button class="shortcut-change" type="button" data-shortcut-change="${escapeHtml(item.id)}">Change</button>`
          : ""
      }
      ${
        capturing
          ? `<span class="shortcut-recording">Press new keys</span>`
          : renderCaps(combo, mac)
      }
    </span>
    ${
      conflict
        ? `<div class="shortcut-conflict" role="alert" data-shortcut-conflict>
            <p>${icon("alert", "sm")} <strong>${escapeHtml(formatCombo(conflict.combo, mac))}</strong> already opens <strong>${escapeHtml(
              conflict.other.label,
            )}</strong>. Use it for <strong>${escapeHtml(item.label)}</strong> and leave ${escapeHtml(
              conflict.other.label,
            )} without one?</p>
            <div class="shortcut-conflict-actions">
              <button class="shortcut-btn-primary" type="button" data-conflict-accept>Use it here</button>
              <button class="shortcut-btn-ghost" type="button" data-conflict-cancel>Keep ${escapeHtml(
                formatCombo(bindings[item.id], mac),
              )}</button>
            </div>
          </div>`
        : ""
    }
  </div>`;
}

function renderColumn(sections, bindings, state, mac, filter) {
  return sections
    .map(([key, title]) => {
      const rows = SHORTCUT_CATALOG.filter((item) => item.section === key).filter(
        (item) =>
          !filter ||
          item.label.toLowerCase().includes(filter) ||
          formatCombo(bindings[item.id], mac).toLowerCase().includes(filter),
      );
      if (!rows.length) return "";
      return `<section class="shortcut-section">
        <h3 class="shortcut-section-title">${escapeHtml(title)}</h3>
        <div class="shortcut-rows">${rows.map((row) => renderRow(row, bindings, state, mac)).join("")}</div>
      </section>`;
    })
    .join("");
}

export function openShortcutsModal({ bindings: initialOverrides, api, onUpdate }) {
  const existing = document.querySelector("[data-shortcuts-dialog]");
  if (existing) existing.remove();
  const mac = detectMac();
  let overrides = { ...(initialOverrides || {}) };
  const modalState = { query: "", capturingId: null, conflict: null };
  const dialog = document.createElement("dialog");
  dialog.className = "shortcuts-dialog";
  dialog.dataset.shortcutsDialog = "true";

  const draw = () => {
    const bindings = effectiveBindings(overrides);
    const filter = modalState.query.trim().toLowerCase();
    const safetyKey = formatCombo("Mod+Enter", mac);
    dialog.innerHTML = `<div class="shortcuts-shell">
      <header class="shortcuts-head">
        <div>
          <h2>Keyboard shortcuts</h2>
          <p class="shortcuts-sub">On Windows and Linux, ⌘ is Ctrl and ⌥ is Alt.</p>
        </div>
        <label class="shortcuts-search">${icon("search", "sm")}<input type="search" value="${escapeHtml(
          modalState.query,
        )}" placeholder="Search shortcuts" aria-label="Search shortcuts" data-shortcuts-search></label>
        <button class="icon-button" type="button" data-shortcuts-close aria-label="Close">✕</button>
      </header>
      <div class="shortcuts-columns">
        <div class="shortcuts-col">${renderColumn(LEFT_SECTIONS, bindings, modalState, mac, filter)}</div>
        <div class="shortcuts-col">
          ${renderColumn(RIGHT_SECTIONS, bindings, modalState, mac, filter)}
          <div class="shortcuts-safety">
            No shortcut approves more than one thing, and ${escapeHtml(
              safetyKey,
            )} only works when the approval has focus, never from the message box.
          </div>
        </div>
      </div>
      <footer class="shortcuts-foot">
        <span>Hover a row and click Change to set your own keys.</span>
        <button class="shortcuts-reset" type="button" data-shortcuts-reset>Reset all to default</button>
      </footer>
    </div>`;
  };

  const persist = async () => {
    try {
      await api.shortcutsSave(overrides);
      onUpdate(overrides);
    } catch {
      onUpdate(overrides);
    }
  };

  dialog.addEventListener("input", (event) => {
    if (event.target?.dataset?.shortcutsSearch !== undefined) {
      modalState.query = event.target.value;
      const pos = event.target.selectionStart;
      draw();
      const next = dialog.querySelector("[data-shortcuts-search]");
      next?.focus();
      if (next && pos !== null) next.setSelectionRange(pos, pos);
    }
  });

  dialog.addEventListener("click", async (event) => {
    const closeBtn = event.target?.closest?.("[data-shortcuts-close]");
    if (closeBtn || event.target === dialog) {
      dialog.close();
      dialog.remove();
      return;
    }
    const changeBtn = event.target?.closest?.("[data-shortcut-change]");
    if (changeBtn) {
      modalState.capturingId = changeBtn.dataset.shortcutChange;
      modalState.conflict = null;
      draw();
      return;
    }
    if (event.target?.closest?.("[data-conflict-accept]") && modalState.conflict) {
      const { actionId, combo, other } = modalState.conflict;
      overrides[other.id] = null;
      overrides[actionId] = combo;
      modalState.conflict = null;
      modalState.capturingId = null;
      await persist();
      draw();
      return;
    }
    if (event.target?.closest?.("[data-conflict-cancel]")) {
      modalState.conflict = null;
      modalState.capturingId = null;
      draw();
      return;
    }
    if (event.target?.closest?.("[data-shortcuts-reset]")) {
      overrides = {};
      modalState.capturingId = null;
      modalState.conflict = null;
      await api.shortcutsReset().catch(() => {});
      onUpdate(overrides);
      draw();
    }
  });

  dialog.addEventListener("keydown", async (event) => {
    if (!modalState.capturingId) {
      if (event.key === "Escape") {
        event.preventDefault();
        dialog.close();
        dialog.remove();
      }
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      modalState.capturingId = null;
      modalState.conflict = null;
      draw();
      return;
    }
    const combo = comboFromEvent(event);
    if (!combo) return;
    const bindings = effectiveBindings(overrides);
    const other = findConflict(modalState.capturingId, combo, bindings);
    if (other) {
      modalState.conflict = { actionId: modalState.capturingId, combo, other };
      modalState.capturingId = null;
      draw();
      return;
    }
    overrides[modalState.capturingId] = combo;
    modalState.capturingId = null;
    modalState.conflict = null;
    await persist();
    draw();
  });

  draw();
  document.body.appendChild(dialog);
  dialog.showModal();
}
