import { escapeHtml, icon } from "./util.js";
import { formatUsd } from "./onboarding-model.js";

function row(label, value) {
  return `<div class="onboarding-row"><span class="onboarding-row-label">${escapeHtml(
    label,
  )}</span><span class="onboarding-row-value">${escapeHtml(value || "not recorded")}</span></div>`;
}

function stepActions(nextLabel, nextData, extra = "") {
  return `<div class="onboarding-actions">
    <hutch-button kind="primary" data-${nextData}>${escapeHtml(nextLabel)}</hutch-button>
    ${extra}
  </div>`;
}

export function renderWorkspaceStep(status, options) {
  const path = status.workspace || options.default_workspace;
  return `<section class="onboarding-card" aria-labelledby="workspace-title">
    <span class="onboarding-kicker">Step 2</span>
    <h2 class="onboarding-title" id="workspace-title">Choose the folder Hutch works in</h2>
    <p class="onboarding-copy">This folder is the boundary. Reads inside it are allowed; writes and deletes inside it still park for your approval. Anything outside is denied unless you add it to an allowlist later. Spending caps still apply.</p>
    <div class="onboarding-field">
      <label class="onboarding-label" for="workspace-path">Workspace folder</label>
      <div class="onboarding-inline">
        <input class="onboarding-input" id="workspace-path" data-workspace-path value="${escapeHtml(path)}" spellcheck="false">
        <hutch-button kind="secondary" data-workspace-choose>Choose folder</hutch-button>
      </div>
      <p class="onboarding-hint">The default is <code>${escapeHtml(options.default_workspace)}</code>. You can change it later in Settings.</p>
    </div>
    <div class="onboarding-policy">
      <p><strong>What the choice means:</strong> the policy engine judges every read, write and delete against this folder. The folder is not uploaded anywhere.</p>
      ${row("Folder", path)}
      ${row("Writes", "ask once per action unless you approve a class")}
      ${row("Outside the folder", "denied unless allowlisted; cannot be widened by a skill")}
    </div>
    <div class="onboarding-error" data-onboarding-error role="alert" hidden></div>
    ${stepActions("Use this workspace", "onboarding-workspace-next")}
  </section>`;
}

export function renderPermissionsStep(status) {
  const permissions = status.permissions || {};
  const rows = (permissions.minimum_set || [])
    .map(
      (item) => `<div class="permission-row" data-permission-id="${escapeHtml(item.id)}" data-permission-state="${escapeHtml(
        item.state,
      )}">
        <div class="permission-state" aria-hidden="true">${icon(item.state === "granted" ? "check" : "info", "sm")}</div>
        <div class="permission-main">
          <span class="permission-name">${escapeHtml(item.name)}</span>
          <span class="permission-explanation">${escapeHtml(item.explanation)}</span>
          <span class="permission-no"><strong>If no:</strong> ${escapeHtml(item.if_no)}</span>
        </div>
        <span class="permission-word">${escapeHtml(item.state)}</span>
      </div>`,
    )
    .join("");
  const notRequested = (permissions.not_requested || []).join(", ");
  return `<section class="onboarding-card" aria-labelledby="permissions-title">
    <span class="onboarding-kicker">Step 3</span>
    <h2 class="onboarding-title" id="permissions-title">Permissions, at the moment they are needed</h2>
    <p class="onboarding-copy">The first run needs the folder you chose and the provider you picked. It does not need screen recording, accessibility, full disk access or automation, so Hutch does not ask for them.</p>
    <div class="permission-table">${rows}</div>
    <div class="onboarding-policy">
      <p><strong>How this platform asks:</strong> ${escapeHtml(permissions.mechanism || "The platform mechanism is not available.")}</p>
      <p><strong>Not requested up front:</strong> ${escapeHtml(notRequested || "nothing else")}.</p>
      <p class="onboarding-hint">Platform: ${escapeHtml(permissions.platform || "unknown")} · tested on this machine: ${
        permissions.tested_here ? "yes" : "no — built but not verified here"
      }.</p>
    </div>
    ${stepActions("Continue to the practice approval", "onboarding-permissions-next")}
  </section>`;
}

