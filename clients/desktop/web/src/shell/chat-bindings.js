import { openApprovalScopeDialog } from "./approvals-binding.js";
import { runView } from "./run-view.js";
import { readyMadeTask } from "./ready-made-tasks.js";
import { openPrivateChat } from "./new-chat-action.js";
import { setupAttachments } from "./attachment-view.js";
import { bindComposerInteractions } from "./chat-composer-bind.js";
import { createCardHook } from "./chat-card-hook.js";
import { createMailCardHook } from "./mail-card-hook.js";
import { bindComputerPanel } from "./computer-panel-bind.js";

const ENGINE_DOWN = new Set([
  "connecting",
  "disconnected",
  "error",
  "stopped",
  "crashed",
  "unreachable",
]);

function daemonDown(daemon) {
  if (daemon?.connection && daemon.connection !== "connected") return true;
  return ENGINE_DOWN.has(daemon?.state);
}

export function bindChat(main, ctx) {
  const composer = main.querySelector("hutch-composer");
  const chat = ctx.data.chat;
  let targetBot = chat.assistant;
  const attachments = setupAttachments({ main, composer, chat, api: ctx.api, showError: ctx.showError });
  const needsSetup =
    !ctx.state.info?.selftest_active && ctx.state.info?.onboarding?.connected !== true;

  let composerCtl = null;
  let sawActive = false;
  let lastRunRenderAt = 0;
  let pendingRunHtml = null;
  let runRenderTimer = 0;
  const commitRun = (html) => {
    const slot = main.querySelector("[data-run-slot]");
    if (slot && slot.innerHTML !== html) slot.innerHTML = html;
    lastRunRenderAt = Date.now();
    pendingRunHtml = null;
  };
  const isMain = chat.summary.kind === "main";
  const draftKey = chat.summary.id;
  const drafts = (ctx.state.composerDrafts ||= {});
  const sendPrompt = async (rawText) => {
    if (needsSetup) {
      ctx.showError(new Error("Hutch isn't ready yet. Choose an AI service in setup first."));
      return;
    }
    try {
      const pasteNote = composerCtl?.pasteContext() || "";
      const withFiles = attachments.promptWith(rawText);
      const prompt = pasteNote ? `${pasteNote}\n\n${withFiles}` : withFiles;
      const ui = ctx.state.composerUi || {};
      const run = await ctx.api.createRun(
        targetBot.id,
        prompt,
        ui.modelOverride || null,
        ui.providerOverride || null,
        isMain ? null : chat.summary.id,
        isMain ? null : chat.summary.title,
        ui.persistent === true ? true : ui.persistent === false ? false : null,
      );
      attachments.clear();
      composerCtl?.clearPastes();
      delete drafts[draftKey];
      ctx.state.chats = await ctx.api.listChats();
      ctx.refreshSidebar();
      main.querySelector("[data-ready-tasks]")?.remove();
      await runView.begin(run, prompt);
    } catch (error) {
      if (rawText) {
        drafts[draftKey] = rawText;
        composer?.setValue?.(rawText);
      }
      ctx.showError(error);
    }
  };

  const cards = createCardHook(main, ctx, { chat, runView });
  const mailCards = createMailCardHook(main, ctx, { chat, runView });
  const computerPanel = bindComputerPanel(main, ctx, {
    agentId: ctx.data?.computer?.agentId || chat.summary.assistant_id || targetBot?.id,
    agentName: ctx.data?.computer?.agentName || chat.assistant?.name || targetBot?.name || "Agent",
    session: ctx.data?.computer?.session || null,
  });
  runView.bind({
    api: ctx.api,
    chat,
    assistant: targetBot,
    onUpdate: (html, active) => {
      const screenReader = document.documentElement?.dataset?.screenReader === "on";
      if (screenReader && active) {
        const wait = Math.max(0, 800 - (Date.now() - lastRunRenderAt));
        pendingRunHtml = html;
        if (wait === 0) commitRun(html);
        else if (!runRenderTimer) {
          runRenderTimer = window.setTimeout(() => {
            runRenderTimer = 0;
            if (pendingRunHtml !== null) commitRun(pendingRunHtml);
          }, wait);
        }
      } else {
        if (runRenderTimer) {
          window.clearTimeout(runRenderTimer);
          runRenderTimer = 0;
        }
        commitRun(html);
      }
      if (composer) {
        const down = daemonDown(ctx.data.daemon);
        if (down || needsSetup) composer.setAttribute("disabled", "");
        else composer.removeAttribute("disabled");
        if (active) composer.setAttribute("running", "");
        else composer.removeAttribute("running");
      }
      if (active) sawActive = true;
      cards.notify();
      mailCards.notify();
      computerPanel.sync(runView.records);
      if (!active && composerCtl?.getQueued()) {
        const next = composerCtl.getQueued();
        composerCtl.clearQueued();
        sendPrompt(next);
        return;
      }
      if (!active && sawActive && !isMain) {
        sawActive = false;
        runView.reset();
        ctx.refreshRoute();
      }
    },
  });

  if (needsSetup && composer) {
    composer.setAttribute("disabled", "");
    composer.setAttribute("placeholder", "Finish getting Hutch ready to start");
  }

  composerCtl = bindComposerInteractions({
    main,
    composer,
    ctx,
    isPrivate: false,
    getTargetBot: () => targetBot,
    setTargetBot: (bot) => {
      targetBot = bot;
      composer?.setAttribute("assistant", bot.name);
      composer?.setAttribute("resident", bot.resident || "capsule");
    },
    onSend: sendPrompt,
    onStop: () => runView.cancel(),
    onOpenModel: (fn) => {
      ctx.state.openModelPicker = fn;
    },
  });

  composer?.addEventListener("hutch-composer-input", (event) => {
    const value = String(event.detail?.value || "");
    if (value) drafts[draftKey] = value;
    else delete drafts[draftKey];
  });

  if (composer && drafts[draftKey]) composer.setValue?.(drafts[draftKey]);

  composer?.addEventListener("hutch-composer-send", (event) => {
    sendPrompt(event.detail.text);
  });

  let deciding = false;
  const handleDecision = async (approvalId, decision, standingRule = null) => {
    if (!approvalId || !decision || deciding) return;
    deciding = true;
    try {
      const result = await ctx.api.decideApprovalResult(
        approvalId,
        decision,
        false,
        standingRule,
      );
      const notices = (ctx.state.approvalNotices ||= {});
      if (result?.ok) delete notices[approvalId];
      else {
        const error = result?.error || {};
        notices[approvalId] = {
          code: error.code || "refused",
          message: error.message || "The decision was refused.",
        };
      }
      await ctx.refreshAll();
    } catch (error) {
      ctx.showError(error);
    } finally {
      deciding = false;
    }
  };

  main.addEventListener("hutch-approval", (event) => {
    const { approvalId, decision } = event.detail || {};
    if (decision === "approve_class") {
      const card = (ctx.data?.approvals?.cards || []).find((item) => item.id === approvalId);
      if (!card) {
        ctx.showError("Open Approvals to review this request before allowing a future permission.");
        return;
      }
      openApprovalScopeDialog(card, null, (choice, rule) =>
        handleDecision(approvalId, choice, rule),
      );
      return;
    }
    handleDecision(approvalId, decision);
  });

  const startReadyMade = (taskId) => {
    const task = readyMadeTask(taskId);
    if (!task) return;
    if (task.start === "private") return openPrivateChat(ctx.state, ctx.refreshSidebar, ctx.navigate);
    if (task.start === "draft") {
      composer?.setValue?.(task.prompt);
      composer?.focus?.();
      return;
    }
    return sendPrompt(task.prompt);
  };
  const pending = isMain ? ctx.state.pendingStart : null;
  if (pending) {
    delete ctx.state.pendingStart;
    startReadyMade(pending.taskId);
  }

  main.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const ready = path.find((item) => item?.dataset?.readyTask);
    if (ready) return startReadyMade(ready.dataset.readyTask);
    const stop = path.find((item) => item?.dataset?.action === "stop-run");
    if (stop) return runView.cancel();
    const retry = path.find((item) => item?.dataset?.action === "retry-run");
    if (retry) return sendPrompt(retry.dataset.prompt || "");
    if (path.some((item) => item?.dataset?.computerControl)) return;
    const prop = path.find((item) => item?.dataset?.proposalDecide);
    if (prop) return handleDecision(prop.dataset.approvalId, prop.dataset.proposalDecide);
    const diffAct = path.find((item) => item?.dataset?.diffAction);
    if (diffAct) {
      try {
        await ctx.api.codingDiffAction(diffAct.dataset.runId, diffAct.dataset.diffAction);
        await ctx.refreshRoute();
      } catch (error) {
        ctx.showError(error);
      }
      return;
    }
    const copyDiff = path.find((item) => item?.dataset?.copyDiff);
    if (copyDiff) {
      const body = main.querySelector(`[data-code-diff="${copyDiff.dataset.copyDiff}"] .code-diff-body`)?.textContent || "";
      navigator.clipboard?.writeText(body).catch(() => {});
    }
  });
  return () => computerPanel.dispose();
}
