/* Pure view-model helpers for the mobile shell. No DOM or Tauri access. */
(function (root) {
  "use strict";

  const RESIDENT_COLORS = {
    orb: "#3DE8C5",
    capsule: "#35C3F0",
    bean: "#5B9BFF",
    drop: "#9B7CFF",
    pebble: "#C77DFF",
    shield: "#FF6FA5",
    triangle: "#FFA83C",
    hex: "#7BD85A",
  };

  const FACE_TO_RESIDENT = {
    hutch: "capsule",
    capsule: "capsule",
    mail: "bean",
    bean: "bean",
    research: "drop",
    drop: "drop",
    code: "hex",
    hex: "hex",
    money: "shield",
    shield: "shield",
    orb: "orb",
    pebble: "pebble",
    triangle: "triangle",
  };

  function residentForFace(face) {
    const key = String(face || "").trim().toLowerCase();
    return FACE_TO_RESIDENT[key] || "capsule";
  }

  function residentColor(face) {
    return RESIDENT_COLORS[residentForFace(face)] || RESIDENT_COLORS.capsule;
  }

  function truncate(text, max) {
    const clean = String(text || "").replace(/\s+/g, " ").trim();
    if (clean.length <= max) return clean;
    return clean.slice(0, Math.max(0, max - 1)).trimEnd() + "…";
  }

  function clockTime(iso) {
    if (!iso) return "";
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return "";
    const hours = String(date.getHours()).padStart(2, "0");
    const minutes = String(date.getMinutes()).padStart(2, "0");
    return `${hours}:${minutes}`;
  }

  function dateLabel(iso) {
    if (!iso) return "";
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return "";
    return date.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  }

  function formatUsd(amount) {
    const value = Number(amount);
    if (!Number.isFinite(value)) return "unknown";
    if (value === 0) return "$0.00";
    if (value < 0.01) return "$" + value.toFixed(4);
    return "$" + value.toFixed(2);
  }

  function costLabel(run) {
    const cost = (run && run.cost) || {};
    if (!cost.known || cost.amount_usd === null || cost.amount_usd === undefined) {
      return "Cost unknown";
    }
    return formatUsd(cost.amount_usd);
  }

  function elapsedLabel(run, nowMs) {
    if (!run) return "";
    const start = Date.parse(run.started_at || run.created_at || "");
    if (Number.isNaN(start)) return "";
    const end = run.ended_at ? Date.parse(run.ended_at) : (nowMs || Date.now());
    const seconds = Math.max(0, Math.round((end - start) / 1000));
    const mins = Math.floor(seconds / 60);
    const secs = String(seconds % 60).padStart(2, "0");
    return `${mins}:${secs}`;
  }

  function runStatus(state) {
    switch (state) {
      case "waiting_approval":
        return { key: "needs_you", label: "Needs you", tone: "warning", header: "Needs you" };
      case "queued":
      case "starting":
      case "running":
      case "cancelling":
        return { key: "running", label: "Working", tone: "success", header: "Working" };
      case "failed":
      case "interrupted":
        return { key: "failed", label: "Failed", tone: "error", header: "Failed" };
      case "cancelled":
        return { key: "finished", label: "Stopped", tone: "neutral", header: "Stopped" };
      default:
        return { key: "finished", label: "Done", tone: "neutral", header: "Done" };
    }
  }

  function isActiveRun(run) {
    return run && !run.terminal && runStatus(run.state).key !== "finished" &&
      runStatus(run.state).key !== "failed";
  }

  function botState(botId, runs) {
    const mine = (runs || []).filter((run) => run && run.bot_id === botId);
    if (mine.some((run) => run.state === "waiting_approval")) {
      return { key: "needs_you", label: "Needs you", tone: "warning" };
    }
    if (mine.some((run) => isActiveRun(run))) {
      return { key: "running", label: "Running", tone: "success" };
    }
    return { key: "ready", label: "Ready", tone: "neutral" };
  }

  function buildBotRows(bots, runs) {
    const ordered = (bots || []).slice().sort((a, b) => {
      const aId = String(a.id || "");
      const bId = String(b.id || "");
      if (aId === "default") return -1;
      if (bId === "default") return 1;
      return aId.localeCompare(bId);
    });
    return ordered.map((bot) => {
      const state = botState(bot.id, runs);
      return {
        id: bot.id || "default",
        name: bot.name || bot.id || "Hutch",
        face: bot.face || "capsule",
        description: bot.job_description || "",
        configured: bot.configured !== false,
        state: state.key,
        stateLabel: state.label,
        tone: state.tone,
      };
    });
  }

  function botName(bots, botId) {
    const found = (bots || []).find((bot) => bot.id === botId);
    return (found && found.name) || (botId === "default" ? "Hutch" : botId || "Hutch");
  }

  function botFace(bots, botId) {
    const found = (bots || []).find((bot) => bot.id === botId);
    return (found && found.face) || "capsule";
  }

  function runTitle(run) {
    const prompt = String((run && run.prompt) || "").trim();
    if (prompt) return truncate(prompt, 56);
    return "Run " + String((run && run.id) || "").slice(0, 8);
  }

  function runsForBot(runs, botId) {
    return (runs || [])
      .filter((run) => run && run.bot_id === botId)
      .slice()
      .sort((a, b) => {
        const aTime = String(a.created_at || "");
        const bTime = String(b.created_at || "");
        if (aTime === bTime) return String(a.id || "").localeCompare(String(b.id || ""));
        return aTime.localeCompare(bTime);
      });
  }

  function taskGroups(runs) {
    const groups = {
      needs_you: { key: "needs_you", title: "Needs you", items: [] },
      running: { key: "running", title: "Running", items: [] },
      failed: { key: "failed", title: "Failed", items: [] },
      finished: { key: "finished", title: "Finished", items: [] },
    };
    (runs || []).forEach((run) => {
      if (!run) return;
      const status = runStatus(run.state);
      groups[status.key].items.push(Object.assign({}, run, {
        statusKey: status.key,
        statusLabel: status.label,
        statusTone: status.tone,
      }));
    });
    return groups;
  }

  function detailEvents(detail) {
    if (!detail) return [];
    const events = Array.isArray(detail.events) ? detail.events : [];
    const unmapped = Array.isArray(detail.unmapped) ? detail.unmapped : [];
    return events.concat(unmapped).sort((a, b) => {
      const aSeq = Number(a.run_seq || a.seq || 0);
      const bSeq = Number(b.run_seq || b.seq || 0);
      return aSeq - bSeq;
    });
  }

  function contentFromEvents(events, run) {
    for (let index = (events || []).length - 1; index >= 0; index -= 1) {
      const event = events[index];
      if (event && event.type === "run.ended" && event.payload &&
          typeof event.payload.content === "string") {
        return event.payload.content;
      }
    }
    if (run && run.content && typeof run.content === "string") return run.content;
    return "";
  }

  function stepDuration(payload) {
    const start = Date.parse(payload && payload.started_at ? payload.started_at : "");
    const end = Date.parse(payload && payload.ended_at ? payload.ended_at : "");
    if (Number.isNaN(start) || Number.isNaN(end) || end < start) return "";
    const seconds = (end - start) / 1000;
    return seconds < 10 ? seconds.toFixed(1) + "s" : Math.round(seconds) + "s";
  }

  function humanizeTool(name) {
    const text = String(name || "tool").replace(/[._-]+/g, " ").trim();
    return text.charAt(0).toUpperCase() + text.slice(1);
  }

  function buildSteps(events, runState) {
    const steps = [];
    const byId = new Map();
    (events || []).forEach((event) => {
      if (!event || !event.payload) return;
      if (event.type === "tool.proposed") {
        const id = String(event.payload.tool_call_id || "step-" + steps.length);
        const status = runState === "waiting_approval" ? "waiting" : "running";
        const step = {
          id: id,
          label: humanizeTool(event.payload.tool_name),
          detail: status === "waiting" ? "waiting for your approval" : "running",
          status: status,
        };
        if (byId.has(id)) {
          Object.assign(byId.get(id), step);
        } else {
          steps.push(step);
          byId.set(id, step);
        }
      }
      if (event.type === "tool.executed") {
        const id = String(event.payload.tool_call_id || "");
        const step = byId.get(id);
        const executedStatus = event.payload.status === "failed" ||
          event.payload.status === "denied" ? "failed" : "done";
        const detail = stepDuration(event.payload) || String(event.payload.status || "done");
        if (step) {
          step.status = executedStatus;
          step.detail = detail;
        } else {
          const created = {
            id: id || "step-" + steps.length,
            label: humanizeTool(event.payload.tool_name),
            detail: detail,
            status: executedStatus,
          };
          steps.push(created);
          byId.set(created.id, created);
        }
      }
    });
    if (steps.some((step) => step.status === "waiting") === false &&
        runState === "waiting_approval") {
      steps.push({
        id: "approval-gate",
        label: "Waiting for your approval",
        detail: "Needs you",
        status: "waiting",
      });
    }
    return steps;
  }

  function watchFromDetail(detail) {
    const run = (detail && detail.run) || {};
    const events = detailEvents(detail);
    const status = runStatus(run.state);
    return {
      runId: run.id || "",
      run: run,
      state: run.state || "",
      terminal: Boolean(run.terminal),
      pendingApprovalId: run.pending_approval_id || null,
      status: status,
      prompt: run.prompt || "",
      content: contentFromEvents(events, run),
      events: events,
      steps: buildSteps(events, run.state),
      cost: run.cost || null,
      lastSeq: maxRunSeq(events),
    };
  }

  function maxRunSeq(events) {
    let max = 0;
    (events || []).forEach((event) => {
      const seq = Number(event && event.run_seq ? event.run_seq : 0);
      if (seq > max) max = seq;
    });
    return max;
  }

  function applyRecord(watch, record) {
    if (!watch || !record) return watch;
    const next = Object.assign({}, watch);
    next.events = (watch.events || []).concat([record]);
    const seq = Number(record.run_seq || 0);
    next.lastSeq = Math.max(Number(watch.lastSeq || 0), seq);
    if (record.type === "run.ended" && record.payload &&
        typeof record.payload.content === "string") {
      next.content = record.payload.content;
    }
    if (record.type === "budget.tick" && record.payload &&
        typeof record.payload.run_total_usd === "number") {
      next.cost = { known: true, basis: "hutch_computed",
        amount_usd: record.payload.run_total_usd };
    }
    next.steps = buildSteps(next.events, next.state);
    return next;
  }

  function applyState(watch, payload) {
    if (!watch || !payload) return watch;
    const state = payload.state || watch.state;
    const next = Object.assign({}, watch, {
      state: state,
      terminal: Boolean(payload.terminal),
      pendingApprovalId: payload.pending_approval_id || null,
      status: runStatus(state),
    });
    next.run = Object.assign({}, watch.run || {}, {
      state: state,
      terminal: Boolean(payload.terminal),
      pending_approval_id: payload.pending_approval_id || null,
    });
    next.steps = buildSteps(next.events, state);
    return next;
  }

  function modelLabel(run) {
    if (!run) return "Default routing";
    const model = String(run.model || "").trim();
    const provider = String(run.provider || "").trim();
    if (model && provider) return `${model} via ${provider}`;
    if (model) return model;
    return "Default routing";
  }

  root.HutchModels = {
    RESIDENT_COLORS,
    residentForFace,
    residentColor,
    truncate,
    clockTime,
    dateLabel,
    formatUsd,
    costLabel,
    elapsedLabel,
    runStatus,
    isActiveRun,
    botState,
    buildBotRows,
    botName,
    botFace,
    runTitle,
    runsForBot,
    taskGroups,
    detailEvents,
    contentFromEvents,
    buildSteps,
    watchFromDetail,
    maxRunSeq,
    applyRecord,
    applyState,
    modelLabel,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = root.HutchModels;
  }
})(typeof window !== "undefined" ? window : globalThis);
