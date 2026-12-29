const DELAY = 50;

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 15000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = await check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error("Timed out waiting for the connection screen.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function compact(text) {
  return String(text || "").replace(/\s+/g, " ").trim();
}

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await waitFor(() => window.location.hash === hash, 5000);
  await wait(180);
  if (hash === "#/onboarding" && document.querySelector("[data-quick-advanced]")) {
    document.querySelector("[data-quick-advanced]").click();
    await waitFor(() => document.querySelector("[data-onboarding-view][data-step]"), 10000);
  }
}

function clickHost(selector) {
  const host = document.querySelector(selector);
  assert(host, `no control at ${selector}`);
  const inner = host.shadowRoot?.querySelector("button");
  if (inner) inner.click();
  else host.click();
}

async function waitOnboardingStep(step, timeout = 90000) {
  return waitFor(
    () => document.querySelector(`[data-onboarding-view][data-step="${step}"]`),
    timeout,
  );
}

export async function retryConnectTest(api, _ctx, steps) {
  await goto("#/chat/main");
  const banner = await waitFor(
    () => document.querySelector('[data-connection-banner][data-connection="disconnected"]'),
    10000,
  );
  assert(banner, "the disconnected banner is missing");
  const retry = banner.querySelector('[data-action="daemon-retry"]');
  assert(retry, "the Retry connection control is missing");
  steps.push("disconnected banner shown with Retry");
  retry.click();
  const connected = await waitFor(
    () => {
      const badge = document.querySelector("[data-engine-badge]");
      return badge?.dataset.engineConnection === "connected" ? badge : null;
    },
    30000,
  );
  assert(connected, "Retry did not attach to the live daemon");
  assert(!document.querySelector("[data-connection-banner]"), "connection banner stayed after Retry connected");
  const live = await api.daemonStatus();
  assert(live.connection === "connected" && live.channel === true, `daemon status is ${JSON.stringify(live)}`);
  steps.push(`Retry started the local daemon and transitioned to connected (${connected.dataset.daemonState})`);
  return { connection: live.connection, state: live.state };
}

export async function onboardingLocalConnectTest(api, _ctx, steps) {
  await goto("#/onboarding");
  await waitOnboardingStep(1);
  clickHost('[data-onboarding-path="local"]');
  await waitFor(() => document.querySelector('[data-path-panel="local"]'), 10000);
  clickHost("[data-detect-local]");
  await waitFor(() => document.querySelector('[data-local-provider="ollama"] [data-local-use]'), 30000);
  const use = document.querySelector('[data-local-provider="ollama"] [data-local-use]');
  const localModel = use.dataset.localModel;
  clickHost('[data-local-provider="ollama"] [data-local-use]');
  await waitOnboardingStep(2, 60000);
  const status = await api.onboardingStatus();
  assert(status.connected, "the local model did not report connected");
  assert(status.provider === "ollama", `the local provider is ${status.provider}`);
  assert(status.test_run_id, "the live daemon connect did not record a test run");
  steps.push(`local model connected through the live daemon and validated: ${localModel}`);
  return {
    provider: status.provider,
    model: status.model,
    test_run_id: status.test_run_id,
    local_model: localModel,
  };
}

export async function subscriptionsTest(api, _ctx, steps) {
  await goto("#/settings");
  await waitFor(() => document.querySelector('[data-settings-view][data-settings-available="true"]'), 15000);
  await waitFor(() => document.querySelector('[data-subscription="chatgpt"]'), 15000);
  const button = await waitFor(
    () => document.querySelector('[data-subscription="chatgpt"] [data-subscription-sign-in="chatgpt"]'),
    10000,
  );
  button.click();
  const attempt = await waitFor(
    () => document.querySelector('[data-subscription="chatgpt"] [data-subscription-attempt="pending"]'),
    20000,
  );
  assert(compact(attempt.textContent).includes("Waiting for the browser callback"), "no pending attempt shown");
  const notice = compact(document.querySelector("[data-settings-providers-notice]")?.textContent);
  assert(notice.includes("could not open"), `browser notice was "${notice}"`);
  assert(notice.includes("https://auth.openai.com/"), "the authorize URL was not shown");
  const live = await api.subscriptionStatus("chatgpt");
  assert(live?.status?.signed_in === false, "chatgpt claimed signed in before the callback");
  assert(live?.sign_in?.status === "pending", `daemon attempt status is ${live?.sign_in?.status}`);
  steps.push("ChatGPT sign-in opened a real daemon PKCE attempt and exposed the authorize URL");
  await waitFor(
    () => document.querySelector('[data-subscription="chatgpt"] [data-subscription-cancel-sign-in="chatgpt"]'),
    10000,
  );
  document.querySelector('[data-subscription="chatgpt"] [data-subscription-cancel-sign-in="chatgpt"]').click();
  await waitFor(
    () => compact(document.querySelector("[data-settings-providers-notice]")?.textContent).includes("Cancelled"),
    15000,
  );
  const cancelled = await api.subscriptionStatus("chatgpt");
  assert(cancelled?.sign_in?.status === "cancelled", `cancel status is ${cancelled?.sign_in?.status}`);
  steps.push("cancelling the sign-in stopped the daemon attempt and showed the result");
  return {
    authorize_host: "auth.openai.com",
    pending_seen: true,
    cancelled: cancelled.sign_in.status,
    signed_in: cancelled.status.signed_in,
  };
}

export async function invalidKeyTest(api, _ctx, steps) {
  await goto("#/settings");
  await waitFor(() => document.querySelector('[data-settings-view][data-settings-available="true"]'), 15000);
  const input = await waitFor(() => document.querySelector('[data-settings-key-input="openrouter"]'), 15000);
  assert(input, "the provider key input is missing");
  input.value = "two words";
  const save = document.querySelector('[data-settings-save-key="openrouter"]');
  assert(save, "the save key control is missing");
  save.click();
  const notice = await waitFor(() => {
    const node = document.querySelector("[data-settings-providers-notice]");
    const text = compact(node?.textContent);
    return text.includes("failed") ? text : null;
  }, 30000);
  assert(notice.includes("invalid_key") || notice.includes("whitespace"), `failure notice was "${notice}"`);
  const view = await api.settingsView();
  const provider = (view.providers || []).find((item) => item.id === "openrouter");
  assert(provider && provider.key_present === false, "an invalid key was stored or shown present");
  assert(!document.documentElement.outerHTML.includes("two words"), "the rejected key leaked into the DOM");
  steps.push("an invalid provider key was rejected by the live daemon through Settings and not persisted");
  return { notice, key_present: provider.key_present, configured: provider.configured };
}
