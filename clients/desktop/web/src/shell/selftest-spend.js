import { formatCapInput, knownSubtotal, rollupKind, rollupText } from "./spend-model.js";
import {
  EXACT_RECONCILIATION_FIXTURES,
  FIXTURE_NOW,
  RECONCILIATION_FIXTURES,
} from "./spend-fixtures.js";
import { compareProviderUsage } from "./spend-reconcile.js";

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 12000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(50);
  }
  throw new Error("Timed out waiting for the spend dashboard.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function openSpend(ctx) {
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const link = await waitFor(() => document.querySelector("[data-spend-link]"));
    link.click();
    await wait(100);
    if (window.location.hash === "#/spend") break;
  }
  await waitFor(() => window.location.hash === "#/spend" && document.querySelector("[data-spend-view]"));
  return waitFor(() => {
    const screen = document.querySelector("[data-spend-view]");
    return screen?.dataset.spendAvailable === "true" ? screen : null;
  });
}

function domRows(scope) {
  return [...document.querySelectorAll(`[data-spend-group="${scope}"]`)].map((node) => ({
    scope_id: node.dataset.scopeId,
    text: node.querySelector("[data-group-total]")?.textContent.trim() || "",
    kind: node.dataset.spendKind,
    pricing_available: node.dataset.pricingAvailable === "true",
    unpriced_records: Number(node.dataset.unpricedRecords || 0),
    cost_records: Number(node.dataset.costRecords || 0),
    known_subtotal:
      node.dataset.knownSubtotal === "" || node.dataset.knownSubtotal === undefined
        ? null
        : Number(node.dataset.knownSubtotal),
  }));
}

function checkGroups(view, scope, key, steps) {
  const expected = (view[key] || []).filter((group) => Number(group.cost_records || 0) > 0);
  const actual = domRows(scope);
  assert(actual.length === expected.length, `${scope} row count ${actual.length} != ${expected.length}`);
  for (const group of expected) {
    const row = actual.find((item) => item.scope_id === String(group.scope_id));
    assert(row, `missing ${scope} row ${group.scope_id}`);
    assert(row.text === rollupText(group), `${scope} ${group.scope_id} text "${row.text}" != "${rollupText(group)}"`);
    assert(row.kind === rollupKind(group), `${scope} ${group.scope_id} kind differs`);
    assert(row.pricing_available === (group.pricing_available === true), `${scope} ${group.scope_id} pricing flag differs`);
    assert(row.unpriced_records === Number(group.unpriced_records || 0), `${scope} ${group.scope_id} unpriced count differs`);
    assert(row.cost_records === Number(group.cost_records || 0), `${scope} ${group.scope_id} cost record count differs`);
    assert(row.known_subtotal === knownSubtotal(group), `${scope} ${group.scope_id} known subtotal differs`);
  }
  if (expected.length === 0) {
    assert(document.querySelector(`[data-spend-empty="${scope}"]`), `${scope} empty grouping was not empty`);
  }
  steps.push(`${scope}: ${actual.length} grouping${actual.length === 1 ? "" : "s"} match the store view`);
  return actual;
}

async function marker(api, name, steps) {
  await wait(160);
  const result = await api.selftestMarker(name);
  if (result?.captured) steps.push(`screenshot captured: ${name}`);
}

function readCapsDom() {
  const input = {};
  for (const node of document.querySelectorAll("[data-cap-input]")) {
    input[node.dataset.capInput] = node.value;
  }
  const current = {};
  for (const node of document.querySelectorAll("[data-cap-current]")) {
    current[node.dataset.capCurrent] = node.textContent.trim();
  }
  return { input, current };
}

function checkCaps(view, screen, steps) {
  const dom = readCapsDom();
  const caps = view.caps;
  assert(caps?.available === true, "caps should be available in the S0.4 policy store");
  assert(dom.input.per_run_usd === formatCapInput(caps.caps.per_run_usd), "per-run input differs from saved cap");
  assert(dom.input.per_day_usd === formatCapInput(caps.caps.per_day_usd), "per-day input differs from saved cap");
  assert(dom.current.per_run_usd.length > 0, "per-run cap has no governed spend beside it");
  assert(dom.current.per_day_usd.length > 0, "per-day cap has no governed spend beside it");
  for (const [key, value] of Object.entries(dom.current)) {
    if (key.startsWith("class:")) assert(value.length > 0, `${key} has no governed spend beside it`);
  }
  const saved = JSON.parse(screen.dataset.savedCaps || "null");
  assert(saved && saved.per_run_usd === caps.caps.per_run_usd, "screen saved caps differ from the policy response");
  steps.push("cap inputs and governed spend are rendered beside each other");
  return dom;
}

