import { assert, clickDecision, wait, waitFor } from "./approvals-selftest-support.js";

function clickHost(selector) {
  const host = document.querySelector(selector);
  assert(host, `no control at ${selector}`);
  const inner = host.shadowRoot?.querySelector("button");
  if (inner) inner.click();
  else host.click();
}

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await waitFor(() => window.location.hash === hash, 5000);
  await wait(150);
  // These selftests drive the full setup steps, which the quick start offers
  // behind "Set things up myself".
  if (hash === "#/onboarding" && document.querySelector("[data-quick-advanced]")) {
    document.querySelector("[data-quick-advanced]").click();
    await waitFor(() => document.querySelector("[data-onboarding-view][data-step]"), 10000);
  }
}

async function waitStep(step, timeout = 90000) {
  return waitFor(
    () => document.querySelector(`[data-onboarding-view][data-step="${step}"]`),
    timeout,
  );
}

async function fillProvider(api, data) {
  const provider = data.provider_id || "openrouter";
  const select = document.querySelector("[data-provider-select]");
  if (select && select.value !== provider) {
    select.value = provider;
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await wait(350);
  }
  const model = document.querySelector("[data-provider-model]");
  if (model && data.provider_model) model.value = data.provider_model;
  const key = document.querySelector("[data-provider-key]");
  assert(key, "the key input is missing");
  key.value = data.provider_key;
  assert(key.value.length > 0, "the provider key was not supplied to the selftest");
}

async function practiceRecord(api, runId) {
  const view = await api.practiceStatus();
  const detail = view?.practice || {};
  return {
    run_id: runId,
    approval_id: detail.approval_id,
    decision: detail.decision,
    records: detail.records || [],
    run_state: detail.run_state,
    store: detail.store,
    workspace: detail.workspace,
  };
}

