import { assert, wait, waitFor } from "./approvals-selftest-support.js";

async function openSettings() {
  if (window.location.hash !== "#/settings") window.location.hash = "#/settings";
  await waitFor(() => window.location.hash === "#/settings", 5000);
  return waitFor(
    () => document.querySelector('[data-settings-view][data-settings-available="true"]'),
    15000,
  );
}

function compact(text) {
  return String(text || "").replace(/\s+/g, " ").trim();
}

function readPermissions() {
  const section = document.querySelector("[data-settings-permissions]");
  assert(section, "the permission list section is missing");
  return {
    intro: compact(section.querySelector("[data-permissions-intro]")?.textContent),
    tiers: [...section.querySelectorAll("[data-permission-tier]")].map((node) => ({
      id: node.dataset.permissionTier,
      term: node.dataset.term,
      detail: node.dataset.detail,
      text: compact(node.textContent),
    })),
    barred: compact(section.querySelector("[data-permission-barred]")?.textContent),
    barred_classes: (section.querySelector("[data-permission-barred]")?.dataset.barredClasses || "")
      .split(",")
      .filter(Boolean),
    thread_reply: compact(section.querySelector("[data-permission-thread-reply]")?.textContent),
    intent_checker: compact(section.querySelector("[data-permission-intent-checker]")?.textContent),
    batching: compact(section.querySelector("[data-permission-batching]")?.textContent),
  };
}

