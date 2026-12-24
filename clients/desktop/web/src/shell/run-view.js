import { escapeHtml, toJson } from "./util.js";
import { buildTimeline, costLabel, short, stateOf } from "./run-timeline.js";
import { announcer } from "./announcer.js";
import {
  announceApprovalRecord,
  announceRunStart,
  announceRunTerminal,
  announceRunTool,
  seedRunCues,
} from "./run-cues.js";

class RunView {
  constructor() {
    this.reset();
    this.api = null;
    this.chat = null;
    this.assistant = null;
    this.onUpdate = null;
  }

  reset() {
    this.run = null;
    this.prompt = "";
    this.records = [];
    this.toolCalls = [];
    this.lastSeq = 0;
    this.applied = [];
    this.error = "";
    this.waiting = null;
    this.cancelling = false;
    this.sawEnded = false;
    this.refreshing = false;
    this.queued = false;
    this.unsubscribed = false;
    this.chatId = null;
    this.seenCues = new Set();
  }

  bind({ api, chat, assistant, onUpdate }) {
    this.api = api;
    this.chat = chat;
    this.assistant = assistant;
    this.onUpdate = onUpdate;
    this.renderNow();
  }

  async begin(run, prompt) {
    await this.api.unsubscribeRun().catch(() => {});
    this.reset();
    this.run = run;
    this.prompt = run.prompt || prompt;
    this.chatId = this.chat?.summary?.id;
    announceRunStart(this, run);
    this.renderNow();
    try {
      await this.api.subscribeRun(run.id, 0);
    } catch (error) {
      this.onError(error);
    }
  }

  async show(runId) {
    try {
      const detail = await this.api.runDetail(runId);
      this.reset();
      this.chatId = this.chat?.summary?.id;
      this.applyDetail(detail);
      this.renderNow();
      return this.snapshot();
    } catch (error) {
      this.onError(error);
      throw error;
    }
  }

  onRecord(record) {
    if (!this.run || record?.run_id !== this.run.id) return;
    const seq = Number(record.run_seq || 0);
    if (seq <= 0 || seq <= this.lastSeq) return;
    if (seq !== this.lastSeq + 1) {
      this.refresh();
      return;
    }
    this.error = "";
    this.records.push(record);
    this.lastSeq = seq;
    this.applied.push({
      run_seq: seq,
      store_seq: Number(record.store_seq || 0),
      kind: record.type || "unmapped",
    });
    if (record.type === "tool.proposed" || record.type === "tool.executed" || record.type === "receipt.stored") {
      announceRunTool(this, record);
    }
    if (record.type === "approval.requested") {
      announceApprovalRecord(record);
      this.noteApproval(record);
      this.refresh();
    }
    if (record.type === "run.ended") {
      this.sawEnded = true;
      this.cancelling = false;
      const stop = record.payload?.stop_reason;
      const state =
        stop === "cancelled" ? "cancelled" : stop === "end_turn" ? "completed" : "failed";
      this.run = {
        ...this.run,
        state,
        terminal: true,
        stop_reason: stop || this.run?.stop_reason,
        ended_at: record.payload?.ended_at || this.run?.ended_at,
      };
      announceRunTerminal(this, record);
      this.finish();
      this.refresh();
    }
    this.renderNow();
  }

  onState(state) {
    if (!this.run || state?.run_id !== this.run.id) return;
    if (state.state === "waiting_approval" || state.terminal) {
      this.refresh();
      return;
    }
    this.run.state = state.state || this.run.state;
    this.renderNow();
  }

  onError(error) {
    this.error = error?.message || String(error);
    announcer.assertive(`Run error: ${this.error}`, { key: `run:${this.run?.id || "none"}:error` });
    this.renderNow();
  }

  async cancel() {
    if (!this.run || this.isTerminal()) return;
    this.cancelling = true;
    const stopKey = `run:${this.run.id}:stopping`;
    this.seenCues.add(stopKey);
    announcer.polite("Stopping…", { key: stopKey, immediate: true });
    this.renderNow();
    try {
      await this.api.cancelRun(this.run.id);
    } catch (error) {
      this.cancelling = false;
      const message = error?.message || String(error);
      this.error = message;
      announcer.assertive(`Could not stop: ${message}`);
      this.renderNow();
    }
  }

