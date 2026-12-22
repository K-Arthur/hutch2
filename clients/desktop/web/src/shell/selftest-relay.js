import { assert, waitFor } from "./approvals-selftest-support.js";

function compact(text) {
  return String(text || "").replace(/\s+/g, " ").trim();
}

export async function relayTest(api, _ctx, steps) {
  window.location.hash = "#/settings/relay";
  await waitFor(() => window.location.hash === "#/settings/relay", 5000);
  const view = await waitFor(
    () => document.querySelector('[data-settings-view][data-settings-available="true"] [data-relay-tab]'),
    15000,
  );
  const account = await api.accountView().catch(() => null);
  const state = view.dataset.relayState;
  const text = compact(view.textContent);
  if (state === "stopped") {
    assert(view.dataset.relayLapsed === "true", "the stopped state is not marked as lapsed");
    assert(text.includes("Everything on your computers still works"), "the lapse banner omits what still works");
    assert(text.includes("Stopped until you renew"), "the stopped card is missing");
    assert(text.includes("Still working"), "the still-working card is missing");
    assert(text.includes("Nothing is deleted"), "the kept-local sentence is missing");
    assert(!text.includes("not built in this build"), "placeholder design copy leaked onto the surface");
    steps.push("Desktop 19b relay stopped state rendered with what stops and what keeps working");
    return {
      state,
      lapsed: true,
      banner: compact(view.querySelector("[data-relay-banner]")?.textContent),
      stopped: compact(view.querySelector("[data-relay-stopped-card]")?.textContent),
      working: compact(view.querySelector("[data-relay-working-card]")?.textContent),
      footnote: compact(view.querySelector("[data-relay-nothing-deleted]")?.textContent),
      account,
    };
  }
  assert(state === "active", `unexpected relay state ${state}`);
  assert(text.includes("Your plan"), "the plan card is missing");
  assert(text.includes("Household"), "the household card is missing");
  assert(text.includes("What goes through the relay"), "the relay contents card is missing");
  assert(!text.includes("not built in this build"), "placeholder design copy leaked onto the surface");
  steps.push("Desktop 19 relay and sharing surface rendered");
  return {
    state,
    linked: view.dataset.relayLinked === "true",
    plan: view.dataset.relayPlan || "",
    plan_card: compact(view.querySelector("[data-relay-plan-card]")?.textContent),
    household: compact(view.querySelector("[data-relay-household]")?.textContent),
    through: compact(view.querySelector("[data-relay-through]")?.textContent),
    account,
  };
}
