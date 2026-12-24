import { PrivateController } from "./private-controller.js";
import {
  renderPrivateApprovals,
  renderPrivateModelPanel,
  renderPrivateThread,
} from "./private-view.js";

function shellHtml() {
  return `<section class="private-chat" data-private-screen role="region" aria-label="Private chat, not saved">
    <header class="private-frame-head">
      <div class="private-frame-title">
        <h1 class="private-frame-heading" tabindex="-1">Private chat <span class="private-label" data-private-label>Private, not saved</span></h1>
        <p class="private-frame-copy">Live only. Nothing typed here is saved, remembered or synced, and nothing appears in chat history, search, the morning brief or Feed.</p>
      </div>
      <button class="row-action" type="button" data-action="close-private">Close private chat</button>
    </header>
    <div class="private-scroll">
      <div class="private-column">
        <div data-private-model-slot></div>
        <div data-private-thread-slot></div>
      </div>
    </div>
    <div class="private-composer-wrap">
      <div data-private-approvals-slot></div>
      <hutch-composer private disabled assistant="Hutch" resident="capsule" model="No model chosen" mode="Private" cap="cost only" placeholder="Choose a private model first"></hutch-composer>
    </div>
  </section>`;
}

class HutchPrivateChat extends HTMLElement {
  constructor() {
    super();
    this.controller = new PrivateController(() => this.render());
  }

  connectedCallback() {
    this.innerHTML = shellHtml();
    this.bindDomEvents();
    this.controller.attach();
    this.render();
  }

  disconnectedCallback() {
    this.controller.detach();
  }

  bindDomEvents() {
    this.addEventListener("click", (event) => {
      const spot = event.composedPath().find((node) => node?.dataset?.action);
      if (!spot) return;
      if (spot.dataset.action === "close-private") this.controller.close();
      else if (spot.dataset.action === "private-stop-run") this.controller.stopRun();
    });
    this.addEventListener("change", (event) => {
      const target = event.target;
      if (!(target instanceof HTMLSelectElement)) return;
      if (target.matches("[data-private-provider]")) this.controller.onProviderChange(target.value);
      else if (target.matches("[data-private-model]")) this.controller.onModelChange(target.value);
    });
    this.addEventListener("hutch-composer-send", (event) => {
      this.controller.send(event.detail?.text, (text) => this.restoreComposer(text));
    });
    this.addEventListener("hutch-approval", (event) => {
      event.stopPropagation();
      this.controller.decideApproval(event.detail);
    });
  }

  restoreComposer(text) {
    const composer = this.querySelector("hutch-composer");
    if (composer?.setText) composer.setText(text);
  }

  render() {
    if (!this.isConnected) return;
    const controller = this.controller;
    const activePrivateId = controller.activeRun()?.id || "";
    if (this.lastPrivateLiveId !== activePrivateId) {
      this.lastPrivateLiveId = activePrivateId;
      if (window.hutch?.state) window.hutch.state.privateLiveRunId = activePrivateId;
      window.hutch?.refreshTopbar?.();
    }
    const modelSlot = this.querySelector("[data-private-model-slot]");
    if (modelSlot) {
      modelSlot.innerHTML = renderPrivateModelPanel({
        previewState: controller.previewState,
        preview: controller.preview,
        previewError: controller.previewError,
        options: controller.options,
        optionsError: controller.optionsError,
        selectedProvider: controller.selectedProvider,
        selectedModel: controller.selectedModel,
        busy: Boolean(controller.activeRun() || controller.sending),
      });
      if (controller.previewState === "ready" && controller.preview) {
        const cloud = controller.preview.local !== true;
        const shown = !cloud || Boolean(modelSlot.querySelector("[data-private-warning]"));
        controller.warningShownKey = shown
          ? `${controller.preview.provider}::${controller.preview.model}`
          : "";
      } else {
        controller.warningShownKey = "";
      }
    }
    const threadSlot = this.querySelector("[data-private-thread-slot]");
    if (threadSlot) {
      threadSlot.innerHTML = renderPrivateThread({
        run: controller.run,
        prompt: controller.prompt,
        records: controller.records,
        assistant: { name: "Hutch", resident: "capsule" },
        streamNotice: controller.streamNotice,
        runError: controller.runError,
      });
    }
    const approvalsSlot = this.querySelector("[data-private-approvals-slot]");
    if (approvalsSlot) {
      approvalsSlot.innerHTML = renderPrivateApprovals(controller.cards, controller.notices);
    }
    this.renderComposer();
  }

  renderComposer() {
    const composer = this.querySelector("hutch-composer");
    if (!composer) return;
    const controller = this.controller;
    if (!controller.canSend()) composer.setAttribute("disabled", "");
    else composer.removeAttribute("disabled");
    composer.setAttribute("private", "");
    composer.setAttribute("assistant", "Hutch");
    composer.setAttribute("resident", "capsule");
    composer.setAttribute(
      "model",
      controller.preview ? `${controller.preview.provider_name} · ${controller.preview.model}` : "No model chosen",
    );
    composer.setAttribute("mode", "Private");
    composer.setAttribute("cap", "cost only");
    composer.setAttribute("placeholder", this.composerPlaceholder());
  }

  composerPlaceholder() {
    const controller = this.controller;
    if (controller.daemonDown()) return "The engine is stopped. Restart it to keep going.";
    if (controller.activeRun() || controller.sending) return "Hutch is working. Stop the run above to ask again.";
    if (controller.previewState === "loading") return "Waiting for the private model preview";
    if (controller.previewError || !controller.preview) return "Choose a private model before sending";
    return "Private message (not saved)";
  }
}

if (!customElements.get("hutch-private-chat")) {
  customElements.define("hutch-private-chat", HutchPrivateChat);
}
