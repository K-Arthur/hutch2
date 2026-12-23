import { api } from "./state.js";
import { setPrivateNotice } from "./private-notice.js";
import { SessionActions } from "./private-controller-actions.js";
import { fetchOptions, fetchPreview } from "./private-preview-flow.js";
import { problemText } from "./private-view.js";

const DOWN_STATES = new Set([
  "connecting",
  "disconnected",
  "error",
  "stopped",
  "crashed",
  "unreachable",
]);
const CLOSED_NOTICE =
  "Private chat closed. The conversation was discarded and nothing was saved. Only its cost record remains as budget ticks with no content; the spend totals include it and no private run is listed.";

function modelKey(preview) {
  return preview?.provider && preview?.model ? `${preview.provider}::${preview.model}` : "";
}

export class PrivateController extends SessionActions {
  constructor(onChange) {
    super();
    this.onChange = onChange;
    this.destroyed = false;
    this.daemon = null;
    this.options = { available: true, providers: [] };
    this.optionsError = "";
    this.approvalError = "";
    this.deciding = false;
    this.unlisten = null;
    this.listenersPromise = null;
    this.reset();
  }

  reset() {
    this.run = null;
    this.prompt = "";
    this.records = [];
    this.lastSeq = 0;
    this.cards = [];
    this.settledCards = {};
    this.notices = {};
    this.preview = null;
    this.previewError = null;
    this.previewState = "idle";
    this.previewSeq = 0;
    this.selectedProvider = "";
    this.selectedModel = "";
    this.warningShownKey = "";
    this.sending = false;
    this.runError = "";
    this.streamNotice = "";
    this.pollTimer = 0;
    this.noticed = false;
    this.lastPollKey = "";
    this.lastProblemCode = "";
  }

  attach() {
    this.destroyed = false;
    this.daemon = window.hutch?.state?.daemon || null;
    this.listenersPromise = Promise.all([
      api.onRunRecord((record) => this.onRecord(record)),
      api.onRunState((state) => this.onState(state)),
      api.onRunError((error) => this.onRunError(error)),
      api.onDaemon((view) => this.onDaemon(view)),
    ]);
    this.listenersPromise.then((fns) => {
      if (this.destroyed) fns.forEach((fn) => fn && fn());
      else this.unlisten = fns;
    });
    api.daemonStatus().then((view) => {
      if (!this.destroyed) {
        this.daemon = view;
        this.onChange();
      }
    }).catch(() => {});
    this.loadOptions();
    this.loadPreview();
  }

  detach() {
    this.destroyed = true;
    this.stopPoll();
    if (window.__hutchSkipPrivateCleanup) {
      if (this.unlisten) this.unlisten.forEach((fn) => fn && fn());
      return;
    }
    if (this.unlisten) this.unlisten.forEach((fn) => fn && fn());
    if (this.listenersPromise) {
      this.listenersPromise.then((fns) => fns.forEach((fn) => fn && fn())).catch(() => {});
    }
    const active = this.activeRun();
    if (active) api.cancelRun(active.id).catch(() => {});
    if (active || this.hasContent()) api.unsubscribeRun().catch(() => {});
    if (!this.noticed && this.hasContent()) this.notifyClosed();
  }

  hasContent() {
    return Boolean(this.run || this.prompt || this.records.length || this.cards.length || this.sending);
  }

  notifyClosed() {
    this.noticed = true;
    setPrivateNotice(CLOSED_NOTICE);
  }

  async loadOptions() {
    const { options, error } = await fetchOptions(api);
    if (this.destroyed) return;
    this.options = options;
    this.optionsError = error;
    this.onChange();
  }

  async loadPreview(provider = null, model = null) {
    const seq = ++this.previewSeq;
    this.selectedProvider = provider || "";
    this.selectedModel = model || "";
    this.preview = null;
    this.previewError = null;
    this.previewState = "loading";
    this.warningShownKey = "";
    this.onChange();
    const result = await fetchPreview(api, provider, model);
    if (seq !== this.previewSeq || this.destroyed) return;
    if (result.ok) {
      this.preview = result.preview;
      this.previewState = "ready";
      this.previewError = null;
      this.selectedProvider = result.preview.provider || "";
      this.selectedModel = result.preview.model || "";
    } else {
      this.preview = null;
      this.previewState = "error";
      this.previewError = result.error;
    }
    this.onChange();
  }

  onProviderChange(provider) {
    this.selectedProvider = provider;
    this.selectedModel = "";
    this.preview = null;
    this.previewError = null;
    this.previewState = "idle";
    this.warningShownKey = "";
    this.runError = "";
    this.onChange();
  }

  onModelChange(model) {
    if (!model || !this.selectedProvider) {
      this.selectedModel = "";
      this.preview = null;
      this.previewState = "idle";
      this.warningShownKey = "";
      this.onChange();
      return;
    }
    this.runError = "";
    this.loadPreview(this.selectedProvider, model);
  }

  daemonDown() {
    if (this.daemon?.connection && this.daemon.connection !== "connected") return true;
    return DOWN_STATES.has(this.daemon?.state || "") || this.daemon?.channel === false;
  }

  activeRun() {
    return this.run && !this.run.terminal ? this.run : null;
  }

  canSend() {
    const key = modelKey(this.preview);
    return Boolean(
      this.previewState === "ready" &&
        key &&
        key === this.warningShownKey &&
        !this.activeRun() &&
        !this.sending &&
        !this.daemonDown(),
    );
  }

  blockReason() {
    if (this.daemonDown()) return "The engine is stopped or unreachable. Nothing was sent.";
    if (this.previewState === "loading") return "The private model preview is still loading. Nothing was sent.";
    if (this.previewError) {
      return `The private model preview failed (${problemText(this.previewError)}). Sending is blocked; nothing was sent.`;
    }
    if (!this.preview) return "No private model preview is shown. Sending is blocked; nothing was sent.";
    if (this.activeRun() || this.sending) return "A private run is already active. Nothing was sent.";
    return "The private model warning has not been shown for this model choice. Nothing was sent.";
  }
}

