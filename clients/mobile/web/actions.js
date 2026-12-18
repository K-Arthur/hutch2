/* Async shell flows: sync, chat, run watch, pairing and unpairing. */
(function (root) {
  "use strict";

  const M = root.HutchModels;
  const A = root.HutchApi;
  const runtime = root.HutchRuntime;
  const state = runtime.state;
  let unlistenWatch = null;

  function render(force) { runtime.render(force); }
  function markOnline() { runtime.markOnline(); }
  function handleFailure(error, target) { return runtime.handleFailure(error, target); }

  function ensureBotSelection() {
    if (state.bots.some((bot) => bot.id === state.chatBotId)) return;
    const main = state.bots.find((bot) => bot.id === "default");
    state.chatBotId = main ? main.id : (state.bots[0] ? state.bots[0].id : "default");
  }

  function updateRunInList(runId, data) {
    const run = state.runs.find((item) => item.id === runId);
    if (!run) return;
    run.state = data.state || run.state;
    run.terminal = Boolean(data.terminal);
    run.pending_approval_id = data.pending_approval_id || null;
  }

  async function refreshJobFromRuns() {
    if (!state.job || !state.job.watch || state.job.watch.terminal) return;
    const run = state.runs.find((item) => item.id === state.job.runId);
    if (!run) return;
    state.job.watch = Object.assign({}, state.job.watch, {
      run: Object.assign({}, state.job.watch.run, run),
      cost: run.cost || state.job.watch.cost,
    });
  }

  async function loadChatDetails() {
    const botId = state.chatBotId || "default";
    const runs = M.runsForBot(state.runs, botId).slice(-12);
    const pending = runs.filter((run) => {
      const key = `${run.id}:${run.state}:${run.event_cursor}`;
      return state.detailKeys[run.id] !== key;
    });
    await Promise.all(pending.map(async (run) => {
      try {
        const detail = await A.invoke("get_run_detail", { runId: run.id });
        state.runDetails[run.id] = detail;
        state.detailKeys[run.id] = `${run.id}:${run.state}:${run.event_cursor}`;
      } catch (error) {
        handleFailure(error, "shell");
      }
    }));
  }

  async function refreshAll(forceRender) {
    if (state.screen !== "shell" || !state.session.paired || state.syncing) return;
    state.syncing = true;
    try {
      const results = await Promise.all([
        A.invoke("list_bots"),
        A.invoke("list_runs", { limit: 100 }),
        A.invoke("daemon_status"),
      ]);
      state.bots = Array.isArray(results[0]) ? results[0] : [];
      state.runs = Array.isArray(results[1]) ? results[1] : [];
      state.daemon = results[2] || null;
      ensureBotSelection();
      markOnline();
      await refreshJobFromRuns();
      if (state.tab === "chat" && !state.subview) await loadChatDetails();
      render(Boolean(forceRender));
    } catch (error) {
      handleFailure(error, state.subview === "job" ? "job" : "shell");
    } finally {
      state.syncing = false;
    }
  }

  async function loadJobDetail(runId, startIfActive) {
    try {
      const detail = await A.invoke("get_run_detail", { runId: runId });
      if (!state.job || state.job.runId !== runId) return;
      state.job.detail = detail;
      state.job.loading = false;
      state.job.offline = false;
      state.job.watch = M.watchFromDetail(detail);
      markOnline();
      render(true);
      if (startIfActive && !state.job.watch.terminal) {
        await startWatch(runId, state.job.watch.lastSeq);
      }
    } catch (error) {
      if (!state.job || state.job.runId !== runId) return;
      state.job.loading = false;
      const parsed = handleFailure(error, "job");
      if (parsed.code === "run_not_found") state.job.watch = null;
      render(true);
    }
  }

  async function openJob(runId) {
    if (state.subview === "job") await stopWatch();
    const returnTab = state.tab;
    state.jobReturn = {
      tab: state.tab,
      subview: state.subview && state.subview !== "job" ? state.subview : null,
    };
    state.subview = "job";
    state.job = { runId: runId, loading: true, detail: null, watch: null, offline: false, notice: "", returnTab: returnTab };
    render(true);
    await loadJobDetail(runId, true);
  }

  async function stopWatch() {
    if (unlistenWatch) {
      try { await unlistenWatch(); } catch (_) { /* listener already gone */ }
      unlistenWatch = null;
    }
    try { await A.invoke("unwatch_run"); } catch (_) { /* no watch active */ }
  }

  async function startWatch(runId, after) {
    await stopWatch();
    try {
      unlistenWatch = await A.listenRunWatch(handleWatchEvent);
      await A.invoke("watch_run", { runId: runId, after: after });
    } catch (error) {
      if (A.parseError(error).code === "unreachable") state.online = false;
      render();
    }
  }

  function handleWatchEvent(payload) {
    if (!state.job || !state.job.watch || !payload) return;
    if (payload.kind === "disconnected") {
      state.online = false;
      render();
      return;
    }
    if (payload.kind === "state") {
      const data = payload.data || {};
      if (data.run_id && data.run_id !== state.job.runId) return;
      state.job.watch = M.applyState(state.job.watch, data);
      markOnline();
      updateRunInList(state.job.runId, data);
      render();
      if (data.terminal) finishWatch(state.job.runId);
      return;
    }
    if (payload.kind === "record") {
      state.job.watch = M.applyRecord(state.job.watch, payload.data || {});
      markOnline();
      render();
    }
  }

  async function finishWatch(runId) {
    await stopWatch();
    if (state.job && state.job.runId === runId) await loadJobDetail(runId, false);
  }

  async function leaveJob() {
    await stopWatch();
    const back = state.jobReturn || { tab: state.tab, subview: null };
    state.tab = back.tab || state.tab;
    state.subview = back.subview || null;
    state.job = null;
    state.jobReturn = null;
    render(true);
    refreshAll();
  }

  function pairRefusalText(result) {
    const status = result && result.status;
    if (status === 409 || status === 410) {
      return "That pairing session expired or was already used. Show a new code on your computer.";
    }
    if (status === 400) return "The pairing payload or device name is not valid. Check it and try again.";
    if (status === 401 || status === 403) return "The channel token was not accepted. Check it and try again.";
    if (status >= 500) return "Your computer could not register this phone right now. Try again.";
    return "Pairing did not complete. Check the payload and token and try again.";
  }

  async function doPair() {
    if (state.pairingBusy) return;
    state.pairError = "";
    const pairingPayload = (state.pairPayload || "").trim();
    const deviceName = (state.pairName || "").trim();
    const channelToken = (state.pairToken || "").trim();
    if (!pairingPayload || !deviceName || !channelToken) {
      state.pairError = "Enter the pairing payload, device name and channel token.";
      render(true);
      return;
    }
    state.pairingBusy = true;
    render(true);
    try {
      const registration = await A.invoke("registration_state");
      if (!registration || !registration.registered) await A.invoke("register_push");
      const result = await A.invoke("pair_phone", {
        pairingPayload: pairingPayload,
        deviceName: deviceName,
        channelToken: channelToken,
      });
      if (!result || result.status !== 200) {
        state.pairError = pairRefusalText(result);
        return;
      }
      const shell = await A.invoke("shell_state");
      state.session = shell && shell.paired ? shell : { paired: true, paired_at: "" };
      state.pairToken = "";
      state.pairPayload = "";
      state.screen = "confirm";
      state.confirmSetupFrom = "onboard";
      state.tab = "feed";
      state.subview = null;
      state.online = true;
      markOnline();
    } catch (error) {
      const parsed = A.parseError(error);
      if (parsed.code === "unreachable") {
        state.pairError = "Your computer is unreachable. Check the loopback connection and try again.";
      } else if (parsed.code === "push_unavailable") {
        state.pairError = "Push registration did not complete. Pairing needs notifications enabled on this phone.";
      } else {
        state.pairError = parsed.message && parsed.code !== "unavailable"
          ? parsed.message : "Pairing did not complete. Check the payload and token on your computer.";
      }
    } finally {
      state.pairingBusy = false;
      render(true);
    }
  }

  async function doSend() {
    if (state.sendBusy) return;
    const text = (state.messageDraft || "").trim();
    if (!text) return;
    state.sendError = "";
    state.sendNotice = "";
    state.sendBusy = true;
    render(true);
    try {
      const result = await A.invoke("send_message", { botId: state.chatBotId || "default", prompt: text });
      state.messageDraft = "";
      if (result && result.queued) {
        state.online = false;
        state.sendNotice = "Saved on this phone. It will send when your computer is back.";
      } else {
        markOnline();
      }
      await refreshAll(true);
      await loadChatDetails();
      render(true);
    } catch (error) {
      handleFailure(error, "shell");
      state.sendError = A.humanError(error);
    } finally {
      state.sendBusy = false;
      render(true);
    }
  }

  async function doStopRun() {
    if (!state.job || !state.job.watch) return;
    const runId = state.job.runId;
    try {
      const run = await A.invoke("cancel_run", { runId: runId });
      const queued = Boolean(run && run.queued);
      if (state.job && state.job.runId === runId && state.job.watch && run) {
        state.job.watch = M.applyState(state.job.watch, {
          state: run.state || "cancelling",
          terminal: Boolean(run.terminal),
          pending_approval_id: run.pending_approval_id || null,
        });
        state.job.notice = queued
          ? "Stop saved on this phone. It will send when your computer is back." : "";
      }
      if (queued) state.online = false;
      else markOnline();
      render();
      refreshAll();
    } catch (error) {
      handleFailure(error, "job");
      if (state.job) state.job.watchError = A.humanError(error);
      render(true);
    }
  }

  async function doUnpair() {
    if (state.unpairBusy) return;
    state.unpairBusy = true;
    state.unpairError = "";
    render(true);
    try {
      await A.invoke("unpair_phone");
      state.session = { paired: false, paired_at: "" };
      state.screen = "welcome";
      state.confirmSetupFrom = "";
      state.approval = null;
      state.tab = "feed";
      state.subview = null;
      state.job = null;
      state.bots = [];
      state.runs = [];
      state.daemon = null;
      state.runDetails = {};
      state.detailKeys = {};
      state.online = true;
      render(true);
    } catch (error) {
      const parsed = handleFailure(error, "shell");
      if (parsed.code !== "unreachable") state.unpairError = A.humanError(error);
      render(true);
    } finally {
      state.unpairBusy = false;
      render(true);
    }
  }

  function selectTab(tab) {
    if (state.subview === "job") {
      state.job = null;
      state.jobReturn = null;
    }
    state.tab = tab;
    state.subview = null;
    state.sendError = "";
    state.sendNotice = "";
    render(true);
    refreshAll(true);
  }

  root.HutchActions = {
    refreshAll,
    loadChatDetails,
    openJob,
    leaveJob,
    doPair,
    doSend,
    doStopRun,
    doUnpair,
    selectTab,
  };
})(typeof window !== "undefined" ? window : globalThis);
