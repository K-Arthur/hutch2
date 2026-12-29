import { escapeHtml } from "./util.js";
import { buildTimeline, costLabel, short, stateOf } from "./run-timeline.js";
import { approvalCardHtml } from "./approval-view.js";

const RELOAD_COPY =
  "Nothing typed here is saved, remembered, or shown in your chat list, search, the morning brief or Feed. After a reload or reconnect there is nothing to restore.";

function optionTag(value, label, selected, placeholder = false) {
  const extra = selected ? " selected" : "";
  const disabled = placeholder ? " disabled" : "";
  return `<option value="${escapeHtml(value)}"${extra}${disabled}>${escapeHtml(label)}</option>`;
}

function providerOptions(options, selected) {
  const providers = options?.providers || [];
  const rows = providers.map((provider) =>
    optionTag(provider.id, `${provider.name} (${provider.id})`, provider.id === selected),
  );
  return optionTag("", "Choose a provider", !selected, true) + rows.join("");
}

function modelOptions(options, providerId, selected) {
  const provider = (options?.providers || []).find((item) => item.id === providerId);
  const rows = (provider?.models || []).map((model) =>
    optionTag(model.id, model.name && model.name !== model.id ? `${model.name} (${model.id})` : model.id, model.id === selected),
  );
  return optionTag("", "Choose a model", !selected, true) + rows.join("");
}

function pickerHtml(state) {
  const disabled = state.busy || state.previewState === "loading" ? " disabled" : "";
  const providers = state.options?.providers || [];
  const note = state.optionsError
    ? `<p class="private-error" role="alert" data-private-options-error>${escapeHtml(state.optionsError)}</p>`
    : "";
  const empty = !state.optionsError && state.options?.available && providers.length === 0
    ? `<p class="private-note" data-private-no-providers>No AI service is set up yet. <a href="#/onboarding">Set one up</a> first.</p>`
    : "";
  return `<div class="private-picker" data-private-picker>
    <label class="private-field">
      <span class="private-field-label">Provider</span>
      <select class="private-select" data-private-provider${disabled}>${providerOptions(
        state.options,
        state.selectedProvider,
      )}</select>
    </label>
    <label class="private-field">
      <span class="private-field-label">Model</span>
      <select class="private-select" data-private-model${disabled || !state.selectedProvider ? " disabled" : ""}>${modelOptions(
        state.options,
        state.selectedProvider,
        state.selectedModel,
      )}</select>
    </label>
    ${note}${empty}
  </div>`;
}

