import { escapeHtml, icon } from "../util.js";
import {
  STEP_LABELS,
  providerById,
  providerModel,
  resolveStep,
  stepState,
} from "../onboarding-model.js";
import {
  renderCompleteStep,
  renderFirstRunStep,
  renderPermissionsStep,
  renderPracticeStep,
  renderWorkspaceStep,
} from "../onboarding-steps.js";

function stepNav(step) {
  return `<ol class="onboarding-steps" aria-label="Setup steps">${STEP_LABELS.map((item) => {
    const state = stepState(item.step, step);
    const current = state === "current" ? ' aria-current="step"' : "";
    const control = state !== "todo"
      ? `<button class="onboarding-step-button" type="button" data-onboarding-go="${item.step}"${current}>`
      : `<span class="onboarding-step-button"${current}>`;
    const close = state !== "todo" ? "</button>" : "</span>";
    return `<li class="onboarding-step" data-step-state="${state}">${control}<span class="onboarding-step-number">${item.step}</span><span class="onboarding-step-label">${escapeHtml(
      item.label,
    )}</span><span class="onboarding-step-word">${state === "done" ? "Done" : state === "current" ? "Now" : "Later"}</span>${close}</li>`;
  }).join("")}</ol>`;
}

function connectedSummary(status) {
  if (!status.connected) return "";
  return `<div class="onboarding-connected" data-onboarding-connected>
    <hutch-badge state="ready" label="Connected"></hutch-badge>
    <p><strong>${escapeHtml(status.provider)} / ${escapeHtml(status.model)}</strong> is configured and answered a real test call through the router.</p>
    <p class="onboarding-hint">Test run: <code>${escapeHtml(status.test_run_id || "not recorded")}</code>. The provider key is in the OS keychain; no key is stored in an app file.</p>
  </div>`;
}

function providerOptions(options, selected) {
  return (options.providers || [])
    .map(
      (provider) => `<option value="${escapeHtml(provider.id)}"${
        provider.id === selected ? " selected" : ""
      }>${escapeHtml(provider.name)}</option>`,
    )
    .join("");
}

