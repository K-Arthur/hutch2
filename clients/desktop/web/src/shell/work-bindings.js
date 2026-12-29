import { navigate } from "./router.js";
import { bindFeedEditorText, bindFeedFirstRun } from "./feed-editor-bind.js";
import { openPlanEstimateDialog } from "./views/feed-editor.js";
import { openAddAssistantModal, openEditAssistantModal } from "./views/assistant-modals.js";
import { openNewRoutineModal } from "./views/routines.js";
import { renderMemory } from "./views/memory.js";

export function bindActivity(main, ctx) {
  const view = main.querySelector("[data-activity-view]");
  if (!view) return;
  view.addEventListener("change", async (event) => {
    const sel = event.target?.closest?.("[data-activity-bot-filter]");
    if (!sel) return;
    ctx.state.activityBotFilter = sel.value || "all";
    await ctx.refreshRoute();
  });
  view.addEventListener("click", async (event) => {
    const updateRetry = event.composedPath().find((n) => n?.dataset?.updateRetry !== undefined);
    if (updateRetry) {
      const prompt = updateRetry.dataset.prompt || "";
      const botId = updateRetry.dataset.botId || "default";
      if (prompt) {
        const run = await ctx.api.createRun(botId, prompt);
        await ctx.refreshAll();
        navigate(`#/chat/${encodeURIComponent(run.id)}`);
      }
      return;
    }
    const actRetry = event.composedPath().find((n) => n?.dataset?.activityRetry);
    if (actRetry) {
      const chatId = actRetry.dataset.activityRetry;
      const botId = actRetry.dataset.botId || "default";
      const chat = await ctx.api.getChat(chatId).catch(() => null);
      const userMsg = chat?.messages?.find((m) => m.kind === "user")?.text;
      if (userMsg) {
        const run = await ctx.api.createRun(botId, userMsg);
        await ctx.refreshAll();
        navigate(`#/chat/${encodeURIComponent(run.id)}`);
      } else {
        navigate(`#/chat/${encodeURIComponent(chatId)}`);
      }
    }
  });
  const decide = async (approvalId, decision, standingRule = null) => {
    if (!approvalId || !decision) return;
    try {
      const res = await ctx.api.decideApprovalResult(
        approvalId,
        decision,
        false,
        standingRule,
      );
      const notices = (ctx.state.approvalNotices ||= {});
      if (res?.ok) delete notices[approvalId];
      else notices[approvalId] = { message: res?.error?.message || "Decision refused." };
      await ctx.refreshAll();
    } catch (error) {
      ctx.showError(error);
    }
  };
  view.addEventListener("hutch-approval", (event) => {
    const { approvalId, decision } = event.detail || {};
    if (decision === "approve_class") {
      const card = (ctx.data?.approvals?.cards || []).find((item) => item.id === approvalId);
      if (!card) {
        ctx.showError("Open Approvals to review this request before allowing a future permission.");
        return;
      }
      openApprovalScopeDialog(card, null, (choice, rule) =>
        decide(approvalId, choice, rule),
      );
      return;
    }
    decide(approvalId, decision);
  });
}

export function bindFeed(main, ctx) {
  const first = main.querySelector("[data-feed-first-run]");
  if (first) {
    bindFeedFirstRun(first, ctx);
    return;
  }
  const view = main.querySelector("[data-feed-view]");
  if (!view) return;
  const ui = (ctx.state.feedUi ||= {});
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const closeWhy = path.find((n) => n?.dataset?.closeWhy !== undefined);
    if (closeWhy) { ui.whyCardId = null; await ctx.refreshRoute(); return; }
    const muteBtn = path.find((n) => n?.dataset?.muteSource);
    if (muteBtn) { await ctx.api.feedMuteSource(muteBtn.dataset.muteSource, true); ui.whyCardId = null; await ctx.refreshRoute(); return; }
    const unmuteBtn = path.find((n) => n?.dataset?.unmuteSource);
    if (unmuteBtn) { await ctx.api.feedMuteSource(unmuteBtn.dataset.unmuteSource, false); await ctx.refreshRoute(); return; }

    const actBtn = path.find((n) => n?.dataset?.feedAction);
    if (!actBtn) return;
    const action = actBtn.dataset.feedAction;
    const cardId = actBtn.dataset.feedCardId;
    const card = (ctx.data?.feed?.cards || []).find((c) => c.id === cardId);
    if (action === "why") { ui.whyCardId = cardId; await ctx.refreshRoute(); return; }
    if (action === "dismiss" || action === "ignore") { await ctx.api.feedDismiss(cardId); await ctx.refreshRoute(); return; }
    if (action === "start" && card) {
      openPlanEstimateDialog(card, {
        onStart: async () => {
          const run = await ctx.api.createRun("default", `Follow up on feed item: ${card.title}\n\n${card.body || ""}`);
          await ctx.refreshAll();
          navigate(`#/chat/${encodeURIComponent(run.id)}`);
        },
      });
      return;
    }
    if (action === "discuss" && card) {
      const run = await ctx.api.createRun("default", `Discuss this feed item with me before taking action: ${card.title}\n\n${card.body || ""}`);
      await ctx.refreshAll();
      navigate(`#/chat/${encodeURIComponent(run.id)}`);
    }
  });
}