function previewBody(state) {
  if (state.previewState === "loading") {
    return `<div class="private-model-status" data-private-model-loading role="status">Reading the model preview from the daemon (GET /v1/private/model) before anything can be sent.</div>`;
  }
  if (state.previewError) {
    const error = state.previewError;
    const code = error.code || "preview_failed";
    const message = error.message || "The daemon returned no model preview.";
    if (code === "private_model_required") {
      return `<div class="private-model-error" data-private-model-error data-code="${escapeHtml(code)}" role="alert">
        <strong>Choose a model first.</strong>
        <p>A private run needs a model pinned before it can start. Pick an AI service and a model below. No default is chosen for you, and nothing is ever sent as a saved run instead.</p>
        <details class="private-code"><summary>Technical details</summary>${escapeHtml(code)}: ${escapeHtml(message)}</details>
      </div>`;
    }
    return `<div class="private-model-error" data-private-model-error data-code="${escapeHtml(code)}" role="alert">
      <strong>Hutch couldn't check which AI would see this chat.</strong>
      <p>Hutch won't send anything until it can show you that. Set up an AI service first, or try again.</p>
      <details class="private-code"><summary>Technical details</summary>${escapeHtml(code)}: ${escapeHtml(message)}</details>
    </div>`;
  }
  const preview = state.preview;
  if (!preview) {
    return `<div class="private-model-status" data-private-model-idle>Hutch shows which AI sees this chat before you can send.</div>`;
  }
  const local = preview.local === true && preview.fully_private === true;
  const head = `<div class="private-model-head">
    <hutch-badge state="${local ? "finished" : "waiting"}" label="${escapeHtml(local ? "Local, fully private" : `Cloud, not private from ${preview.provider_name}`)}"></hutch-badge>
    <span class="private-model-name" data-private-model-name>${escapeHtml(preview.model)}</span>
    <span class="private-model-provider" data-private-provider-name>${escapeHtml(preview.provider_name)} (${escapeHtml(preview.provider)})</span>
  </div>`;
  const localBlock = local
    ? `<div class="private-local" data-private-local-note role="note">
        <strong>Fully private: this model runs on this computer.</strong>
        <p>${escapeHtml(preview.local_option || "A model on this computer is the only fully private option.")}</p>
      </div>`
    : "";
  const warning = !local
    ? `<div class="private-warning" data-private-warning role="alert">
        <strong>Not private from ${escapeHtml(preview.provider_name)}</strong>
        <p>${escapeHtml(preview.warning || `This private chat sends your messages to ${preview.provider_name}. Hutch saves nothing, reads no memory and syncs nothing, but ${preview.provider_name} sees the conversation.`)}</p>
        <p class="private-note">${escapeHtml(preview.local_option || "A model on this computer is the only fully private option.")}</p>
      </div>`
    : "";
  return `${head}${warning}${localBlock}
    <p class="private-note" data-private-hutch-rule>Private from Hutch: nothing saved, no memory, no phone sync. Only the run's cost record remains, as budget ticks with no content.</p>`;
}

export function renderPrivateModelPanel(state) {
  return `<section class="private-model-panel" data-private-model-panel data-state="${escapeHtml(
    state.previewState || "idle",
  )}" data-local="${state.preview ? String(state.preview.local === true) : "false"}" aria-label="Private model and warning">
    <div class="private-model-copy">${previewBody(state)}</div>
    ${pickerHtml(state)}
  </section>`;
}

function timelineItem(item, assistant, active) {
  if (item.kind === "user") {
    return `<hutch-bubble kind="user"><span class="bubble-text">${escapeHtml(item.text)}</span></hutch-bubble>`;
  }
  if (item.kind === "assistant") {
    return `<hutch-bubble kind="assistant" author="${escapeHtml(assistant.name || "Hutch")}" resident="${escapeHtml(
      assistant.resident || "capsule",
    )}" state="${active ? "working" : "idle"}"><span class="bubble-text${
      item.streaming ? " streaming" : ""
    }" data-private-streaming="${item.streaming ? "true" : "false"}">${escapeHtml(item.text)}</span></hutch-bubble>`;
  }
  if (item.kind === "tool") {
    return `<hutch-tool-card data-tool-call-id="${escapeHtml(item.id)}" data-tool-name="${escapeHtml(
      item.name,
    )}" tool="${escapeHtml(item.name)}" status="${escapeHtml(item.status)}" command="${escapeHtml(
      short(item.command),
    )}" args="${escapeHtml(short(JSON.stringify(item.args || {})))}" output="${escapeHtml(
      short(item.output),
    )}" approval="${escapeHtml(item.approval)}"${
      String(item.output || "").length > 4000 ? " output-truncated" : ""
    }></hutch-tool-card>`;
  }
  return `<hutch-bubble kind="record" data-system-event="${escapeHtml(item.event || "system")}"><span class="bubble-text">${escapeHtml(
    item.text,
  )}</span></hutch-bubble>`;
}