export async function onboardingTest(api, ctx, steps) {
  const data = await api.selftestData();
  assert(data.provider_key, "HUTCH_SELFTEST_PROVIDER_KEY is required for the onboarding selftest");
  assert(data.workspace, "HUTCH_SELFTEST_WORKSPACE is required for the onboarding selftest");
  await goto("#/onboarding");
  await waitStep(1);
  steps.push("onboarding route opened at the first step");

  await fillProvider(api, data);
  clickHost("[data-connect-key]");
  const connectOutcome = await waitFor(() => {
    if (document.querySelector('[data-onboarding-view][data-step="2"]')) return { step: 2 };
    const error = document.querySelector(".form-error, [data-onboarding-error]:not([hidden])");
    if (error) return { error: error.textContent.trim() };
    return null;
  }, 120000).catch((error) => ({
    error: `${error.message} (busy=${document.getElementById("shell-main")?.dataset.onboardingBusy}; view=${Boolean(
      document.querySelector("[data-onboarding-view]"),
    )}; keyLength=${document.querySelector("[data-provider-key]")?.value.length ?? "absent"}; title=${document.title})`,
  }));
  assert(connectOutcome.step === 2, `the provider did not connect: ${connectOutcome.error || "no detail"}`);
  await waitStep(2, 120000);
  const connected = await api.onboardingStatus();
  assert(connected.connected, "the provider did not report connected");
  assert(connected.test_run_id, "the connection has no real test-run id");
  assert(!document.documentElement.outerHTML.includes(data.provider_key), "the key leaked into the DOM");
  steps.push("own key stored and proven by a real test call");

  const workspace = document.querySelector("[data-workspace-path]");
  assert(workspace, "the workspace field is missing");
  workspace.value = data.workspace;
  clickHost("[data-onboarding-workspace-next]");
  await waitStep(3);
  const policy = await api.onboardingStatus();
  assert(policy.workspace, "the workspace was not written to policy");
  steps.push("workspace chosen and written to policy.json");

  const permissionRows = document.querySelectorAll("[data-permission-id]");
  assert(permissionRows.length >= 2, "the minimum permission set was not rendered");
  const permissionText = document.querySelector(".permission-table")?.textContent || "";
  assert(permissionText.includes("Workspace folder access"), "workspace permission is missing");
  assert(permissionText.includes("Provider network use"), "network permission is missing");
  assert(!permissionText.includes("Screen Recording is requested"), "the first run asked for an unneeded permission");
  clickHost("[data-onboarding-permissions-next]");
  await waitStep(4);
  steps.push("permissions shown in context with only the minimum set");

  clickHost("[data-practice-start]");
  await waitFor(
    () => document.querySelector("[data-practice-banner]") && document.querySelector("[data-approval-card]"),
    120000,
  );
  const practiceView = await api.approvalsView(true);
  const card = practiceView.cards?.find((item) => item.state === "pending");
  assert(card, "the practice approval did not park");
  const practiceHost = document.querySelector(`[data-approval-card="${card.id}"]`);
  assert(practiceHost, "the practice card is not in the inbox");
  assert(
    practiceHost.querySelector("[data-practice-tag]") || practiceHost.textContent.includes("Practice"),
    "the practice card does not state that it is practice",
  );
  clickDecision(card.id, "approve_once");
  await waitFor(
    async () => {
      const view = await api.approvalsView(true).catch(() => null);
      return view?.cards?.some((item) => item.id === card.id && item.state === "approved");
    },
    30000,
  );
  await waitFor(
    async () => {
      const view = await api.practiceStatus().catch(() => null);
      const records = view?.practice?.records || [];
      return records.includes("tool.executed") && records.includes("run.ended");
    },
    30000,
  );
  const practice = await practiceRecord(api, card.run_id);
  assert(practice.decision, "the practice decision was not recorded");
  assert(practice.records.includes("approval.requested"), "practice store has no approval.requested");
  assert(practice.records.includes("approval.decided"), "practice store has no approval.decided");
  assert(practice.records.includes("tool.executed"), "practice store has no tool.executed");
  await goto("#/onboarding");
  await waitStep(4);
  await waitFor(() => document.querySelector("[data-practice-decided]"), 30000);
  clickHost("[data-onboarding-practice-next]");
  await waitStep(5);
  steps.push("practice approval parked, shown in the inbox and decided in the store");

  clickHost("[data-first-run]");
  await waitFor(
    () =>
      document.querySelector('[data-first-run-result="completed"]') ||
      document.querySelector('[data-first-run-result="failed"]'),
    300000,
  );
  assert(
    document.querySelector('[data-first-run-result="completed"]'),
    "the first real run did not complete",
  );
  const outcome = ctx.state.onboardingUi?.firstRun;
  assert(outcome?.completed, "the first-run result is not complete");
  const run = outcome.detail?.run || {};
  assert(run.state === "completed", `the first run state is ${run.state}`);
  const ended = (outcome.detail?.events || []).find((event) => event.type === "run.ended");
  const content = ended?.payload?.content || "";
  assert(content.trim().length > 0, "the first run produced no answer");
  const final = await api.onboardingStatus();
  assert(final.state === "complete", "setup did not reach complete");
  const stored = await api.runDetail(outcome.run_id);
  assert(stored.run?.terminal === true, "the first run is not terminal in the store");
  steps.push("first real run completed through the provider and is in the transcript store");

  return {
    provider: connected.provider,
    model: connected.model,
    test_run_id: connected.test_run_id,
    workspace: policy.workspace,
    key_in_dom: document.documentElement.outerHTML.includes(data.provider_key),
    permissions: {
      rows: permissionRows.length,
      platform: final.permissions?.platform,
      tested_here: final.permissions?.tested_here,
    },
    practice,
    first_run: {
      run_id: outcome.run_id,
      state: run.state,
      stop_reason: run.stop_reason,
      cost: run.cost,
      content_chars: content.length,
      content_excerpt: content.slice(0, 240),
    },
    setup_state: final.state,
  };
}

