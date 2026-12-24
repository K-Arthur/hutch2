import {
  detectComposerTrigger,
  renderAssistantPopover,
  renderCapPopover,
  renderMentionPopover,
  renderModePopover,
  renderModelPopover,
  renderSlashPopover,
  renderSteerChoicePopover,
} from "./composer-popovers.js";
import {
  saveModelSelection,
  savePersistentSelection,
} from "./composer-persistent.js";
import { renderPasteChips, renderQueuedBanner, showToast } from "./composer-flows.js";
import { handleComposerTalk } from "./voice-mode.js";
import { livePrivateRunId, runSessionExport } from "./export-menu.js";
import { startEditLastMessage } from "./edit-message.js";
import { parseCapInput } from "./spend-model.js";
import { syncComposerPopoverAria } from "./composer-popover-aria.js";
const ROW_SELECTORS = {
  mention: "[data-pick-mention]",
  slash: "[data-pick-slash]",
  assistant: "[data-pick-assistant]",
  model: "[data-pick-model]",
  mode: "[data-pick-run-mode]",
  cap: "[data-pick-cap]",
  steer: "[data-steer-choice]",
};
export function bindComposerInteractions({
  main, composer, ctx, isPrivate, getTargetBot, setTargetBot, onSend, onStop, onOpenModel,
}) {
  const popSlot = main.querySelector("[data-composer-popovers]");
  const queueSlot = main.querySelector("[data-queued-slot]");
  const ui = (ctx.state.composerUi ||= { pastes: [], queuedPrompt: "" });
  ui.pastes ||= [];
  if (ui.persistent === undefined) ui.persistent = null;
  let activePopover = null;
  let popoverIndex = 0;
  let modelCatalog = null;
  let modelQuery = "";
  const rows = () => {
    const selector = ROW_SELECTORS[activePopover];
    return selector && popSlot ? [...popSlot.querySelectorAll(selector)] : [];
  };
  const syncAttr = () => syncComposerPopoverAria(composer, activePopover);
  const markSelection = () => {
    const list = rows();
    if (!list.length) return;
    popoverIndex = Math.max(0, Math.min(popoverIndex, list.length - 1));
    list.forEach((row, index) => {
      row.classList.toggle("is-selected", index === popoverIndex);
      row.setAttribute("aria-selected", String(index === popoverIndex));
    });
  };
  const closePopover = (focus = false) => {
    activePopover = null;
    popoverIndex = 0;
    if (popSlot) popSlot.innerHTML = "";
    syncAttr();
    if (focus) composer?.focusInput?.();
  };
  const openPopover = (kind, html, { focusSearch = false } = {}) => {
    activePopover = kind;
    popoverIndex = 0;
    if (!popSlot) return;
    popSlot.innerHTML = html;
    syncAttr();
    markSelection();
    if (focusSearch) popSlot.querySelector("[data-model-search]")?.focus();
  };
  const pasteSlot = () => {
    if (!composer) return null;
    let slot = composer.querySelector("[data-paste-slot]");
    if (!slot) {
      slot = document.createElement("div");
      slot.dataset.pasteSlot = "";
      const chips = composer.querySelector("[data-composer-chips]");
      if (chips) chips.prepend(slot);
      else composer.prepend(slot);
    }
    return slot;
  };
  const syncPastes = () => {
    const slot = pasteSlot();
    if (slot) slot.innerHTML = renderPasteChips(ui.pastes);
  };
  const openModelPicker = async () => {
    if (!modelCatalog) {
      modelCatalog = await ctx.api.modelsCatalog().catch(() => ({ providers: [], local: {} }));
    }
    const runMode = ctx.state.preferences?.models?.run_mode || "hybrid";
    openPopover("model", renderModelPopover(modelCatalog, {
      selectedModel: ui.modelOverride || "",
      selectedProvider: ui.providerOverride || "",
      persistent: Boolean(ui.persistent),
      runMode,
      query: modelQuery,
    }), { focusSearch: true });
  };
  if (onOpenModel) onOpenModel(openModelPicker);
  const capState = () => ui.capsView;
  const openCapPopover = () => {
    const caps = capState();
    const available = caps?.available === true;
    const current = available ? caps.caps?.per_run_usd ?? null : null;
    openPopover("cap", renderCapPopover(current, available));
  };
  const applyCap = async (raw) => {
    const caps = capState();
    if (caps?.available !== true) {
      ctx.showError(new Error(caps?.unavailable_reason || "Policy caps could not be read."));
      return;
    }
    const parsed = parseCapInput(raw);
    if (!parsed.ok) {
      showToast(parsed.message);
      return;
    }
    const existing = caps.caps || { per_run_usd: null, per_day_usd: null, per_action_class_usd: {} };
    try {
      const response = await ctx.api.setCaps({
        per_run_usd: parsed.value,
        per_day_usd: existing.per_day_usd ?? null,
        per_action_class_usd: existing.per_action_class_usd || {},
      });
      ui.capsView = response;
      if (ctx.state.spend?.caps?.caps) {
        ctx.state.spend.caps = response;
      }
      const label = response?.available === true && parsed.value !== null
        ? `$${Number(parsed.value).toFixed(2)} cap`
        : "No cap";
      composer?.setAttribute("cap", label);
      closePopover();
    } catch (error) {
      ctx.showError(error);
    }
  };
  composer?.addEventListener("hutch-composer-input", (event) => {
    const { value, cursor } = event.detail || {};
    if (composer.hasAttribute("running") && String(value || "").trim()) {
      openPopover("steer", renderSteerChoicePopover(getTargetBot().name));
      return;
    }
    const trigger = detectComposerTrigger(value, cursor);
    if (!trigger) {
      if (["mention", "slash", "steer"].includes(activePopover)) closePopover();
      return;
    }
    if (trigger.kind === "mention") {
      openPopover("mention", renderMentionPopover(ctx.state.assistants, trigger.query, 0));
    } else if (trigger.kind === "slash") {
      openPopover("slash", renderSlashPopover(trigger.query, 0));
    }
  });
  composer?.addEventListener("hutch-composer-open-assistant", () => {
    if (activePopover === "assistant") return closePopover();
    openPopover("assistant", renderAssistantPopover(ctx.state.assistants, getTargetBot().id));
  });
  composer?.addEventListener("hutch-composer-open-model", openModelPicker);
  composer?.addEventListener("hutch-composer-open-mode", () => {
    if (activePopover === "mode") return closePopover();
    const mode = ctx.state.preferences?.models?.run_mode || "hybrid";
    openPopover("mode", renderModePopover(mode));
  });
  composer?.addEventListener("hutch-composer-open-cap", () => {
    if (activePopover === "cap") return closePopover();
    openCapPopover();
  });
  composer?.addEventListener("hutch-composer-talk", (event) => handleComposerTalk(event.detail?.mode || "dictation"));
  composer?.addEventListener("hutch-composer-long-paste", async (event) => {
    const { text, lines, bytes } = event.detail || {};
    if (!text) return;
    if (isPrivate) {
      composer.setValue((composer.getValue() || "") + text);
      return;
    }
    try {
      const chatId = ctx.route?.id || "main";
      const view = await ctx.api.createPastedAttachment(text, chatId, chatId);
      ui.pastes.push({ name: view.file.name, path: view.file.path, href: view.href, lines, bytes });
      syncPastes();
      showToast("Long paste turned into a file so the chat stays readable. Undo pastes it as text.", {
        undo: () => {
          ui.pastes.pop();
          syncPastes();
          composer.setValue((composer.getValue() || "") + text);
          composer.focusInput();
        },
      });
    } catch (error) {
      ctx.showError(error);
    }
  });
  composer?.addEventListener("hutch-composer-queue", (event) => {
    ui.queuedPrompt = event.detail?.text || "";
    closePopover();
    if (queueSlot) queueSlot.innerHTML = renderQueuedBanner(ui.queuedPrompt);
  });
  composer?.addEventListener("hutch-composer-steer", async (event) => {
    const text = event.detail?.text || "";
    closePopover();
    if (!text) return;
    await onStop();
    await onSend(text);
  });
  composer?.addEventListener("hutch-composer-stop", () => {
    closePopover();
    onStop();
  });
  composer?.addEventListener("hutch-composer-edit-last", () => {
    if (isPrivate) return;
    startEditLastMessage({ main, assistantName: getTargetBot().name, onSend });
  });
  main.addEventListener("input", (event) => {
    if (event.target?.dataset?.modelSearch !== undefined) {
      modelQuery = event.target.value;
      openModelPicker();
    }
  });
  main.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const removePaste = path.find((n) => n?.dataset?.removePaste !== undefined);
    if (removePaste) {
      ui.pastes.splice(Number(removePaste.dataset.removePaste), 1);
      syncPastes();
      return;
    }
    if (path.find((n) => n?.dataset?.queuedRemove !== undefined)) {
      ui.queuedPrompt = "";
      if (queueSlot) queueSlot.innerHTML = "";
      return;
    }
    if (path.find((n) => n?.dataset?.queuedEdit !== undefined)) {
      composer?.setValue(ui.queuedPrompt || "");
      ui.queuedPrompt = "";
      if (queueSlot) queueSlot.innerHTML = "";
      composer?.focusInput();
      return;
    }
    const mention = path.find((n) => n?.dataset?.pickMention);
    if (mention) {
      const bot = ctx.state.assistants.find((a) => a.id === mention.dataset.pickMention);
      if (bot) {
        setTargetBot(bot);
        const cur = composer.getValue().replace(/@[a-zA-Z0-9_-]*$/, `@${bot.name} `);
        composer.setValue(cur);
        composer.focusInput();
      }
      return closePopover();
    }
    const slash = path.find((n) => n?.dataset?.pickSlash);
    if (slash) {
      const cmd = slash.dataset.pickSlash;
      closePopover();
      composer.setValue("");
      if (cmd === "/private") ctx.navigate("#/private");
      else if (cmd === "/model") openModelPicker();
      else if (cmd === "/cap") openCapPopover();
      else if (cmd === "/attach") composer.emit("hutch-composer-attach");
      else if (cmd === "/remember") {
        composer.setValue("Please remember: ");
        composer.focusInput();
      } else if (cmd === "/summary") {
        onSend("Please summarize what we have done in this chat so far.");
      } else if (cmd === "/export markdown" || cmd === "/export json") {
        runSessionExport(ctx.state, cmd === "/export json" ? "json" : "markdown", { api: ctx.api, showError: ctx.showError, showToast, livePrivate: livePrivateRunId() });
      }
      return;
    }
    const pickBot = path.find((n) => n?.dataset?.pickAssistant);
    if (pickBot) {
      const bot = ctx.state.assistants.find((a) => a.id === pickBot.dataset.pickAssistant);
      if (bot) setTargetBot(bot);
      return closePopover();
    }
    const pickModel = path.find((n) => n?.dataset?.pickModel);
    if (pickModel) {
      const modelId = pickModel.dataset.pickModel;
      const providerId = pickModel.dataset.pickProvider;
      const bot = getTargetBot();
      closePopover();
      try {
        await saveModelSelection({ api: ctx.api, bot, ui, modelCatalog, modelId, providerId });
        composer?.setAttribute("model", modelId);
        showToast(`Saved ${modelId} for ${bot.name}. It is used for new runs after the engine restarts.`);
      } catch (error) {
        ctx.showError(error);
      }
      return;
    }
    const pickPersistent = path.find((n) => n?.dataset?.pickPersistent);
    if (pickPersistent) {
      const next = pickPersistent.dataset.pickPersistent === "true";
      const bot = getTargetBot();
      try {
        const outcome = await savePersistentSelection({ api: ctx.api, bot, ui, modelCatalog, next });
        if (outcome.error) {
          showToast(outcome.error);
          if (outcome.close) closePopover();
          return;
        }
        showToast(next ? "Persistent mode on for this model." : "Standard mode on for this model.");
        openModelPicker();
      } catch (error) {
        ctx.showError(error);
      }
      return;
    }
    const pickMode = path.find((n) => n?.dataset?.pickRunMode);
    if (pickMode) {
      const nextMode = pickMode.dataset.pickRunMode;
      try {
        const prefs = await ctx.api.preferencesPatch({ models: { run_mode: nextMode } });
        ctx.state.preferences = prefs;
        const labels = { hybrid: "Hybrid", local_only: "Local only", strict_offline: "Strict offline" };
        composer?.setAttribute("mode", labels[nextMode] || "Hybrid");
      } catch (error) {
        ctx.showError(error);
      }
      return closePopover();
    }
    const pickCap = path.find((n) => n?.dataset?.pickCap);
    if (pickCap) return applyCap(pickCap.dataset.pickCap);
    if (path.find((n) => n?.dataset?.capApply !== undefined)) {
      const input = popSlot?.querySelector("[data-cap-custom]");
      return applyCap(input?.value ?? "");
    }
    const steer = path.find((n) => n?.dataset?.steerChoice);
    if (steer) {
      const text = composer.getValue().trim();
      composer.setValue("");
      closePopover();
      if (!text) return;
      if (steer.dataset.steerChoice === "queue") {
        ui.queuedPrompt = text;
        if (queueSlot) queueSlot.innerHTML = renderQueuedBanner(text);
      } else {
        await onStop();
        await onSend(text);
      }
    }
  });
  main.addEventListener("keydown", (event) => {
    if (!activePopover) return;
    if (event.key === "Escape") {
      event.preventDefault();
      closePopover(true);
      return;
    }
    const list = rows();
    if (event.target?.dataset?.modelSearch !== undefined) {
      if (event.key === "Enter" && list.length) {
        event.preventDefault();
        list[popoverIndex]?.click();
      }
      return;
    }
    if (!list.length) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      popoverIndex = (popoverIndex + 1) % list.length;
      markSelection();
      list[popoverIndex]?.scrollIntoView?.({ block: "nearest" });
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      popoverIndex = (popoverIndex - 1 + list.length) % list.length;
      markSelection();
      list[popoverIndex]?.scrollIntoView?.({ block: "nearest" });
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      if (activePopover === "steer" && event.altKey) {
        popSlot?.querySelector('[data-steer-choice="now"]')?.click();
      } else {
        list[popoverIndex]?.click();
      }
    }
  });
  return {
    getQueued: () => ui.queuedPrompt,
    clearQueued: () => {
      ui.queuedPrompt = "";
      if (queueSlot) queueSlot.innerHTML = "";
    },
    pasteContext: () => (ui.pastes || []).map((p) => `Attached pasted file: ${p.path}`).join("\n"),
    clearPastes: () => {
      ui.pastes = [];
      syncPastes();
    },
  };
}
