import { buildCapsBody, formatCapInput, parseCapInput } from "./spend-model.js";

function setStatus(screen, state, message) {
  screen.dataset.saveState = state;
  const status = screen.querySelector("[data-cap-save-status]");
  if (status) status.textContent = message;
}

function showError(screen, message) {
  const error = screen.querySelector("[data-cap-error]");
  if (!error) return;
  error.hidden = !message;
  error.textContent = message || "";
}

function readForm(screen) {
  const parsed = { per_run: null, per_day: null, classes: {} };
  for (const input of screen.querySelectorAll("[data-cap-input]")) {
    const key = input.dataset.capInput || "";
    const result = parseCapInput(input.value);
    if (!result.ok) return { ok: false, message: result.message, key };
    if (key === "per_run_usd") parsed.per_run = result.value;
    else if (key === "per_day_usd") parsed.per_day = result.value;
    else if (key.startsWith("class:")) parsed.classes[key.slice("class:".length)] = result.value;
  }
  return { ok: true, parsed };
}

function applyCapsToInputs(screen, caps) {
  for (const input of screen.querySelectorAll("[data-cap-input]")) {
    const key = input.dataset.capInput || "";
    let value = null;
    if (key === "per_run_usd") value = caps.per_run_usd;
    else if (key === "per_day_usd") value = caps.per_day_usd;
    else if (key.startsWith("class:")) {
      value = caps.per_action_class_usd?.[key.slice("class:".length)] ?? null;
    }
    input.value = formatCapInput(value);
  }
}

function updateSpendState(ctx, response) {
  const spend = ctx.state?.data?.spend;
  if (spend) spend.caps = response;
  if (ctx.state?.spend?.caps) ctx.state.spend.caps = response;
}

async function saveCaps(screen, ctx, button) {
  if (button?.hasAttribute("disabled")) return;
  const form = readForm(screen);
  if (!form.ok) {
    showError(screen, `Cap edit failed: ${form.message} The cap was not saved.`);
    setStatus(screen, "failed", "Save failed — the cap was not saved.");
    return;
  }
  const body = buildCapsBody(form.parsed);
  button?.setAttribute("loading", "");
  button?.setAttribute("disabled", "");
  setStatus(screen, "saving", "Saving…");
  showError(screen, "");
  try {
    const response = await ctx.api.setCaps(body);
    if (!response || response.available !== true || !response.caps) {
      throw new Error(response?.unavailable_reason || "the policy engine did not accept the caps");
    }
    applyCapsToInputs(screen, response.caps);
    updateSpendState(ctx, response);
    screen.dataset.savedCaps = JSON.stringify(response.caps);
    setStatus(
      screen,
      "saved",
      "Saved. The policy engine reads these caps on its next check; no daemon restart is needed.",
    );
  } catch (error) {
    const message = error?.message || String(error);
    setStatus(screen, "failed", "Save failed — the cap was not saved.");
    showError(screen, `Cap edit failed: ${message}. The previous cap is still in effect.`);
  } finally {
    button?.removeAttribute("loading");
    button?.removeAttribute("disabled");
  }
}

export function bindSpend(main, ctx) {
  const screen = main.querySelector("[data-spend-view]");
  if (!screen) return;
  const button = screen.querySelector('[data-action="save-caps"]');
  if (!button) return;
  const initial = ctx.data?.spend?.caps?.caps;
  if (initial) screen.dataset.savedCaps = JSON.stringify(initial);
  button.addEventListener("click", () => saveCaps(screen, ctx, button));
}