export async function onboardingSkipTest(api, ctx, steps) {
  await goto("#/onboarding");
  await waitStep(1);
  clickHost("[data-onboarding-skip]");
  await waitFor(() => document.querySelector("[data-setup-banner]"), 10000);
  const status = await api.onboardingStatus();
  assert(status.state === "skipped", `the skip state is ${status.state}`);
  assert(status.connected === false, "the skip state claims a provider is connected");
  const banner = document.querySelector("[data-setup-banner]")?.textContent || "";
  assert(banner.includes("Setup was skipped"), "the skipped banner is not present");
  assert(banner.includes("runs cannot start"), "the skipped banner does not state what cannot run");
  steps.push("skip state persisted with a visible, honest banner");
  return {
    state: status.state,
    connected: status.connected,
    workspace: status.workspace,
    banner,
  };
}

export async function onboardingLocalTest(api, ctx, steps) {
  await goto("#/onboarding");
  await waitStep(1);
  clickHost('[data-onboarding-path="local"]');
  await waitFor(() => document.querySelector('[data-path-panel="local"]'), 10000);
  const input = document.querySelector("[data-local-model-input]");
  assert(input, "the local model input is missing");
  input.value = "qwen2.5:0.5b";
  clickHost("[data-local-size]");
  await waitFor(() => document.querySelector("[data-local-size-value]"), 60000);
  const size = document.querySelector("[data-local-size-value]").textContent.trim();
  assert(/(MB|GB)/.test(size), `the download size is not stated before download: ${size}`);
  const download = document.querySelector("[data-local-download]");
  assert(download, "the download control is missing after the size is stated");
  const downloadLabel = download.textContent.replace(/\s+/g, " ").trim();
  assert(downloadLabel.includes(size.split(" · ").pop()), "the download button does not repeat the stated size");
  steps.push(`local model size stated before download: ${size}`);

  clickHost('[data-onboarding-path="subscription"]');
  await waitFor(() => document.querySelector('[data-path-panel="subscription"]'), 10000);
  const subscription = document.querySelector('[data-path-panel="subscription"]')?.textContent || "";
  assert(document.querySelector('[data-subscription="claude"][data-subscription-method="prohibited"]'), "the Claude plan is not shown as not allowed");
  assert(document.querySelector('[data-subscription="chatgpt"]'), "the ChatGPT plan is not shown");
  assert(document.querySelector('[data-onboarding-plan="opencode-go"]'), "the OpenCode Go plan key is not offered");
  assert(!document.querySelector('[data-onboarding-plan="chatgpt"]'), "ChatGPT is offered as if it could run tasks");
  assert(subscription.includes("cannot run tasks"), "the subscription path does not say which plans cannot run tasks");
  assert(document.querySelector('[data-subscription="chatgpt"] hutch-badge[label="Cannot run tasks yet"]'), "the ChatGPT plan is not marked as unable to run tasks");
  steps.push("subscription path lists the daemon plans and says which can run tasks");

  clickHost('[data-onboarding-path="local"]');
  await waitFor(() => document.querySelector('[data-path-panel="local"]'), 10000);
  clickHost("[data-detect-local]");
  await waitFor(() => document.querySelector('[data-local-provider="ollama"] [data-local-use]'), 30000);
  const use = document.querySelector('[data-local-provider="ollama"] [data-local-use]');
  const localModel = use.dataset.localModel;
  clickHost('[data-local-provider="ollama"] [data-local-use]');
  await waitStep(2, 60000);
  const localStatus = await api.onboardingStatus();
  assert(localStatus.connected, "the local model did not connect");
  assert(localStatus.provider === "ollama", `the local provider is ${localStatus.provider}`);
  steps.push(`local model detected and connected through the router: ${localModel}`);

  return {
    size,
    download_label: downloadLabel,
    subscription: subscription.replace(/\s+/g, " ").trim(),
    local_connected: localStatus.connected,
    local_provider: localStatus.provider,
    local_model: localModel,
    local_test_run: localStatus.test_run_id,
  };
}
