/* Async approval flow actions: open, confirm, decide, receipt and practice. */
(function (root) {
  "use strict";

  const A = root.HutchApi;
  const AM = root.HutchApprovalModels;
  const runtime = root.HutchRuntime;
  const state = runtime.state;
  let loadToken = 0;
  let taking = false;

  function render(force) { runtime.render(force); }

  function contextSnapshot() {
    return {
      screen: state.screen,
      tab: state.tab,
      subview: state.subview,
      jobRunId: state.job ? state.job.runId : null,
    };
  }

  function blankApproval(id, practice) {
    return {
      phase: "loading",
      id: id || null,
      data: null,
      result: null,
      busy: false,
      notice: "",
      refusal: null,
      retryable: false,
      practice: Boolean(practice),
      returnState: contextSnapshot(),
    };
  }

  function refusalFor(code, message) {
    return AM.refusalFrom({ code: code, message: message || "" });
  }

  async function loadApproval(id) {
    const token = ++loadToken;
    try {
      const data = await A.invoke("get_approval", { approvalId: id });
      if (token !== loadToken || !state.approval || state.approval.id !== id) return;
      if (AM.isPrivateApproval(data)) {
        state.approval.phase = "refusal";
        state.approval.refusal = refusalFor("private_approval_not_available");
        render(true);
        return;
      }
      if (AM.isComputer(data) && data.computer && data.computer.screenshot) {
        try {
          const shot = await A.invoke("get_approval_screenshot", { approvalId: id });
          if (token !== loadToken || !state.approval || state.approval.id !== id) return;
          if (shot && typeof shot.data_uri === "string" && shot.data_uri.startsWith("data:image/png;base64,")) {
            data.computer.screenshot.data_uri = shot.data_uri;
          }
        } catch (_) {
          /* The card stays honest: no picture when the phone cannot read one. */
        }
      }
      if (token !== loadToken || !state.approval || state.approval.id !== id) return;
      state.approval.data = data;
      state.approval.practice = AM.isPractice(data);
      if (data.state === "pending") {
        state.approval.phase = "sheet";
      } else if (data.state === "approved" || data.state === "denied") {
        state.approval.phase = "receipt";
        state.approval.result = data;
      } else {
        state.approval.phase = "refusal";
        state.approval.refusal = AM.refusalForState(data);
      }
      render(true);
    } catch (error) {
      if (token !== loadToken || !state.approval || state.approval.id !== id) return;
      const parsed = A.parseError(error);
      state.approval.phase = "refusal";
      state.approval.refusal = AM.refusalFrom(parsed);
      state.approval.retryable = parsed.code === "unreachable";
      render(true);
    }
  }

  async function openApproval(approvalId) {
    if (!approvalId || state.approval) return;
    const id = String(approvalId);
    state.approval = blankApproval(id, false);
    render(true);
    await loadApproval(id);
  }

  function applyDecision(approval, result) {
    approval.busy = false;
    approval.notice = "";
    approval.retryable = false;
    approval.result = result;
    approval.data = Object.assign({}, approval.data || {}, result || {});
    approval.phase = "receipt";
    render(true);
  }

  function handleDecisionError(approval, error) {
    const parsed = A.parseError(error);
    approval.busy = false;
    if (AM.isConfirmationStop(parsed.code)) {
      approval.phase = "sheet";
      approval.notice = AM.confirmationNotice(parsed);
      render(true);
      return;
    }
    approval.phase = "refusal";
    approval.refusal = AM.refusalFrom(parsed);
    approval.retryable = parsed.code === "unreachable";
    render(true);
  }

  async function sendDecision(decision) {
    const approval = state.approval;
    if (!approval || !approval.id) return;
    try {
      const result = await A.invoke("decide_in_app", {
        approvalId: approval.id,
        decision: decision,
        confirmMode: state.confirmMode,
      });
      if (!state.approval || state.approval.id !== approval.id) return;
      applyDecision(state.approval, result);
    } catch (error) {
      if (!state.approval || state.approval.id !== approval.id) return;
      handleDecisionError(state.approval, error);
    }
  }

  async function chooseOption(decision) {
    const approval = state.approval;
    if (!approval || approval.phase !== "sheet" || approval.busy) return;
    if (!AM.optionOffered(approval.data, decision)) {
      approval.notice = "That choice is not offered for this approval.";
      render(true);
      return;
    }
    approval.busy = true;
    approval.phase = "confirming";
    approval.notice = "";
    render(true);
    await sendDecision(decision);
  }

  async function ensurePracticeApproval(force) {
    const existing = state.practiceApproval;
    if (!force && existing && existing.state === "pending") return existing;
    if (state.practiceLoading) return existing;
    state.practiceLoading = true;
    state.practiceError = "";
    if (force) state.practiceApproval = null;
    render(true);
    try {
      const approval = await A.invoke("create_practice_approval", {});
      if (!approval || !approval.id || AM.isPrivateApproval(approval)) {
        throw new Error("invalid_request:a practice approval was not created");
      }
      state.practiceApproval = approval;
      return approval;
    } catch (error) {
      state.practiceError = AM.refusalFrom(A.parseError(error)).message;
      return null;
    } finally {
      state.practiceLoading = false;
      render(true);
    }
  }

  async function startPractice(decision) {
    if (state.approval) return;
    if (decision !== "approve_once" && decision !== "deny") return;
    state.approval = blankApproval(null, true);
    state.approval.busy = true;
    render(true);
    try {
      let approval = state.practiceApproval;
      if (!approval || approval.state !== "pending" || !AM.optionOffered(approval, decision)) {
        approval = await ensurePracticeApproval(true);
      }
      if (!state.approval) return;
      if (!approval) {
        throw new Error("invalid_request:a practice approval was not created");
      }
      state.approval.id = approval.id;
      state.approval.data = approval;
      state.approval.practice = true;
      if (!AM.optionOffered(approval, decision)) {
        state.approval.busy = false;
        state.approval.phase = "sheet";
        state.approval.notice = "That choice is not offered for this approval.";
        render(true);
        return;
      }
      state.approval.phase = "confirming";
      render(true);
      await sendDecision(decision);
    } catch (error) {
      if (!state.approval) return;
      const parsed = A.parseError(error);
      state.approval.busy = false;
      state.approval.phase = "refusal";
      state.approval.refusal = AM.refusalFrom(parsed);
      state.approval.retryable = parsed.code === "unreachable";
      render(true);
    }
  }

  async function retryApproval() {
    const approval = state.approval;
    if (!approval || approval.busy) return;
    if (!approval.id) {
      closeApproval();
      return;
    }
    approval.phase = "loading";
    approval.data = null;
    approval.refusal = null;
    approval.retryable = false;
    render(true);
    await loadApproval(approval.id);
  }

  function closeApproval() {
    const approval = state.approval;
    if (!approval || approval.busy) return;
    const decided = approval.phase === "receipt";
    const wasPractice = Boolean(approval.practice || AM.isPractice(approval.data));
    state.approval = null;
    render(true);
    if (wasPractice && state.screen === "paired") {
      ensurePracticeApproval(true);
      return;
    }
    if (decided && state.screen === "shell" && root.HutchActions &&
        typeof root.HutchActions.refreshAll === "function") {
      root.HutchActions.refreshAll(true);
    }
  }

  async function openApprovalRun() {
    const approval = state.approval;
    if (!approval || approval.busy) return;
    const data = approval.data || {};
    const runId = data.run_id;
    const practice = AM.isPractice(data);
    state.approval = null;
    if (practice || !runId || String(runId).startsWith("private-")) {
      render(true);
      return;
    }
    state.screen = "shell";
    const actions = root.HutchActions;
    if (actions && typeof actions.openJob === "function") {
      await actions.openJob(runId);
    } else {
      render(true);
    }
  }

  function selectConfirmMode(mode) {
    state.confirmMode = mode === "sending_payments" ? "sending_payments" : "every";
    render(true);
  }

  function finishConfirmSetup() {
    state.confirmMode = runtime.saveConfirmMode(state.confirmMode);
    const fromSettings = state.confirmSetupFrom === "settings";
    state.confirmSetupFrom = "";
    if (fromSettings && state.session.paired) {
      state.screen = "shell";
      state.tab = "computer";
      state.subview = "settings";
      render(true);
    } else {
      state.screen = "paired";
      render(true);
      ensurePracticeApproval(true);
      return;
    }
    if (state.screen === "shell" && root.HutchActions &&
        typeof root.HutchActions.refreshAll === "function") {
      root.HutchActions.refreshAll(true);
    }
  }

  function skipConfirmSetup() {
    finishConfirmSetup();
  }

  async function takePendingApproval() {
    if (taking || state.approval || !state.session || state.session.paired === false) return;
    taking = true;
    try {
      const result = await A.invoke("take_pending_approval", {});
      const id = result && result.approvalId ? String(result.approvalId) : "";
      if (id && !state.approval) await openApproval(id);
    } catch (_) {
      /* The notification bridge is absent in preview or on another platform. */
    } finally {
      taking = false;
    }
  }

  root.HutchApprovalActions = {
    openApproval,
    loadApproval,
    chooseOption,
    ensurePracticeApproval,
    startPractice,
    retryApproval,
    closeApproval,
    openApprovalRun,
    selectConfirmMode,
    saveConfirmMode: finishConfirmSetup,
    skipConfirmSetup,
    takePendingApproval,
  };
})(typeof window !== "undefined" ? window : globalThis);