export function bindFeedEditor(main, ctx) {
  const editor = main.querySelector("[data-feed-editor]");
  if (!editor) return;
  bindFeedEditorText(editor, ctx.data?.feedDoc?.content || "");
  editor.addEventListener("click", async (event) => {
    const restoreBtn = event.composedPath().find((n) => n?.dataset?.restoreVersion);
    if (!restoreBtn) return;
    try {
      await ctx.api.feedVersionRestore(restoreBtn.dataset.restoreVersion);
      await ctx.refreshRoute();
    } catch (err) { ctx.showError(err); }
  });
}

export function bindAssistants(main, ctx) {
  main.addEventListener("click", async (event) => {
    const path = event.composedPath();
    if (path.find((n) => n?.dataset?.action === "open-add-assistant")) {
      openAddAssistantModal({
        onCreated: async (bot) => {
          ctx.state.assistants = await ctx.api.listAssistants();
          navigate(`#/assistants/${encodeURIComponent(bot.id)}`);
        },
        onDescribeInChat: async (prompt) => {
          const run = await ctx.api.createRun("default", prompt);
          await ctx.refreshAll();
          navigate(`#/chat/${encodeURIComponent(run.id)}`);
        },
      });
      return;
    }
    const editBtn = path.find((n) => n?.dataset?.action === "open-edit-assistant");
    if (editBtn) {
      const botId = editBtn.dataset.botId;
      const view = ctx.data?.assistant || ctx.data?.preview || await ctx.api.getAssistant(botId);
      if (view?.assistant) {
        openEditAssistantModal(view.assistant, {
          onSaved: async () => {
            ctx.state.assistants = await ctx.api.listAssistants();
            await ctx.refreshAll();
          },
        });
      }
      return;
    }
    const pauseBtn = path.find((n) => n?.dataset?.action === "toggle-pause-assistant");
    if (pauseBtn) {
      const botId = pauseBtn.dataset.botId;
      const paused = pauseBtn.dataset.paused !== "true";
      try {
        await ctx.api.botUpdate(botId, { paused });
        ctx.state.assistants = await ctx.api.listAssistants();
        await ctx.refreshAll();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const memBtn = path.find((n) => n?.dataset?.openBotMemory);
    if (memBtn) {
      try { await ctx.api.memoryOpen(`bot-${memBtn.dataset.openBotMemory}`); } catch (err) { ctx.showError(err); }
    }
  });
}

export function bindAddons(main, ctx) {
  const view = main.querySelector(".addons-view");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    if (path.find((n) => n?.dataset?.closeSkillModal !== undefined) || event.target?.dataset?.skillModal !== undefined) {
      ctx.state.selectedSkill = null;
      await ctx.refreshRoute();
      return;
    }
    const inspectBtn = path.find((n) => n?.dataset?.inspectSkill);
    if (inspectBtn) {
      try {
        ctx.state.selectedSkill = await ctx.api.skillGet(inspectBtn.dataset.inspectSkill);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const approveBtn = path.find((n) => n?.dataset?.approveSkill);
    if (approveBtn) {
      try {
        await ctx.api.skillPassGate(approveBtn.dataset.approveSkill, approveBtn.dataset.skillDigest || "");
        ctx.state.selectedSkill = null;
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const reloadBtn = path.find((n) => n?.dataset?.reloadSkills !== undefined);
    if (reloadBtn) {
      try {
        await ctx.api.skillsReload();
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const toggleBtn = path.find((n) => n?.dataset?.toggleSkill);
    if (toggleBtn) {
      const enabled = toggleBtn.dataset.skillEnabled !== "true";
      try {
        await ctx.api.skillSetEnabled(toggleBtn.dataset.toggleSkill, enabled);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
    }
  });
}

function applyRoutineFilters(view) {
  const filter = view.dataset.filter || "all";
  const query = (view.querySelector("[data-routine-search]")?.value || "").trim().toLowerCase();
  const key = { all: "", on: "on", running: "running", failing: "failing", waiting: "waiting", paused: "paused" }[filter] || "";
  for (const row of view.querySelectorAll(".routine-row:not(.routine-head)")) {
    const matchesFilter = !key || row.dataset[key] === "true";
    const matchesQuery = !query || row.textContent.toLowerCase().includes(query);
    row.hidden = !(matchesFilter && matchesQuery);
  }
}

export function bindRoutines(main, ctx) {
  const runView = main.querySelector(".routine-run-view");
  if (runView) {
    bindRoutineRun(runView, ctx);
    return;
  }
  const view = main.querySelector(".routines-view");
  if (!view) return;
  view.addEventListener("input", (event) => {
    if (event.target.closest("[data-routine-search]")) applyRoutineFilters(view);
  });
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    if (path.find((n) => n?.dataset?.action === "open-new-routine")) {
      openNewRoutineModal(ctx.state.assistants, { onCreated: () => ctx.refreshRoute() });
      return;
    }
    const filter = path.find((n) => n?.dataset?.routineFilter);
    if (filter) {
      view.dataset.filter = filter.dataset.routineFilter;
      for (const chip of view.querySelectorAll("[data-routine-filter]")) {
        chip.setAttribute("aria-pressed", chip === filter ? "true" : "false");
      }
      applyRoutineFilters(view);
      return;
    }
    const openRun = path.find((n) => n?.dataset?.openRoutineRun);
    if (openRun) {
      window.location.hash = `#/routines?run=${encodeURIComponent(openRun.dataset.openRoutineRun)}&firing=${encodeURIComponent(openRun.dataset.firing || "")}`;
      return;
    }
    const edit = path.find((n) => n?.dataset?.editRoutine);
    if (edit) {
      try {
        await openNewRoutineModal(ctx.state.assistants, { routineId: edit.dataset.editRoutine, onCreated: () => ctx.refreshRoute() });
      } catch (err) { ctx.showError(err); }
      return;
    }
    const hook = path.find((n) => n?.dataset?.webhookBot);
    if (hook) {
      try {
        const { openWebhookPanel } = await import("./views/routine-webhook.js");
        await openWebhookPanel({ botId: hook.dataset.webhookBot, path: hook.dataset.webhookPath, assistantName: hook.dataset.webhookName, api: ctx.api });
      } catch (err) { ctx.showError(err); }
      return;
    }
    const run = path.find((n) => n?.dataset?.runRoutine);
    if (run) {
      try {
        await ctx.api.routineRun(run.dataset.runRoutine);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const toggle = path.find((n) => n?.dataset?.toggleRoutine && !n.disabled);
    if (toggle) {
      const enabled = toggle.dataset.enabled !== "true";
      try {
        await ctx.api.routineToggle(toggle.dataset.toggleRoutine, enabled);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
    }
  });
}

function bindRoutineRun(view, ctx) {
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const id = view.dataset.routineRunId;
    const edit = path.find((n) => n?.dataset?.openRoutineEditor);
    if (edit) {
      try {
        await openNewRoutineModal(ctx.state.assistants, { routineId: edit.dataset.openRoutineEditor, onCreated: () => ctx.refreshRoute() });
      } catch (err) { ctx.showError(err); }
      return;
    }
    const toggle = path.find((n) => n?.dataset?.toggleRoutineRun);
    if (toggle) {
      try {
        await ctx.api.routineToggle(`file:${id}`, toggle.dataset.toggleRoutineRun === "on");
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    const cancel = path.find((n) => n?.dataset?.cancelRoutineRun);
    if (cancel) {
      try {
        await ctx.api.cancelRun(cancel.dataset.cancelRoutineRun);
        await ctx.refreshRoute();
      } catch (err) { ctx.showError(err); }
      return;
    }
    if (path.find((n) => n?.dataset && "reviewApproval" in n.dataset)) {
      window.location.hash = "#/approvals";
      return;
    }
    const stepRun = path.find((n) => n?.dataset?.openStepRun);
    if (stepRun) {
      window.location.hash = `#/runs/${encodeURIComponent(stepRun.dataset.openStepRun)}`;
    }
  });
}

export function bindMemory(main, ctx) {
  const view = main.querySelector(".memory-view");
  if (!view) return;
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const saveBtn = path.find((n) => n?.dataset?.memorySave);
    if (saveBtn) {
      const id = saveBtn.dataset.memorySave;
      const text = view.querySelector("[data-memory-input]")?.value || "";
      try {
        const updated = await ctx.api.memorySave(id, text);
        const holder = document.createElement("div");
        holder.innerHTML = renderMemory(updated, "Saved to disk.");
        const fresh = holder.firstElementChild;
        view.replaceWith(fresh);
        bindMemory(fresh.parentElement, ctx);
      } catch (err) { ctx.showError(err); }
      return;
    }
    const openBtn = path.find((n) => n?.dataset?.memoryOpen);
    if (openBtn) {
      try { await ctx.api.memoryOpen(openBtn.dataset.memoryOpen); } catch (err) { ctx.showError(err); }
    }
  });
}
