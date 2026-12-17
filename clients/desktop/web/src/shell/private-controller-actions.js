import { api } from "./state.js";
import { navigate } from "./router.js";
import { mergeCards, refusalNotice, settledCard } from "./private-approval-flow.js";
import { problemText } from "./private-view.js";

const POLL_DELAY = 250;

export class SessionActions {
  async send(rawText, restore) {
    const prompt = String(rawText || "").trim();
    if (!prompt) return;
    if (!this.canSend()) {
      this.runError = this.blockReason();
      this.onChange();
      restore(prompt);
      return;
    }
    const preview = this.preview;
    const previous = {
      run: this.run,
      prompt: this.prompt,
      records: this.records,
      lastSeq: this.lastSeq,
      cards: this.cards,
    };
    this.sending = true;
    this.runError = "";
    this.streamNotice = "";
    this.prompt = prompt;
    this.run = null;
    this.records = [];
    this.lastSeq = 0;
    this.cards = [];
    this.settledCards = {};
    this.notices = {};
    this.onChange();
    try {
      const result = await api.privateCreateRun("hutch", prompt, preview.provider, preview.model);
      if (this.destroyed) return;
      this.sending = false;
      if (!result?.ok) {
        this.sendFailed(result?.error, prompt, previous, restore);
        return;
      }
      this.run = result.run;
      this.prompt = result.run?.prompt || prompt;
      this.lastSeq = 0;
      this.lastPollKey = "";
      this.onChange();
      api.subscribeRun(this.run.id, 0).catch((error) => {
        if (this.destroyed) return;
        this.streamNotice = `The live private stream could not start: ${error?.message || error}. Memory-only content cannot be restored from storage.`;
        this.onChange();
      });
      this.schedulePoll(0);
    } catch (error) {
      if (this.destroyed) return;
      this.sending = false;
      this.sendFailed({ code: "private_send_failed", message: error?.message || String(error) }, prompt, previous, restore);
    }
  }

  sendFailed(error, prompt, previous, restore) {
    const failure = error || { code: "private_send_failed", message: "The daemon refused the private run." };
    this.run = previous.run;
    this.prompt = previous.prompt;
    this.records = previous.records;
    this.lastSeq = previous.lastSeq;
    this.cards = previous.cards;
    this.runError = `Private send blocked: ${problemText(failure)}. Nothing was sent and no saved run was started.`;
    if (failure.code === "private_model_required") {
      this.preview = null;
      this.previewState = "error";
      this.previewError = failure;
      this.warningShownKey = "";
    }
    this.lastProblemCode = failure.code || "";
    this.onChange();
    restore(prompt);
  }

  onRecord(record) {
    if (!this.run || record?.run_id !== this.run.id) return;
    const seq = Number(record.run_seq || 0);
    if (seq <= 0 || seq <= this.lastSeq) return;
    this.records.push(record);
    this.records.sort((left, right) => Number(left.run_seq || 0) - Number(right.run_seq || 0));
    this.lastSeq = Math.max(this.lastSeq, seq);
    this.streamNotice = "";
    this.onChange();
  }

  onState(state) {
    if (!this.run || state?.run_id !== this.run.id) return;
    this.run = {
      ...this.run,
      state: state.state || this.run.state,
      terminal: typeof state.terminal === "boolean" ? state.terminal : this.run.terminal,
      pending_approval_id:
        state.pending_approval_id !== undefined ? state.pending_approval_id : this.run.pending_approval_id,
    };
    if (this.run.terminal) this.finishRun();
    else this.onChange();
  }

  onRunError(error) {
    if (!this.run || this.run.terminal) return;
    this.streamNotice = error?.retrying
      ? "The live private stream dropped; reconnecting. Private content is memory-only and nothing is restored from storage."
      : `The live private stream reported: ${error?.message || error}. Nothing is restored from storage.`;
    this.onChange();
  }

  onDaemon(view) {
    this.daemon = view;
    this.onChange();
  }

  schedulePoll(delay = POLL_DELAY) {
    this.stopPoll();
    if (this.destroyed || !this.run || this.run.terminal) return;
    this.pollTimer = window.setTimeout(() => this.poll(), delay);
  }

  stopPoll() {
    if (this.pollTimer) {
      window.clearTimeout(this.pollTimer);
      this.pollTimer = 0;
    }
  }

  async poll() {
    this.pollTimer = 0;
    if (this.destroyed || !this.run || this.run.terminal) return;
    const runId = this.run.id;
    let result = null;
    try {
      result = await api.privateApprovals(runId);
    } catch (error) {
      result = { available: false, cards: [], run: null, reason: error?.message || String(error) };
    }
    if (this.destroyed || !this.run || this.run.id !== runId) return;
    this.applyPollResult(result);
    if (this.run && !this.run.terminal) this.schedulePoll();
  }

  applyPollResult(result) {
    if (result?.available) {
      this.approvalError = "";
      this.cards = mergeCards(result.cards || [], this.settledCards);
      if (result.run) {
        this.run = { ...this.run, ...result.run, prompt: this.run.prompt || result.run.prompt || "" };
      }
      if (this.run?.terminal) {
        this.finishRun();
        return;
      }
    } else if (result?.reason) {
      this.approvalError = result.reason;
    }
    const key = JSON.stringify({
      state: this.run?.state,
      terminal: this.run?.terminal,
      cost: this.run?.cost,
      pending: this.run?.pending_approval_id,
      cards: this.cards,
      approvalError: this.approvalError,
    });
    if (key !== this.lastPollKey) {
      this.lastPollKey = key;
      this.onChange();
    }
  }

  finishRun() {
    if (!this.run) return;
    this.run = { ...this.run, terminal: true };
    this.stopPoll();
    this.sending = false;
    api.unsubscribeRun().catch(() => {});
    this.onChange();
  }

  stopRun() {
    const active = this.activeRun();
    if (!active) return;
    api.cancelRun(active.id).catch((error) => {
      if (this.destroyed) return;
      this.runError = `Stop request failed: ${error?.message || error}`;
      this.onChange();
    });
  }

  async decideApproval(detail) {
    const { approvalId, decision } = detail || {};
    if (!approvalId || !decision || this.deciding) return;
    this.deciding = true;
    this.onChange();
    let result = null;
    try {
      result = await api.decideApprovalResult(approvalId, decision, false);
    } catch (error) {
      result = { ok: false, error: refusalNotice({ code: "refused", message: error?.message || String(error) }) };
    }
    if (this.destroyed) return;
    this.deciding = false;
    if (result?.ok) {
      delete this.notices[approvalId];
      const approval = result.approval || {};
      const state = approval.state || (decision === "deny" ? "denied" : "approved");
      const old = this.cards.find((card) => card.id === approvalId);
      if (old) this.settledCards[approvalId] = settledCard(old, state, decision, approval.decided_at);
    } else {
      this.notices[approvalId] = refusalNotice(result?.error);
    }
    this.onChange();
    await this.poll();
  }

  close() {
    this.notifyClosed();
    const active = this.activeRun();
    if (active) api.cancelRun(active.id).catch(() => {});
    this.stopPoll();
    api.unsubscribeRun().catch(() => {});
    this.reset();
    this.noticed = true;
    navigate("#/chat/main");
  }
}
