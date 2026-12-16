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
import { openTalkModal, renderPasteChips, renderQueuedBanner, showToast } from "./composer-flows.js";

export function bindComposerInteractions({
  main, composer, ctx, isPrivate, getTargetBot, setTargetBot, onSend, onStop, onOpenModel,
}) {
  const popSlot = main.querySelector("[data-composer-popovers]");
  const queueSlot = main.querySelector("[data-queued-slot]");
  const ui = (ctx.state.composerUi ||= { pastes: [], queuedPrompt: "" });
  let activePopover = null;
  let modelCatalog = null;
  let modelQuery = "";

  const closePopover = () => {
    activePopover = null;
    if (popSlot) popSlot.innerHTML = "";
  };

  const syncPastes = () => {
    composer?.querySelectorAll("[data-paste-chip]")?.forEach((n) => n.remove());
    const html = renderPasteChips(ui.pastes);
    if (html && composer) composer.insertAdjacentHTML("afterbegin", html);
  };

  const openModelPicker = async () => {
    activePopover = "model";
    if (!modelCatalog) {
      modelCatalog = await ctx.api.modelsCatalog().catch(() => ({ providers: [], local: {} }));
    }
    if (!popSlot) return;
    const runMode = ctx.state.preferences?.models?.run_mode || "hybrid";
    popSlot.innerHTML = renderModelPopover(modelCatalog, {
      selectedModel: ui.modelOverride || "",
      runMode,
      query: modelQuery,
    });
    popSlot.querySelector("[data-model-search]")?.focus();
  };

  if (onOpenModel) onOpenModel(openModelPicker);

  composer?.addEventListener("hutch-composer-input", (event) => {
    const { value, cursor } = event.detail || {};
    if (composer.hasAttribute("running") && String(value || "").trim()) {
      activePopover = "steer";
      if (popSlot) popSlot.innerHTML = renderSteerChoicePopover(getTargetBot().name);
      return;
    }
    const trigger = detectComposerTrigger(value, cursor);
    if (!trigger) {
      if (activePopover === "mention" || activePopover === "slash" || activePopover === "steer") closePopover();
      return;
    }
    if (trigger.kind === "mention") {
      activePopover = "mention";
      if (popSlot) popSlot.innerHTML = renderMentionPopover(ctx.state.assistants, trigger.query);
    } else if (trigger.kind === "slash") {
      activePopover = "slash";
      if (popSlot) popSlot.innerHTML = renderSlashPopover(trigger.query);
    }
  });

  composer?.addEventListener("hutch-composer-open-assistant", () => {
    if (activePopover === "assistant") return closePopover();
    activePopover = "assistant";
    if (popSlot) popSlot.innerHTML = renderAssistantPopover(ctx.state.assistants, getTargetBot().id);
  });

  composer?.addEventListener("hutch-composer-open-model", openModelPicker);

  composer?.addEventListener("hutch-composer-open-mode", () => {
    if (activePopover === "mode") return closePopover();
    activePopover = "mode";
    const mode = ctx.state.preferences?.models?.run_mode || "hybrid";
    if (popSlot) popSlot.innerHTML = renderModePopover(mode);
  });

  composer?.addEventListener("hutch-composer-open-cap", () => {
    if (activePopover === "cap") return closePopover();
    activePopover = "cap";
    if (popSlot) popSlot.innerHTML = renderCapPopover(ui.capOverride || "0.50");
  });

  composer?.addEventListener("hutch-composer-talk", () => {
    openTalkModal({
      state: ctx.state,
      onSend: (text) => onSend(text),
    });
  });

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
    const bubbles = [...main.querySelectorAll("[data-user-message]")];
    const last = bubbles[bubbles.length - 1];
    if (!last || isPrivate) return;
    const oldText = last.textContent.trim();
    const box = document.createElement("div");
    box.className = "edit-bubble-box";
    box.innerHTML = `<textarea rows="3">${oldText}</textarea>
      <div class="edit-bubble-foot">
        <span>${getTargetBot().name} starts again from here · Esc cancels</span>
        <span class="spacer"></span>
        <button class="row-action" type="button" data-edit-cancel>Cancel</button>
        <hutch-button kind="primary" size="sm" data-edit-save>Save and run again</hutch-button>
      </div>`;
    last.replaceWith(box);
    const area = box.querySelector("textarea");
    area?.focus();
    const restore = () => box.replaceWith(last);
    box.querySelector("[data-edit-cancel]")?.addEventListener("click", restore);
    area?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") restore();
    });
    box.querySelector("[data-edit-save]")?.addEventListener("click", async () => {
      const nextText = area.value.trim();
      restore();
      if (nextText) await onSend(nextText);
    });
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
      else if (cmd === "/cap") {
        activePopover = "cap";
        if (popSlot) popSlot.innerHTML = renderCapPopover(ui.capOverride || "0.50");
      } else if (cmd === "/attach") composer.emit("hutch-composer-attach");
      else if (cmd === "/remember") {
        composer.setValue("Please remember: ");
        composer.focusInput();
      } else if (cmd === "/summary") {
        onSend("Please summarize what we have done in this chat so far.");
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
      ui.modelOverride = pickModel.dataset.pickModel;
      ui.providerOverride = pickModel.dataset.pickProvider;
      composer?.setAttribute("model", ui.modelOverride);
      closePopover();
      if (isPrivate && ctx.state.privateSession) {
        ctx.state.privateSession.modelOverride = ui.modelOverride;
        ctx.state.privateSession.providerOverride = ui.providerOverride;
        ctx.refreshRoute();
      }
      return;
    }
    const pickMode = path.find((n) => n?.dataset?.pickRunMode);
    if (pickMode) {
      const nextMode = pickMode.dataset.pickRunMode;
      const prefs = await ctx.api.preferencesPatch({ models: { run_mode: nextMode } });
      ctx.state.preferences = prefs;
      const labels = { hybrid: "Hybrid", local_only: "Local only", strict_offline: "Strict offline" };
      composer?.setAttribute("mode", labels[nextMode] || "Hybrid");
      return closePopover();
    }
    const pickCap = path.find((n) => n?.dataset?.pickCap);
    if (pickCap) {
      ui.capOverride = pickCap.dataset.pickCap;
      composer?.setAttribute("cap", `$${ui.capOverride} cap`);
      await ctx.api.setCaps({ per_run_usd: Number(ui.capOverride), per_day_usd: null, per_action_class_usd: {} }).catch(() => {});
      return closePopover();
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
    if (event.key === "Escape" && activePopover) {
      event.preventDefault();
      closePopover();
    }
  });

  return {
    getQueued: () => ui.queuedPrompt,
    clearQueued: () => {
      ui.queuedPrompt = "";
      if (queueSlot) queueSlot.innerHTML = "";
    },
    pasteContext: () =>
      (ui.pastes || []).map((p) => `Attached pasted file: ${p.path}`).join("\n"),
    clearPastes: () => {
      ui.pastes = [];
    },
  };
}