function fixtureLogic() {
  const results = {};
  for (const fixture of RECONCILIATION_FIXTURES) {
    const result = compareProviderUsage({ ...fixture.input, now: FIXTURE_NOW });
    assert(result.status === fixture.expected, `fixture ${fixture.id} gave ${result.status}`);
    results[fixture.id] = result;
  }
  assert(results.mismatch.difference_usd !== 0, "mismatch fixture has no difference");
  assert(results.mismatch.hutch_usd !== results.mismatch.provider_usd, "mismatch fixture figures are equal");
  assert(
    results.pending.status === "pending" && results.pending.difference_usd === null,
    "unsettled fixture was not pending",
  );
  for (const fixture of EXACT_RECONCILIATION_FIXTURES) {
    const result = compareProviderUsage({ ...fixture.input, now: FIXTURE_NOW });
    assert(result.status === fixture.expected, `exact fixture ${fixture.id} gave ${result.status}`);
    assert(result.settled_by === "exact_generations", `exact fixture ${fixture.id} did not use exact records`);
    results[fixture.id] = result;
  }
  return results;
}

function fixtureDom() {
  return [...document.querySelectorAll("[data-reconcile-fixtures] [data-reconcile-row]")].map(
    (node) => ({
      id: node.dataset.reconcileId,
      status: node.dataset.reconcileStatus,
      fixture: node.dataset.fixture,
      hutch: node.querySelector("[data-reconcile-hutch]")?.textContent.trim() || "",
      provider: node.querySelector("[data-reconcile-provider]")?.textContent.trim() || "",
      difference: node.querySelector("[data-reconcile-difference]")?.textContent.trim() || "",
    }),
  );
}

function syntheticChecks() {
  const mixed = rollupText({
    cost_records: 2,
    pricing_available: false,
    spent_usd: null,
    unpriced_records: 1,
    unpriced_tokens: 40,
  });
  assert(mixed.includes("Unknown") && mixed.includes("1 unpriced record"), `mixed total was "${mixed}"`);
  assert(!mixed.includes("$0.00"), "mixed unknown total was zeroed");
  assert(rollupKind({ cost_records: 0, pricing_available: false, spent_usd: null }) === "empty", "zero records not empty");
  const emptyText = rollupText({ cost_records: 0, pricing_available: false, spent_usd: null });
  assert(emptyText === "No cost records", `empty grouping text was "${emptyText}"`);
  const unknownDay = rollupText({
    cost_records: 1,
    pricing_available: false,
    spent_usd: null,
    unpriced_records: 1,
    unpriced_tokens: 12,
  });
  assert(unknownDay.includes("Unknown") && !unknownDay.includes("$0.00"), `unpriced day was "${unknownDay}"`);
  const known = rollupText({ cost_records: 1, pricing_available: true, spent_usd: 0.00015904 });
  assert(known === "$0.00015904", `known total was "${known}"`);
  const knownMixed = rollupText({
    cost_records: 2,
    pricing_available: false,
    spent_usd: null,
    known_subtotal_usd: 0.00000005,
    unpriced_records: 1,
    unpriced_tokens: 40,
  });
  assert(
    knownMixed.includes("Unknown") &&
      knownMixed.includes("known subtotal $0.00000005") &&
      knownMixed.includes("1 unpriced record"),
    `known mixed total was "${knownMixed}"`,
  );
  assert(!knownMixed.startsWith("$"), "mixed unknown total started with a dollar figure");
  const knownUnknownDay = rollupText({
    cost_records: 2,
    pricing_available: false,
    spent_usd: null,
    known_subtotal_usd: 0.00000002,
    unpriced_records: 1,
    unpriced_tokens: 12,
  });
  assert(
    knownUnknownDay.includes("Unknown") &&
      knownUnknownDay.includes("known subtotal $0.00000002") &&
      !knownUnknownDay.startsWith("$"),
    `known unpriced day was "${knownUnknownDay}"`,
  );
  return {
    mixed,
    empty: emptyText,
    unknown_day: unknownDay,
    known,
    known_mixed: knownMixed,
    known_unknown_day: knownUnknownDay,
  };
}