function keyPath(options, status, ui) {
  const selected = ui.provider || "openrouter";
  const provider = providerById(options, selected);
  const model = ui.model || providerModel(options, selected);
  return `<div class="onboarding-path-panel" data-path-panel="key">
    <div class="onboarding-grid">
      <div class="onboarding-field">
        <label class="onboarding-label" for="onboarding-provider">Provider</label>
        <select class="onboarding-input" id="onboarding-provider" data-provider-select>${providerOptions(
          options,
          selected,
        )}</select>
        <p class="onboarding-hint" data-provider-note>${escapeHtml(provider?.note || "")}</p>
      </div>
      <div class="onboarding-field">
        <label class="onboarding-label" for="onboarding-model">Model</label>
        <input class="onboarding-input" id="onboarding-model" data-provider-model value="${escapeHtml(
          model,
        )}" spellcheck="false">
        <p class="onboarding-hint">Edit this if your account names the model differently. The record is refreshed from the provider's live metadata.</p>
      </div>
    </div>
    <div class="onboarding-field">
      <label class="onboarding-label" for="onboarding-key">Provider key</label>
      <input class="onboarding-input" id="onboarding-key" data-provider-key type="password" autocomplete="off" spellcheck="false" placeholder="Paste the key here. It goes to the OS keychain, not a file.">
      <p class="onboarding-hint">The key is passed to the keychain on this computer. It never appears in a config file, a log, a transcript or the evidence.</p>
    </div>
    ${provider?.id === "openrouter" ? `<p class="onboarding-disclosure">OpenRouter sends every request through OpenRouter's servers. That is the trade for one key and many models; direct provider keys and local models are presented as equals.</p>` : ""}
    <div class="onboarding-error" data-onboarding-error role="alert" hidden></div>
    <div class="onboarding-notice" data-onboarding-notice role="status" hidden></div>
    <div class="onboarding-actions">
      <hutch-button kind="primary" data-connect-key ${ui.busy ? "loading disabled" : ""}>Connect and test</hutch-button>
    </div>
    <p class="onboarding-hint">Connected only means a real test call succeeded. A saved key alone is not a connection.</p>
  </div>`;
}

function localModelRows(local, providerId) {
  const view = local?.[providerId];
  if (!view?.running) {
    return `<p class="onboarding-hint">${escapeHtml(
      view?.reason || `${providerId === "ollama" ? "Ollama" : "LM Studio"} is not answering on its default port.`,
    )}</p>`;
  }
  if (!view.models?.length) {
    return `<p class="onboarding-hint">${escapeHtml(
      providerId === "ollama" ? "Ollama is running, but has no models installed." : "LM Studio is running, but has no models loaded.",
    )}</p>`;
  }
  return `<div class="local-model-list" data-local-provider="${escapeHtml(providerId)}">${view.models
    .map(
      (model) => `<div class="local-model-row">
        <div class="local-model-main">
          <span class="local-model-name">${escapeHtml(model.id)}</span>
          <span class="local-model-size">${escapeHtml(model.size)}</span>
          ${model.parameter_size ? `<span class="local-model-meta">${escapeHtml(model.parameter_size)}</span>` : ""}
        </div>
        <hutch-button kind="secondary" data-local-use="${escapeHtml(providerId)}" data-local-model="${escapeHtml(
          model.id,
        )}" data-local-base="${providerId === "ollama" ? "http://127.0.0.1:11434/v1" : "http://127.0.0.1:1234/v1"}">Use this model</hutch-button>
      </div>`,
    )
    .join("")}</div>`;
}

function downloadBlock(options, ui) {
  const download = ui.download || {};
  const size = ui.size;
  const busy = download.status === "downloading";
  const ready = download.status === "downloaded";
  return `<div class="onboarding-download" data-onboarding-download data-download-status="${escapeHtml(
    download.status || "idle",
  )}">
    <h3 class="onboarding-subtitle">Download an Ollama model</h3>
    <p class="onboarding-hint">The size is read from the Ollama registry before any download starts. Nothing downloads until you press Download.</p>
    <div class="onboarding-inline">
      <input class="onboarding-input" data-local-model-input value="${escapeHtml(
        ui.localModel || "qwen2.5:0.5b",
      )}" placeholder="qwen2.5:0.5b" spellcheck="false">
      <hutch-button kind="secondary" data-local-size>Check size</hutch-button>
    </div>
    ${size ? `<p class="onboarding-size" data-local-size-value>${escapeHtml(size.model)} · ${escapeHtml(size.size)}</p>` : ""}
    ${size && !ready ? `<div class="onboarding-actions"><hutch-button kind="primary" data-local-download ${
      busy ? "loading disabled" : ""
    }>Download ${escapeHtml(size.size)}</hutch-button></div>` : ""}
    ${
      download.status
        ? `<div class="onboarding-progress-wrap" data-download-progress>
        <div class="onboarding-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${
          download.percent ?? 0
        }" aria-label="Model download"><div class="onboarding-progress-fill" style="width: ${
          download.percent ?? 0
        }%"></div></div>
        <p class="onboarding-hint" data-download-message>${escapeHtml(download.message || download.status)}</p>
      </div>`
        : ""
    }
  </div>`;
}

function localPath(options, ui) {
  const local = ui.local;
  return `<div class="onboarding-path-panel" data-path-panel="local">
    <p class="onboarding-copy">A local model runs on this computer. Nothing leaves the machine for inference. Detect an Ollama or LM Studio server, or download an Ollama model after its size is stated.</p>
    <div class="onboarding-actions">
      <hutch-button kind="secondary" data-detect-local ${ui.busy ? "loading disabled" : ""}>Detect local models</hutch-button>
    </div>
    ${local ? `<div class="onboarding-local-results">
      <h3 class="onboarding-subtitle">Ollama</h3>
      ${localModelRows(local, "ollama")}
      <h3 class="onboarding-subtitle">LM Studio</h3>
      ${localModelRows(local, "lmstudio")}
    </div>` : ""}
    ${downloadBlock(options, ui)}
    <div class="onboarding-error" data-onboarding-error role="alert" hidden></div>
    <div class="onboarding-notice" data-onboarding-notice role="status" hidden></div>
  </div>`;
}

function subscriptionPath() {
  return `<div class="onboarding-path-panel" data-path-panel="subscription">
    <p class="onboarding-copy">A subscription route would reuse an existing Claude or ChatGPT subscription instead of a metered API key. S1.7 in this build has no subscription sign-in exchange: it supports API keys and local models. We show the path rather than hide it, and we will not call it connected without a real test call.</p>
    <div class="onboarding-subscription" data-subscription="claude">
      <div><strong>Claude subscription</strong><span class="onboarding-hint">Not available in this build. Needs a daemon route.</span></div>
      <hutch-badge state="idle" label="Needs a daemon route"></hutch-badge>
    </div>
    <div class="onboarding-subscription" data-subscription="chatgpt">
      <div><strong>ChatGPT subscription</strong><span class="onboarding-hint">Not available in this build. Needs a daemon route.</span></div>
      <hutch-badge state="idle" label="Needs a daemon route"></hutch-badge>
    </div>
    <p class="onboarding-hint">Friction for Lane A: a subscription exchange and C4 auth semantics do not exist yet. Use your own key or a local model for this first run.</p>
    <div class="onboarding-actions">
      <hutch-button kind="primary" data-onboarding-path="key">Use an API key</hutch-button>
      <hutch-button kind="secondary" data-onboarding-path="local">Use a local model</hutch-button>
    </div>
  </div>`;
}

function providerStep(status, options, ui) {
  const path = ui.path || "key";
  const tabs = [
    ["key", "Your own key"],
    ["subscription", "Subscription"],
    ["local", "Local model"],
  ]
    .map(
      ([id, label]) => `<button class="onboarding-path-tab" type="button" role="tab" data-onboarding-path="${id}" aria-selected="${
        path === id
      }">${label}</button>`,
    )
    .join("");
  return `<section class="onboarding-card" aria-labelledby="provider-title">
    <span class="onboarding-kicker">Step 1</span>
    <h2 class="onboarding-title" id="provider-title">Connect a provider</h2>
    <p class="onboarding-copy">Pick one path. Hutch proves the connection with a real test call before it says connected. The key lives in the OS keychain, never in an app file.</p>
    ${connectedSummary(status)}
    <div class="onboarding-paths" role="tablist" aria-label="Connect paths">${tabs}</div>
    ${path === "key" ? keyPath(options, status, ui) : ""}
    ${path === "subscription" ? subscriptionPath() : ""}
    ${path === "local" ? localPath(options, ui) : ""}
    ${
      status.connected
        ? `<div class="onboarding-actions"><hutch-button kind="primary" data-onboarding-go="2">Continue with this provider</hutch-button></div>`
        : ""
    }
  </section>`;
}