  async refresh() {
    if (!this.run) return;
    if (this.refreshing) {
      this.queued = true;
      return;
    }
    this.refreshing = true;
    try {
      const detail = await this.api.runDetail(this.run.id);
      this.applyDetail(detail);
    } catch (error) {
      this.onError(error);
    }
    this.refreshing = false;
    if (this.queued) {
      this.queued = false;
      this.refresh();
    }
  }

  applyDetail(detail) {
    this.run = detail.run;
    this.records = [...(detail.events || []), ...(detail.unmapped || [])].sort(
      (left, right) => Number(left.run_seq || 0) - Number(right.run_seq || 0),
    );
    this.toolCalls = detail.tool_calls || [];
    this.lastSeq = this.records.reduce(
      (max, record) => Math.max(max, Number(record.run_seq || 0)),
      0,
    );
    this.applied = this.records.map((record) => ({
      run_seq: Number(record.run_seq || 0),
      store_seq: Number(record.store_seq || 0),
      kind: record.type || "unmapped",
    }));
    this.waiting = null;
    const pending = this.records.find(
      (record) =>
        record.type === "approval.requested" &&
        record.payload?.approval_id === detail.run?.pending_approval_id,
    );
    if (pending) this.noteApproval(pending);
    this.error = "";
    seedRunCues(this);
    this.finish();
    this.renderNow();
  }

  finish() {
    if (this.run?.terminal || this.sawEnded) {
      this.cancelling = false;
      if (!this.unsubscribed) {
        this.unsubscribed = true;
        this.api.unsubscribeRun().catch(() => {});
      }
    }
  }

  noteApproval(record) {
    const payload = record.payload || {};
    const action = payload.action || {};
    const target = payload.target || {};
    this.waiting = {
      id: payload.approval_id,
      tool: action.tool || "an action",
      target: target.value || "",
      command: payload.command || "",
      summary: payload.summary || "",
    };
  }

  isTerminal() {
    return Boolean(this.run?.terminal || this.sawEnded);
  }

  isActive() {
    return Boolean(this.run && !this.isTerminal());
  }

  status() {
    return stateOf(this.run, this.cancelling);
  }

  htmlFor(chatId) {
    if (!this.run || this.chatId !== chatId) return "";
    return this.render();
  }

  renderNow() {
    if (this.onUpdate) this.onUpdate(this.render(), this.isActive());
  }

  persistentInfo() {
    const started = this.records.find((record) => record.type === "run.started")?.payload || {};
    const ended = this.records.find((record) => record.type === "run.ended")?.payload || {};
    const steps = this.records.filter((record) => record.type === "persistent.step");
    const checks = this.records.filter((record) => record.type === "verification.check");
    const lastCheck = checks[checks.length - 1]?.payload || null;
    const verification = ended.verification || this.run?.verification || null;
    const isPersistent =
      started.execution_mode === "persistent" ||
      this.run?.execution_mode === "persistent" ||
      this.run?.persistent_state != null;
    let statusText = "";
    if (isPersistent) {
      if (!this.isTerminal()) {
        const stepWord = `Step ${steps.length}`;
        statusText = lastCheck
          ? `${stepWord} · ${lastCheck.passed ? "verification passed" : "verification failed"}`
          : `${stepWord} · waiting for verification`;
      } else if (verification) {
        statusText = verification.verified ? "Verified" : "Finished, not verified";
      } else if (this.status().state === "stopped") {
        statusText = "Stopped by you";
      }
    }
    return { isPersistent, statusText, verification, steps: steps.length, check: lastCheck };
  }