async function failedEdit(screen, steps) {
  if (document.querySelector("[data-cap-input]")?.disabled) return { skipped: true };
  const input = screen.querySelector('[data-cap-input="per_run_usd"]');
  const original = input.value;
  const savedBefore = screen.dataset.savedCaps;
  input.value = "-1";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  screen.dataset.saveState = "idle";
  screen.querySelector('[data-action="save-caps"]')?.click();
  await waitFor(() => screen.dataset.saveState === "failed");
  const error = screen.querySelector("[data-cap-error]");
  assert(error && !error.hidden && error.textContent.includes("not saved"), "failed edit did not show a failure");
  const message = error.textContent;
  assert(screen.dataset.savedCaps === savedBefore, "failed edit changed the saved caps");
  input.value = original;
  error.hidden = true;
  error.textContent = "";
  const status = screen.querySelector("[data-cap-save-status]");
  if (status) status.textContent = "";
  screen.dataset.savedState = "idle";
  screen.dataset.saveState = "idle";
  steps.push("a failed cap edit is shown as failed and leaves the saved cap unchanged");
  return { error: message, saved_unchanged: true };
}

export async function spendTest(api, ctx, steps) {
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  const screen = await openSpend(ctx);
  steps.push("the sidebar spend entry opened #/spend");
  const view = await waitFor(() => (ctx.state.data?.spend?.available === true ? ctx.state.data.spend : null));
  const groups = {
    bots: checkGroups(view, "bot", "bots", steps),
    providers: checkGroups(view, "provider", "providers", steps),
    days: checkGroups(view, "day", "days", steps),
    runs: checkGroups(view, "run", "runs", steps),
  };
  const totalNode = screen.querySelector("[data-spend-total]");
  const total = {
    text: totalNode?.querySelector("[data-total-text]")?.textContent.trim() || "",
    kind: totalNode?.dataset.spendKind,
    pricing_available: totalNode?.dataset.pricingAvailable === "true",
    unpriced_records: Number(totalNode?.dataset.unpricedRecords || 0),
    cost_records: Number(totalNode?.dataset.costRecords || 0),
    known_subtotal:
      totalNode?.dataset.knownSubtotal === "" || totalNode?.dataset.knownSubtotal === undefined
        ? null
        : Number(totalNode.dataset.knownSubtotal),
  };
  assert(total.text === rollupText(view.totals), `total text "${total.text}" differs from view`);
  assert(total.known_subtotal === knownSubtotal(view.totals), "total known subtotal differs from view");
  await marker(api, "seeded", steps);
  const caps = checkCaps(view, screen, steps);
  const failed = await failedEdit(screen, steps);
  const logic = fixtureLogic();
  steps.push("fixture logic: matched, mismatch and pending all behave as specced");
  const domFixtures = fixtureDom();
  for (const fixture of RECONCILIATION_FIXTURES) {
    const row = domFixtures.find((item) => item.id === fixture.label);
    assert(row, `fixture row missing for ${fixture.id}`);
    assert(row.status === fixture.expected, `fixture row ${fixture.id} shows ${row.status}`);
    assert(row.fixture === "true", `fixture row ${fixture.id} is not labelled fixture`);
  }
  const fixtureSection = document.querySelector("[data-reconcile-fixtures]");
  assert(fixtureSection?.textContent.includes("Fixture data"), "fixture section does not name fixture data");
  assert(fixtureSection?.textContent.includes("not live"), "fixture section does not say not live");
  const liveText = document.querySelector("[data-reconcile-live]")?.textContent || "";
  const liveBadge = document.querySelector("[data-reconcile-live] hutch-badge")?.getAttribute("label") || "";
  assert(liveBadge === "Not live — fixture-proven only", `live reconciliation badge is "${liveBadge}"`);
  assert(liveText.includes("Live comparison: not live"), "live reconciliation does not say not live");
  assert(!liveText.includes("S1.7"), "live reconciliation still has the stale S1.7 label");
  assert(!liveText.includes("$"), "live reconciliation renders a simulated provider figure");
  const keyLive = document.querySelector("[data-key-limits-live]")?.textContent || "";
  assert(keyLive.includes("No per-bot provisioning keys are configured"), "key limits live area is not plainly empty");
  assert(!keyLive.includes("S1.7"), "key limits live area still has the stale S1.7 label");
  assert(!keyLive.includes("$"), "key limits live area invents a limit");
  const keyFixture = document.querySelector("[data-key-limit-fixtures]")?.textContent || "";
  assert(keyFixture.includes("Fixture data") && keyFixture.includes("keychain:"), "key-limit fixture is not labelled");
  assert(!keyFixture.includes("sk-or-"), "fixture exposes a raw key");
  const synthetic = syntheticChecks();
  steps.push("unpriced and empty totals stay truthful, never zero-filled");
  return {
    hash: window.location.hash,
    source: view.source,
    provider_grouping: view.provider_grouping,
    total,
    groups,
    raw: {
      totals: view.totals,
      runs: view.runs,
      days: view.days,
      bots: view.bots,
      providers: view.providers,
      action_classes: view.action_classes,
      caps: view.caps,
      provider_reconciliation: view.provider_reconciliation,
      provider_key_limits: view.provider_key_limits,
    },
    caps,
    caps_response: view.caps,
    failed_edit: failed,
    reconciliation: {
      logic,
      dom: domFixtures,
      live_text: liveText.trim(),
      live_badge: liveBadge,
    },
    key_limits: {
      live_text: keyLive.trim(),
      fixture_text: keyFixture.trim(),
    },
    synthetic,
  };
}