function parseList(value) {
  try {
    const parsed = JSON.parse(value || "[]");
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function readMemory() {
  const section = document.querySelector("[data-settings-memory]");
  assert(section, "the Memory section is missing");
  const about = section.querySelector("[data-about-you]");
  const privateChat = section.querySelector("[data-private-chat]");
  return {
    intro: compact(section.querySelector(".settings-section-copy")?.textContent),
    about_you: {
      relative: about?.dataset.relative || "",
      path: about?.dataset.path || "",
      exists: about?.dataset.exists === "true",
    },
    bots: [...section.querySelectorAll("[data-memory-bot]")].map((node) => ({
      bot_id: node.dataset.memoryBot,
      bot_name: node.dataset.botName,
      configured: node.dataset.configured === "true",
      relative: node.dataset.memoryPath,
      exists: node.dataset.memoryExists === "true",
      shared_with: parseList(node.dataset.sharedWith),
      readers: parseList(node.dataset.readers),
      text: compact(node.textContent),
    })),
    private_chat: {
      rule: privateChat?.dataset.privateChatRule || "",
      text: compact(privateChat?.textContent),
    },
  };
}

function compareMemory(dom, view) {
  const memory = view.memory;
  assert(memory?.available === true, "settings view memory is unavailable");
  assert(dom.about_you.relative === memory.about_you.relative, "About You path differs from the store");
  assert(dom.about_you.exists === memory.about_you.exists, "About You presence differs from the store");
  assert(dom.bots.length === memory.bots.length, "memory bot count differs from the store");
  for (const expected of memory.bots) {
    const actual = dom.bots.find((bot) => bot.bot_id === expected.bot_id);
    assert(actual, `memory bot ${expected.bot_id} missing from the rendered section`);
    assert(
      JSON.stringify(actual.shared_with) === JSON.stringify(expected.shared_with),
      `memory bot ${expected.bot_id} shared_with differs from the store`,
    );
    assert(
      JSON.stringify(actual.readers) === JSON.stringify(expected.readers),
      `memory bot ${expected.bot_id} readers differ from the store`,
    );
    assert(actual.relative === expected.relative, `memory bot ${expected.bot_id} path differs`);
    assert(actual.exists === expected.exists, `memory bot ${expected.bot_id} file presence differs`);
  }
  assert(dom.private_chat.rule === memory.private_chat.rule, "private chat rule differs from the store view");
}

async function runExport(api) {
  const button = await waitFor(() => document.querySelector('[data-action="export-everything"]'), 8000);
  button.click();
  const result = await waitFor(() => {
    const error = document.querySelector("[data-export-error]");
    if (error) return { error: compact(error.textContent) };
    const node = document.querySelector("[data-export-result]");
    return node ? node : null;
  }, 30000);
  assert(!result.error, `export failed: ${result.error}`);
  return {
    path: result.dataset.exportPath,
    count: Number(result.dataset.exportCount || 0),
    files: compact(result.querySelector("[data-export-files]")?.textContent),
  };
}

export async function settingsTest(api, ctx, steps) {
  await openSettings();
  const subscriptions = document.querySelector("[data-subscription-catalog]");
  assert(subscriptions, "the settings subscription catalog is missing");
  const subscriptionText = compact(subscriptions.textContent);
  assert(!subscriptionText.includes("Needs a daemon route"), "settings still says a subscription needs a daemon route");
  assert(subscriptionText.includes("OpenCode Go"), "settings does not name OpenCode Go");
  assert(subscriptionText.includes("Command Code"), "settings does not name Command Code");
  const permissions = readPermissions();
  assert(permissions.tiers.length === 4, "the permission list does not have four tiers");
  steps.push("settings, permission list and Memory section rendered");
  const memory = readMemory();
  const view = await api.settingsView();
  compareMemory(memory, view);
  steps.push(`memory section matches the store for ${memory.bots.length} assistants grant by grant`);
  const exported = await runExport(api);
  steps.push(`export written to ${exported.path} with ${exported.count} files`);
  return {
    permissions,
    memory,
    view_memory: view.memory,
    export: exported,
    data_location: view.data_location,
    keychain_service: view.keychain_service,
    delete_confirmation: view.delete_confirmation,
  };
}

export async function settingsDeleteTest(api, ctx, steps) {
  await openSettings();
  const before = await api.settingsView();
  const button = await waitFor(() => document.querySelector('[data-action="delete-everything"]'), 8000);
  assert(button.hasAttribute("disabled"), "delete everything is enabled before the confirmation phrase");
  let wrong = "";
  try {
    await api.deleteEverything("delete everything");
  } catch (error) {
    wrong = error?.message || String(error);
  }
  assert(wrong.includes("DELETE EVERYTHING"), `wrong confirmation was not refused: ${wrong}`);
  const afterWrong = await api.settingsView();
  assert(
    afterWrong.memory.about_you.exists === before.memory.about_you.exists,
    "wrong confirmation deleted memory",
  );
  assert(
    afterWrong.providers.some((provider) => provider.key_present),
    "wrong confirmation removed a key",
  );
  steps.push("delete everything refused a wrong confirmation and left the stores intact");
  const phrase = before.delete_confirmation;
  const input = document.querySelector("[data-delete-confirm-input]");
  assert(input, "the delete confirmation input is missing");
  input.value = phrase;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await waitFor(() => !button.hasAttribute("disabled"), 5000);
  button.click();
  const result = await waitFor(() => document.querySelector("[data-delete-result]"), 30000);
  const setup = document.querySelector("[data-setup-setting-state]")?.textContent || "";
  const after = await api.settingsView();
  assert(after.memory.about_you.exists === false, "About You survived delete everything");
  assert(
    after.providers.every((provider) => provider.key_present === false),
    "a provider key survived delete everything",
  );
  assert(after.memory.bots.every((bot) => bot.shared_with.length === 0), "memory grants survived");
  steps.push("exact confirmation deleted the stores and the settings screen shows a clean state");
  return {
    wrong_error: wrong,
    refused_intact: true,
    before: {
      about_you: before.memory.about_you.exists,
      providers_with_keys: before.providers.filter((provider) => provider.key_present).map((provider) => provider.id),
    },
    deleted: {
      removed: compact(result.querySelector("[data-delete-removed]")?.textContent),
      keys_removed: compact(result.querySelector("[data-delete-keys]")?.textContent),
      setup_word: setup,
      after_about_exists: after.memory.about_you.exists,
      after_bots: after.memory.bots.map((bot) => bot.bot_id),
      after_providers: after.providers.map((provider) => ({
        id: provider.id,
        key_present: provider.key_present,
        configured: provider.configured,
      })),
    },
  };
}

export async function settingsCleanTest(api, _ctx, steps) {
  await openSettings();
  const [status, view] = await Promise.all([api.onboardingStatus(), api.settingsView()]);
  assert(status.state === "new", `setup state after delete is ${status.state}`);
  assert(status.completed === false && status.skipped === false, "setup still claims complete or skipped");
  assert(status.connected === false, "setup still claims a connected provider");
  assert(view.memory.about_you.exists === false, "About You exists after a clean start");
  assert(view.memory.bots.length === 1 && view.memory.bots[0].bot_id === "default", "bots are not clean");
  assert(
    view.providers.every((provider) => !provider.key_present && !provider.configured),
    "providers are not clean",
  );
  assert(view.data_location.exists === true, "the data folder was not recreated");
  steps.push("a fresh launch starts clean with setup new and no stores");
  return { onboarding: status.state, memory: view.memory, providers: view.providers, data_location: view.data_location };
}

function providerRow(id) {
  return document.querySelector(`[data-provider-row="${id}"]`);
}

function providerSnapshot(id) {
  const row = providerRow(id);
  return {
    status: row?.dataset.providerStatus || "",
    key_present: row?.dataset.keyPresent === "true",
    key_ref: row?.dataset.keyRef || "",
    selected: row?.dataset.selected === "true",
    text: compact(row?.textContent),
  };
}

async function waitProviderOutcome(id, expected) {
  return waitFor(() => {
    const notice = compact(document.querySelector("[data-settings-providers-notice]")?.textContent);
    const row = providerRow(id);
    if (notice.includes("failed") && expected === "failed") return { failed: notice };
    if (row?.dataset.providerStatus === expected) return { status: row.dataset.providerStatus };
    if (notice.includes("failed") && expected !== "failed") return { failed: notice };
    return null;
  }, 180000, 250);
}

async function fillAndSave(id, key, model) {
  const keyInput = document.querySelector(`[data-settings-key-input="${id}"]`);
  const modelInput = document.querySelector(`[data-settings-model-input="${id}"]`);
  assert(keyInput, `key input missing for ${id}`);
  keyInput.value = key;
  if (model && modelInput) modelInput.value = model;
  const button = document.querySelector(`[data-settings-save-key="${id}"]`);
  assert(button, `save key button missing for ${id}`);
  button.click();
  await waitFor(() => !document.querySelector("[data-settings-providers-notice]"), 5000);
}

export async function settingsKeysTest(api, ctx, steps) {
  const data = await api.selftestData();
  const key = data.provider_key;
  const provider = data.provider_id || "openrouter";
  const model = data.provider_model || "";
  assert(key, "HUTCH_SELFTEST_PROVIDER_KEY is required for the settings keys selftest");
  await openSettings();
  await waitFor(() => providerRow(provider), 10000);
  const initial = providerSnapshot(provider);
  assert(initial.key_present === false, "the fresh keychain service already reports a key");
  assert(!document.documentElement.outerHTML.includes(key), "the key leaked into the initial DOM");
  steps.push(`settings lists ${provider} by reference with no key present`);

  await fillAndSave(provider, key, model);
  const addedOutcome = await waitProviderOutcome(provider, "connected");
  assert(!addedOutcome.failed, `add key failed: ${addedOutcome.failed}`);
  const addedView = await api.settingsView();
  const addedProvider = addedView.providers.find((item) => item.id === provider);
  assert(addedProvider?.tested === true && addedProvider?.test_run_id, "add key did not record a test run");
  assert(addedProvider?.key_ref?.includes(provider), "the provider key reference is missing");
  const addedInputEmpty =
    (document.querySelector(`[data-settings-key-input="${provider}"]`)?.value || "") === "";
  assert(addedInputEmpty, "the key input was not cleared after save");
  assert(!document.documentElement.outerHTML.includes(key), "the key leaked into the DOM after add");
  const addedSnapshot = providerSnapshot(provider);
  steps.push(`added and tested the ${provider} key; status connected with a real test run`);

  const testButton = await waitFor(() => {
    const node = document.querySelector(`[data-settings-test-key="${provider}"]`);
    return node && !node.hasAttribute("disabled") ? node : null;
  }, 8000);
  testButton.click();
  const testResult = await waitFor(() => document.querySelector("[data-key-test-result]"), 120000);
  assert(testResult.dataset.keyTestResult === "passed", `standalone test call failed: ${compact(testResult.textContent)}`);
  assert(!document.documentElement.outerHTML.includes(key), "the key leaked into the DOM after test call");
  steps.push(`standalone test call succeeded: ${compact(testResult.textContent)}`);

  const invalid = "not-a-valid-provider-key";
  await fillAndSave(provider, invalid, model);
  const failed = await waitProviderOutcome(provider, "failed");
  assert(failed.failed, "an invalid replacement key was not reported as failed");
  assert(!document.documentElement.outerHTML.includes(invalid), "the rejected key leaked into the DOM");
  const invalidSnapshot = providerSnapshot(provider);
  assert(invalidSnapshot.status !== "connected", "an invalid key replacement still shows connected");
  steps.push("replace with an invalid key failed honestly and did not claim connected");

  await fillAndSave(provider, key, model);
  const replaced = await waitProviderOutcome(provider, "connected");
  assert(!replaced.failed, `valid replace failed: ${replaced.failed}`);
  assert(!document.documentElement.outerHTML.includes(key), "the key leaked into the DOM after replace");
  const replacedSnapshot = providerSnapshot(provider);
  steps.push("replace with a valid key stored it and connected again");

  const removeButton = await waitFor(() => {
    const node = document.querySelector(`[data-settings-remove-key="${provider}"]`);
    return node && !node.hasAttribute("disabled") ? node : null;
  }, 8000);
  removeButton.click();
  const removedOutcome = await waitFor(() => {
    const notice = compact(document.querySelector("[data-settings-providers-notice]")?.textContent);
    const row = providerRow(provider);
    if (row?.dataset.providerStatus === "no_key" && row.dataset.keyPresent === "false") return { notice };
    return null;
  }, 60000, 200);
  assert(removedOutcome.notice.includes("Removed the key reference"), "remove key did not report removal");
  const removedView = await api.settingsView();
  const removedProvider = removedView.providers.find((item) => item.id === provider);
  assert(removedProvider?.key_present === false && removedProvider?.configured === false, "remove key left configuration behind");
  const removedSnapshot = providerSnapshot(provider);
  steps.push("removed the provider key: keychain entry and provider configuration cleared");
  return {
    provider,
    model,
    keychain_service: (await document.querySelector("[data-settings-view]")?.dataset.keychainService) || "",
    initial,
    added: { snapshot: addedSnapshot, key_ref: addedProvider.key_ref, test_run_id: addedProvider.test_run_id },
    test_call: compact(testResult.textContent),
    invalid_replace: { snapshot: invalidSnapshot, notice: failed.failed },
    replaced: { snapshot: replacedSnapshot },
    removed: { snapshot: removedSnapshot, notice: removedOutcome.notice, view: removedProvider },
    key_in_dom: false,
  };
}