  render() {
    if (!this.run) return "";
    const status = this.status();
    const persistent = this.persistentInfo();
    const waiting =
      status.state === "waiting"
        ? this.waiting || { tool: "an action", summary: "the approvals inbox" }
        : null;
    const model = [this.run.model, this.run.provider].filter(Boolean).join(" · ") || "Model unknown";
    const items = this.timeline();
    const cost = costLabel(this.run.cost);
    const costClass = this.run.cost?.known === true ? "" : " unknown";
    return `<section class="run-view" aria-label="Run activity" data-run-id="${escapeHtml(this.run.id)}" data-run-state="${status.state}" data-execution-mode="${
      persistent.isPersistent ? "persistent" : "standard"
    }">
      <div class="run-head">
        <hutch-badge state="${status.badge}" label="${escapeHtml(status.label)}"></hutch-badge>
        ${persistent.isPersistent ? `<span class="run-mode" data-run-mode="persistent">Persistent</span>` : ""}
        <span class="run-model">${escapeHtml(model)}</span>
        <span class="run-cost${costClass}" data-run-cost>${escapeHtml(cost)}</span>
        <span class="run-spacer"></span>
        ${
          this.isActive()
            ? `<button class="row-action" type="button" data-action="stop-run" aria-label="Stop this run">Stop run</button>`
            : `<a class="row-action" href="#/runs/${encodeURIComponent(this.run.id)}" data-run-receipts>Receipts</a>`
        }
      </div>
      ${
        persistent.isPersistent
          ? `<p class="run-persistent" data-persistent-status data-persistent-step="${persistent.steps}">${escapeHtml(
              persistent.statusText,
            )}</p>`
          : ""
      }
      ${this.error ? `<p class="run-error" role="status">${escapeHtml(this.error)}</p>` : ""}
      ${waiting ? `<p class="run-waiting" data-run-waiting>Waiting on you: ${escapeHtml(
        waiting.tool,
      )} ${escapeHtml(waiting.command || waiting.target || waiting.summary || "")}. Deciding arrives with the approvals inbox.</p>` : ""}
      <ol class="run-thread" aria-label="Run steps" data-run-thread>${items
        .map((item) => `<li class="run-step">${this.item(item)}</li>`)
        .join("")}</ol>
      ${this.isTerminal() ? `<p class="run-end" data-run-end>${escapeHtml(this.endLine())}</p>` : ""}
    </section>`;
  }

  endLine() {
    const status = this.status();
    const persistent = this.persistentInfo();
    if (status.state === "stopped") return "Stopped by you. The engine keeps the partial reply above.";
    if (status.state === "interrupted") return "The engine stopped unexpectedly. This run was interrupted and does not resume.";
    if (status.state === "failed") {
      return persistent.isPersistent && persistent.verification && !persistent.verification.verified
        ? "The run failed. Verification did not pass."
        : "The run failed.";
    }
    if (persistent.isPersistent) {
      if (persistent.verification?.verified === true) return "Finished and verified.";
      if (persistent.verification?.verified === false) return "Finished, not verified.";
    }
    return "Finished.";
  }

  item(item) {
    if (item.kind === "user") {
      return `<hutch-bubble kind="user"><span class="bubble-text">${escapeHtml(item.text)}</span></hutch-bubble>`;
    }
    if (item.kind === "assistant") {
      const streaming = item.streaming ? ' data-streaming="true"' : ' data-streaming="false"';
      return `<hutch-bubble kind="assistant" author="${escapeHtml(this.authorName())}" resident="${escapeHtml(
        this.assistant?.resident || "capsule",
      )}" state="${this.isActive() ? "working" : "idle"}"><span class="bubble-text${
        item.streaming ? " streaming" : ""
      }"${streaming}>${escapeHtml(item.text)}</span></hutch-bubble>`;
    }
    if (item.kind === "tool") {
      return `<hutch-tool-card data-tool-call-id="${escapeHtml(item.id)}" data-tool-name="${escapeHtml(
        item.name,
      )}" tool="${escapeHtml(item.name)}" status="${escapeHtml(item.status)}" command="${escapeHtml(
        short(item.command),
      )}" args="${escapeHtml(short(toJson(item.args)))}" output="${escapeHtml(
        short(item.output),
      )}" approval="${escapeHtml(item.approval)}"${
        String(item.output || "").length > 4000 ? " output-truncated" : ""
      }></hutch-tool-card>`;
    }
    return `<hutch-bubble kind="record" data-system-event="${escapeHtml(item.event || "system")}"><span class="bubble-text">${escapeHtml(
      item.text,
    )}</span></hutch-bubble>`;
  }

  timeline() {
    return buildTimeline({
      prompt: this.run?.prompt || this.prompt || "",
      records: this.records,
      toolCalls: this.toolCalls,
      terminal: this.isTerminal(),
      waiting: this.status().state === "waiting",
    });
  }

  authorName() {
    return this.assistant?.name || "Hutch";
  }

  snapshot() {
    const status = this.status();
    const items = this.timeline();
    return {
      run_id: this.run?.id || null,
      state: status.state,
      terminal: this.isTerminal(),
      applied: this.applied,
      tools: items
        .filter((item) => item.kind === "tool")
        .map((item) => ({ id: item.id, name: item.name, status: item.status })),
      systems: items.filter((item) => item.kind === "system").map((item) => item.event),
      text: items
        .filter((item) => item.kind === "assistant")
        .map((item) => item.text)
        .join(""),
      waiting: this.waiting,
      cancelling: this.cancelling,
    };
  }
}

export const runView = new RunView();
