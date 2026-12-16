import { runView } from "./run-view.js";
import { setupAttachments } from "./attachment-view.js";
import { bindComposerInteractions } from "./chat-composer-bind.js";

const ENGINE_DOWN = new Set(["stopped", "crashed", "unreachable"]);

export function bindChat(main, ctx) {
  const composer = main.querySelector("hutch-composer");
  const chat = ctx.data.chat;
  let targetBot = chat.assistant;
  const attachments = setupAttachments({ main, composer, chat, api: ctx.api, showError: ctx.showError });
  const needsSetup =
    !ctx.state.info?.selftest_active && ctx.state.info?.onboarding?.connected !== true;

  let composerCtl = null;
  const sendPrompt = async (rawText) => {
    if (needsSetup) {
      ctx.showError(new Error("Setup is not finished. Connect a provider or choose a local model first."));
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
      );
      attachments.clear();
      composerCtl?.clearPastes();
      await runView.begin(run, prompt);
    } catch (error) {
      ctx.showError(error);
    }
  };

  runView.bind({
    api: ctx.api,
    chat,
    assistant: targetBot,
    onUpdate: (html, active) => {
      const slot = main.querySelector("[data-run-slot]");
      if (slot) slot.innerHTML = html;
      if (composer) {
        const down = ENGINE_DOWN.has(ctx.data.daemon.state);
        if (down || needsSetup) composer.setAttribute("disabled", "");
        else composer.removeAttribute("disabled");
        if (active) composer.setAttribute("running", "");
        else composer.removeAttribute("running");
      }
      if (!active && composerCtl?.getQueued()) {
        const next = composerCtl.getQueued();
        composerCtl.clearQueued();
        sendPrompt(next);
      }
    },
  });

  if (needsSetup && composer) {
    composer.setAttribute("disabled", "");
    composer.setAttribute("placeholder", "Finish setup to connect a provider");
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

  composer?.addEventListener("hutch-composer-send", (event) => {
    sendPrompt(event.detail.text);
  });

  let deciding = false;
  const handleDecision = async (approvalId, decision) => {
    if (!approvalId || !decision || deciding) return;
    deciding = true;
    try {
      const result = await ctx.api.decideApprovalResult(approvalId, decision, false);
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
    handleDecision(approvalId, decision);
  });

  main.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const stop = path.find((item) => item?.dataset?.action === "stop-run");
    if (stop) return runView.cancel();
    const retry = path.find((item) => item?.dataset?.action === "retry-run");
    if (retry) return sendPrompt(retry.dataset.prompt || "");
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
}

export function bindPrivateChat(main, ctx) {
  const composer = main.querySelector("hutch-composer");
  const session = ctx.state.privateSession;
  if (!session) return;
  let targetBot = ctx.state.assistants.find((a) => a.id === session.assistantId) || { id: "default", name: "Hutch", resident: "capsule" };

  const sendPrivate = async (text) => {
    session.messages.push({ kind: "user", text, time: "Now" });
    session.running = true;
    await ctx.refreshRoute();
    try {
      const run = await ctx.api.createPrivateRun(
        targetBot.id,
        text,
        session.modelOverride || null,
        session.providerOverride || null,
      );
      session.activeRunId = run.id;
      await runView.begin(run, text);
    } catch (error) {
      session.running = false;
      ctx.showError(error);
      await ctx.refreshRoute();
    }
  };

  runView.bind({
    api: ctx.api,
    chat: { summary: { id: "private" } },
    assistant: targetBot,
    onUpdate: (html, active) => {
      const slot = main.querySelector("[data-run-slot]");
      if (slot) slot.innerHTML = html;
      session.running = active;
      if (composer) {
        if (active) composer.setAttribute("running", "");
        else composer.removeAttribute("running");
      }
    },
  });

  bindComposerInteractions({
    main,
    composer,
    ctx,
    isPrivate: true,
    getTargetBot: () => targetBot,
    setTargetBot: (bot) => {
      targetBot = bot;
      session.assistantId = bot.id;
      composer?.setAttribute("assistant", bot.name);
    },
    onSend: sendPrivate,
    onStop: () => runView.cancel(),
    onOpenModel: (fn) => {
      ctx.state.openModelPicker = fn;
    },
  });

  composer?.addEventListener("hutch-composer-send", (event) => {
    sendPrivate(event.detail.text);
  });
}
