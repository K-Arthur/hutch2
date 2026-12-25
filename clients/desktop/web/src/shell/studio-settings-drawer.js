import { renderSettingsDrawer } from "./views/studio-settings-view.js";
import { applyChange, buildPatch, createDraft, settingsGroup } from "./views/studio-settings-model.js";

const FOCUSABLE = 'button:not([disabled]), select:not([disabled]), input:not([disabled]), hutch-button, [tabindex]:not([tabindex="-1"])';

let open = null;

/** hutch-button keeps its real button in a shadow root, so focus goes there. */
function focusEl(node) {
  (node?.shadowRoot?.querySelector("button") || node)?.focus?.();
}

function findItem(ctx, planId, itemId) {
  const plan = (ctx.data?.studio?.plans || []).find((entry) => entry.plan_id === planId);
  const item = plan?.items?.find((entry) => entry.item_id === itemId);
  return plan && item ? { plan, item } : null;
}

function currentFocusKey(root) {
  const node = root.getRootNode().activeElement;
  if (!node || !root.contains(node)) return null;
  const setting = node.dataset?.setting || node.dataset?.settingInput;
  if (!setting) return null;
  const value = node.dataset.value ? `[data-value="${node.dataset.value}"]` : "";
  const attr = node.dataset.settingInput ? "data-setting-input" : "data-setting";
  return `[${attr}="${setting}"]${value}`;
}

function paint(state) {
  const focusKey = currentFocusKey(state.root);
  state.root.innerHTML = renderSettingsDrawer(state.plan, state.item, state.draft, state.ui);
  const target = (focusKey && state.root.querySelector(focusKey)) || state.root.querySelector(".studio-settings-close");
  focusEl(target);
}

function showError(state, message) {
  const line = state.root.querySelector("[data-studio-settings-error]");
  if (!line) return;
  line.hidden = !message;
  line.textContent = message || "";
}

export function closeSettingsDrawer() {
  if (!open) return;
  const { root, returnFocus } = open;
  open = null;
  root.remove();
  if (returnFocus?.isConnected) returnFocus.focus?.();
}

function reset(state) {
  state.draft = createDraft(state.item);
  state.ui = { violations: [], editing: "" };
  paint(state);
}

async function save(state) {
  const patch = buildPatch(state.item, state.draft);
  if (!patch) {
    closeSettingsDrawer();
    state.helpers.notice("No platform settings changed.");
    return;
  }
  try {
    const updated = await state.ctx.api.studioItemUpdate(state.plan.plan_id, state.item.item_id, patch);
    const report = await state.ctx.api.studioItemAction(state.plan.plan_id, state.item.item_id, "validate", {});
    await state.ctx.refreshRoute();
    const fresh = findItem(state.ctx, state.plan.plan_id, state.item.item_id);
    state.item = fresh?.item || updated;
    state.draft = createDraft(state.item);
    state.ui = { violations: report?.violations || [], editing: "" };
    if (report?.valid === false) {
      paint(state);
      showError(state, "Saved, but this post fails pre-flight checks. Fix the failing rows and save again.");
      return;
    }
    closeSettingsDrawer();
    state.helpers.notice("Platform settings saved. Approval was cleared and the post is back to draft.");
  } catch (error) {
    showError(state, error?.message || String(error));
  }
}

function runAction(state, action) {
  if (action === "close") closeSettingsDrawer();
  else if (action === "reset") reset(state);
  else if (action === "save") save(state);
  else if (action.startsWith("edit-")) {
    state.ui.editing = action.slice(5);
    paint(state);
    state.root.querySelector(`[data-setting-input="${state.ui.editing}"]`)?.focus();
  } else if (action.startsWith("clear-")) {
    applyChange(state.draft, action.slice(6), "");
    paint(state);
  }
}

function onClick(state, event) {
  const path = event.composedPath();
  const action = path.find((node) => node?.dataset?.studioSettingsAction !== undefined);
  if (action) return runAction(state, action.dataset.studioSettingsAction);
  const remove = path.find((node) => node?.dataset?.studioSettingsTagRemove !== undefined);
  if (remove) {
    applyChange(state.draft, "tags:remove", remove.dataset.studioSettingsTagRemove);
    return paint(state);
  }
  const control = path.find((node) => node?.dataset?.setting !== undefined && node.tagName === "BUTTON");
  if (!control) return undefined;
  if (control.dataset.toggle !== undefined) applyChange(state.draft, control.dataset.setting, control.getAttribute("aria-checked") !== "true");
  else applyChange(state.draft, control.dataset.setting, control.dataset.value);
  return paint(state);
}

function onChange(state, event) {
  const target = event.target;
  if (target.matches?.("select[data-setting]")) {
    applyChange(state.draft, target.dataset.setting, target.value);
    paint(state);
  } else if (target.matches?.('input[type="range"][data-setting]')) {
    applyChange(state.draft, target.dataset.setting, target.value);
    paint(state);
  } else if (target.matches?.("input[data-setting-input]")) {
    const field = target.dataset.settingInput;
    applyChange(state.draft, field, target.value);
    if (field !== "tags:add") state.ui.editing = "";
    paint(state);
  }
}

function onInput(state, event) {
  const target = event.target;
  if (!target.matches?.('input[type="range"][data-setting]')) return;
  applyChange(state.draft, target.dataset.setting, target.value);
  const max = Number(target.max) || 1;
  target.closest(".studio-slider")?.style.setProperty("--pos", `${Math.round((Number(target.value) / max) * 100)}%`);
}

function trapFocus(state, event) {
  if (event.key !== "Tab") return;
  const items = [...state.root.querySelectorAll(FOCUSABLE)];
  if (!items.length) return;
  const active = state.root.getRootNode().activeElement;
  const first = items[0];
  const last = items[items.length - 1];
  if (event.shiftKey && active === first) { event.preventDefault(); focusEl(last); }
  else if (!event.shiftKey && active === last) { event.preventDefault(); focusEl(first); }
}

function onKeydown(state, event) {
  if (event.key === "Escape") {
    event.preventDefault();
    closeSettingsDrawer();
  } else if (event.key === "Enter" && event.target.matches?.('input[data-setting-input="tags:add"]')) {
    event.preventDefault();
    onChange(state, event);
  } else {
    trapFocus(state, event);
  }
}

/**
 * Open the platform settings drawer over the studio view. `helpers.notice`
 * reports the outcome in the studio notice line.
 */
export function openSettingsDrawer(ctx, planId, itemId, helpers) {
  closeSettingsDrawer();
  const found = findItem(ctx, planId, itemId);
  if (!found || !settingsGroup(found.item.platform)) return;
  const host = document.querySelector(".main") || document.body;
  const root = document.createElement("div");
  root.dataset.studioSettingsRoot = "true";
  host.appendChild(root);
  const state = {
    ctx,
    helpers,
    root,
    plan: found.plan,
    item: found.item,
    draft: createDraft(found.item),
    ui: { violations: [], editing: "" },
    returnFocus: document.activeElement,
  };
  open = state;
  root.addEventListener("click", (event) => onClick(state, event));
  root.addEventListener("change", (event) => onChange(state, event));
  root.addEventListener("input", (event) => onInput(state, event));
  root.addEventListener("keydown", (event) => onKeydown(state, event));
  paint(state);
}