function footer(status, step) {
  const summary = status.connected
    ? `Connected: ${status.provider} / ${status.model}`
    : status.state === "skipped"
      ? "Skipped — the shell is open, runs are not connected."
      : "Not connected yet.";
  return `<footer class="onboarding-foot">
    <div class="onboarding-foot-state"><span data-onboarding-state>${escapeHtml(summary)}</span></div>
    <div class="onboarding-foot-actions">
      ${step < 5 ? `<button class="onboarding-text-button" type="button" data-onboarding-skip>Skip setup for now</button>` : ""}
    </div>
  </footer>`;
}

export function renderOnboarding(status, options, ui = {}, practice = null) {
  const step = resolveStep(status, ui.step);
  let body;
  if (ui.firstRun) body = renderFirstRunStep(status, options, ui);
  else if (status.state === "complete") body = renderCompleteStep(status, options);
  else if (step === 2) body = renderWorkspaceStep(status, options);
  else if (step === 3) body = renderPermissionsStep(status);
  else if (step === 4) body = renderPracticeStep(status, practice);
  else if (step === 5) body = renderFirstRunStep(status, options, ui);
  else body = providerStep(status, options, ui);
  return `<div class="onboarding-view" data-onboarding-view data-step="${step}" data-onboarding-state-value="${escapeHtml(
    status.state,
  )}" data-connected="${Boolean(status.connected)}">
    <header class="onboarding-head">
      <div class="onboarding-mark" aria-hidden="true">${icon("sparkle", "md")}</div>
      <div>
        <h1 class="view-title" tabindex="-1">Set up Hutch</h1>
        <p class="view-subtitle">A short first-run path: connect a provider, choose a workspace, meet the permissions the first run needs, decide one practice approval, then run a real task.</p>
      </div>
    </header>
    ${stepNav(step)}
    <div class="onboarding-body">${body}</div>
    ${footer(status, step)}
  </div>`;
}