function runHead(run, status, active) {
  const model = [run.model, run.provider].filter(Boolean).join(" · ") || "Model unknown";
  const cost = costLabel(run.cost);
  return `<div class="private-run-head">
    <hutch-badge state="${status.badge}" label="${escapeHtml(status.label)}"></hutch-badge>
    <span class="private-run-model">${escapeHtml(model)}</span>
    <span class="private-run-cost" data-private-cost>Cost so far: ${escapeHtml(cost)}</span>
    <span class="run-spacer"></span>
    ${active ? `<button class="row-action" type="button" data-action="private-stop-run">Stop run</button>` : ""}
  </div>`;
}

function endLine(status) {
  if (status.state === "stopped") return "Stopped by you. The live view keeps what was shown; nothing was saved.";
  if (status.state === "interrupted") return "The engine stopped unexpectedly. This private run is interrupted and nothing is restored later.";
  if (status.state === "failed") return "The private run failed. Nothing was saved.";
  return "Finished. Nothing from this private chat was saved; only its cost record remains.";
}

export function renderPrivateThread(state) {
  const { run, prompt, records, assistant, streamNotice, runError } = state;
  if (!run && !prompt) {
    return `<div class="private-empty" data-private-empty>
      <h2>Private, not saved</h2>
      <p>${escapeHtml(RELOAD_COPY)}</p>
      <p class="private-note" data-private-reload-note>A reload or reconnect starts this screen empty: live private events are memory-only and no transcript exists to restore.</p>
    </div>`;
  }
  const status = stateOf(run, false);
  const terminal = Boolean(run?.terminal);
  const active = Boolean(run) && !terminal;
  const items = buildTimeline({
    prompt: run?.prompt || prompt || "",
    records,
    toolCalls: [],
    terminal,
    waiting: status.state === "waiting",
    rawOnly: true,
  });
  const content = items
    .map((item) => `<article class="private-step">${timelineItem(item, assistant, active)}</article>`)
    .join("");
  const notices = [
    streamNotice ? `<p class="private-notice" data-private-stream-notice role="status">${escapeHtml(streamNotice)}</p>` : "",
    runError ? `<p class="private-error" data-private-run-error role="alert">${escapeHtml(runError)}</p>` : "",
  ].join("");
  return `<section class="private-run" data-private-run data-private-run-id="${escapeHtml(
    run?.id || "",
  )}" data-private-run-state="${escapeHtml(status.state)}" data-private-terminal="${String(terminal)}">
    ${run ? runHead(run, status, active) : ""}
    ${notices}
    <div class="private-thread-items" data-private-thread role="log" aria-label="Private conversation" aria-live="off">${content}</div>
    ${terminal ? `<p class="private-run-end" data-private-run-end>${escapeHtml(endLine(status))}</p>` : ""}
  </section>`;
}

function noticeText(notice) {
  if (!notice) return "";
  return `Refused (${notice.code || "refused"}): ${notice.message || "The decision was refused."} The approval stays pending.`;
}

export function renderPrivateApprovals(cards, notices = {}) {
  if (!cards?.length) return "";
  const body = cards
    .map((card) => {
      const text = noticeText(notices[card.id]);
      return `<div class="private-approval-wrap" data-private-approval="${escapeHtml(
        card.id,
      )}">${approvalCardHtml(card, text, false, false, true)}</div>`;
    })
    .join("");
  const pending = cards.filter((card) => card.state === "pending").length;
  const heading = pending ? "Needs you" : "Decision";
  const note = pending
    ? `<p class="private-note" data-private-approval-note>Approvals work as normal here. Approve class is refused in a private chat because a standing rule would outlive the run; approval content is dropped when the run ends.</p>`
    : "";
  return `<section class="private-approvals" data-private-approvals data-count="${cards.length}" aria-label="Private approvals">
    <div class="private-approvals-head"><span class="panel-title">${escapeHtml(heading)}</span><span class="needs-count">${cards.length}</span></div>
    ${note}${body}
  </section>`;
}

export function problemText(error) {
  if (!error) return "The request failed.";
  const code = error.code ? `${error.code}: ` : "";
  return `${code}${error.message || "The daemon refused the request."}`;
}