export function renderPracticeStep(status, practice) {
  const decision = status.practice_decision;
  const active = practice?.active;
  const detail = practice?.practice || {};
  let body;
  if (decision) {
    body = `<div class="onboarding-connected" data-practice-decided="${escapeHtml(decision)}">
      <hutch-badge state="ready" label="Practice decided"></hutch-badge>
      <p>You chose <strong>${escapeHtml(decision.replace("_", " "))}</strong>. The approval queue, policy decision and transcript records are stored in the isolated practice store.</p>
      ${detail.records?.length ? `<p class="onboarding-hint">Store records: ${escapeHtml(detail.records.join(", "))}</p>` : ""}
      <p class="onboarding-hint">Practice store: <code>${escapeHtml(detail.store || status.practice_run_id || "the practice folder")}</code></p>
    </div>`;
  } else if (active) {
    body = `<div class="onboarding-connected">
      <hutch-badge state="waiting" label="Practice approval waiting"></hutch-badge>
      <p>The practice run parked through the real policy and approval lifecycle. Open the inbox to decide it. The card is marked Practice; nothing in it touches your real work.</p>
      <a class="onboarding-link" href="#/approvals?practice=1" data-practice-open>Open the practice approval in the inbox</a>
      ${detail.run_id ? `<p class="onboarding-hint">Practice run: <code>${escapeHtml(detail.run_id)}</code></p>` : ""}
    </div>`;
  } else {
    body = `<p class="onboarding-copy">Before the first real task, you meet one practice approval. A practice run proposes a write in a temporary practice folder; the real policy engine parks it, the real approval queue stores it, and you decide it in the real inbox. The action source is a scripted practice action, not a model.</p>
    <div class="onboarding-policy">
      ${row("What parks", "write practice.txt in the practice folder")}
      ${row("What decides it", "The live approval decision route, same as a real run")}
      ${row("Where it is stored", "a separate practice transcript; never your real history")}
      ${row("Real work", "none — the practice folder is isolated")}
    </div>
    <div class="onboarding-error" data-onboarding-error role="alert" hidden></div>
    <div class="onboarding-actions">
      <hutch-button kind="primary" data-practice-start>Start the practice approval</hutch-button>
      <hutch-button kind="secondary" data-practice-refresh>Refresh status</hutch-button>
    </div>`;
  }
  const next = decision
    ? stepActions("Continue to the first real run", "onboarding-practice-next")
    : "";
  return `<section class="onboarding-card" aria-labelledby="practice-title">
    <span class="onboarding-kicker">Step 4</span>
    <h2 class="onboarding-title" id="practice-title">Practice approval</h2>
    ${body}
    ${next}
  </section>`;
}

function firstRunOutcome(result) {
  if (!result) return "";
  const detail = result.detail || {};
  const run = detail.run || {};
  const content = (detail.events || [])
    .filter((event) => event.type === "run.ended")
    .map((event) => event.payload?.content || "")
    .join("");
  const cost = run.cost?.known ? formatUsd(run.cost.amount_usd) : "unknown";
  if (result.completed) {
    return `<div class="onboarding-connected" data-first-run-result="completed">
      <hutch-badge state="ready" label="First run complete"></hutch-badge>
      <p>The run finished through the provider and its records are in the transcript store.</p>
      ${row("Run", result.run_id)}
      ${row("Cost", cost)}
      ${row("Provider / model", `${run.provider || "?"} / ${run.model || "?"}`)}
      ${content ? `<p class="onboarding-output">${escapeHtml(content.slice(0, 700))}</p>` : ""}
      <a class="onboarding-link" href="#/runs/${encodeURIComponent(result.run_id)}">Open the receipt and replay</a>
      <div class="onboarding-actions">
        <hutch-button kind="primary" data-onboarding-finish>Open Hutch</hutch-button>
      </div>
    </div>`;
  }
  return `<div class="onboarding-error" data-first-run-result="failed" role="alert">
    The first run ended <strong>${escapeHtml(run.state || "failed")}</strong>${run.stop_reason ? ` (${escapeHtml(run.stop_reason)})` : ""}.
    Its records are in the store. <a href="#/runs/${encodeURIComponent(result.run_id || "")}">Open the receipt</a> or try again.
  </div>`;
}

export function renderFirstRunStep(status, options, ui) {
  const result = ui.firstRun;
  return `<section class="onboarding-card" aria-labelledby="first-run-title">
    <span class="onboarding-kicker">Step 5</span>
    <h2 class="onboarding-title" id="first-run-title">Your first real task</h2>
    <p class="onboarding-copy">This sends one real prompt through ${escapeHtml(
      status.provider || "your provider",
    )} and ${escapeHtml(status.model || "your model")}. It creates the same run records as any other task.</p>
    ${firstRunOutcome(result)}
    ${!result?.completed ? `<div class="onboarding-field">
      <label class="onboarding-label" for="first-run-prompt">Prompt</label>
      <textarea class="onboarding-input onboarding-textarea" id="first-run-prompt" data-first-run-prompt rows="3">${escapeHtml(
        options.first_run_prompt || "Open the workspace and tell me what you can help with.",
      )}</textarea>
      <p class="onboarding-hint">The engine starts on this step. If it fails, the error is shown here and in the run record, never rounded up.</p>
    </div>
    <div class="onboarding-error" data-onboarding-error role="alert" hidden></div>
    <div class="onboarding-actions">
      <hutch-button kind="primary" data-first-run ${ui.busy ? "loading disabled" : ""}>Start the first run</hutch-button>
    </div>` : ""}
  </section>`;
}

export function renderCompleteStep(status, options) {
  return `<section class="onboarding-card" aria-labelledby="complete-title">
    <span class="onboarding-kicker">Setup complete</span>
    <h2 class="onboarding-title" id="complete-title">Hutch is ready</h2>
    <p class="onboarding-copy">A provider is connected, a workspace is chosen, the minimum permission set is granted, the practice approval is decided, and a real run is in the store.</p>
    <div class="onboarding-policy">
      ${row("Provider / model", `${status.provider || "?"} / ${status.model || "?"}`)}
      ${row("Workspace", status.workspace || "?")}
      ${row("Practice decision", status.practice_decision || "?")}
      ${row("Test call run", status.test_run_id || "?")}
    </div>
    <div class="onboarding-actions">
      <hutch-button kind="primary" data-onboarding-finish>Open Hutch</hutch-button>
      <hutch-button kind="secondary" data-onboarding-settings>Open Settings</hutch-button>
    </div>
  </section>`;
}