export async function spendUnavailableTest(api, ctx, steps) {
  window.location.hash = "#/spend";
  const screen = await waitFor(() => {
    const node = document.querySelector("[data-spend-view]");
    return node?.dataset.spendAvailable === "false" ? node : null;
  });
  const unavailable = screen.querySelector("[data-spend-unavailable]");
  const text = (unavailable?.textContent || "").replace(/\s+/g, " ").trim();
  assert(text.includes("Spend could not be read"), `unavailable copy: ${text}`);
  assert(text.includes("not connected") || text.includes("could not be read"), `unavailable reason: ${text}`);
  assert(!screen.querySelector("[data-spend-total]"), "unavailable spend rendered a total");
  assert(!screen.querySelector("[data-spend-group]"), "unavailable spend rendered grouping figures");
  const badge = document.querySelector("[data-engine-badge]");
  assert(
    badge && ["stopped", "crashed", "unreachable"].includes(badge.dataset.daemonState),
    `daemon badge state ${badge?.dataset.daemonState}`,
  );
  steps.push("daemon stopped showed spend unavailable with no fixture spend figures");
  return { unavailable_text: text, daemon_state: badge.dataset.daemonState, hash: window.location.hash };
}

export async function spendCapTest(api, ctx, steps) {
  const data = await api.selftestData();
  assert(
    data.spend_per_run_cap !== null && data.spend_per_run_cap !== undefined,
    "HUTCH_SELFTEST_PER_RUN_CAP is required for the spend-cap selftest",
  );
  const desired = Number(data.spend_per_run_cap);
  assert(Number.isFinite(desired) && desired >= 0, "the requested cap is not a valid number");
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  const screen = await openSpend(ctx);
  await waitFor(() => ctx.state.data?.spend?.caps?.available === true);
  const input = await waitFor(() => screen.querySelector('[data-cap-input="per_run_usd"]'));
  assert(!input.disabled, "the per-run cap input is disabled");
  const before = input.value;
  steps.push(`read the per-run cap in the screen: ${before === "" ? "no cap" : before}`);
  input.value = String(desired);
  input.dispatchEvent(new Event("input", { bubbles: true }));
  screen.dataset.saveState = "idle";
  screen.querySelector('[data-action="save-caps"]')?.click();
  await waitFor(() => screen.dataset.saveState === "saved" || screen.dataset.saveState === "failed");
  const state = screen.dataset.saveState;
  const errorText = screen.querySelector("[data-cap-error]")?.textContent || "";
  assert(state === "saved", `the cap edit failed in the screen: ${errorText}`);
  const saved = JSON.parse(screen.dataset.savedCaps || "null");
  assert(saved && saved.per_run_usd === desired, `saved per-run cap ${saved?.per_run_usd} != ${desired}`);
  assert(Number(input.value) === desired, `input shows ${input.value}, not ${desired}`);
  const status = screen.querySelector("[data-cap-save-status]")?.textContent.trim() || "";
  steps.push(`changed the per-run cap in the screen to ${input.value}: ${status}`);
  return {
    before,
    requested: desired,
    saved_cap: saved.per_run_usd,
    input_value: input.value,
    caps: saved,
    status,
    screen_state: state,
  };
}
