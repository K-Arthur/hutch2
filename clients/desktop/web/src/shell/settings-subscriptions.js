import { escapeHtml } from "./util.js";

function subscriptionList(catalog) {
  if (Array.isArray(catalog)) return catalog;
  if (Array.isArray(catalog?.subscriptions)) return catalog.subscriptions;
  if (Array.isArray(catalog?.subscriptions?.subscriptions)) return catalog.subscriptions.subscriptions;
  return [];
}

function planStatus(plan) {
  if (plan.method === "prohibited") return { tone: "neutral", label: "Not allowed" };
  const signedIn = Boolean(plan.status?.signed_in);
  if (plan.method === "oauth") {
    return signedIn
      ? { tone: "success", label: "Signed in" }
      : { tone: "neutral", label: "Not signed in" };
  }
  return signedIn
    ? { tone: "success", label: "Plan key connected" }
    : { tone: "neutral", label: "Not connected" };
}

function planNote(plan) {
  if (plan.method === "prohibited") return plan.reason || "Not allowed.";
  if (plan.method === "oauth") {
    return "ChatGPT sign-in is recorded by the daemon; Hutch cannot run tasks on a ChatGPT plan yet.";
  }
  return "Connect with the plan key in Provider keys above. Hutch checks the key against the plan and runs a real test call.";
}

export function renderSubscriptions(catalog, providers = []) {
  const plans = subscriptionList(catalog);
  const rows = plans
    .map((plan) => {
      const provider =
        providers.find((item) => item.id === plan.id) ||
        providers.find((item) => item.id === plan.setup_provider);
      const status = planStatus(plan);
      const connected = status.tone === "success";
      const keyPresent = Boolean(provider?.key_present);
      return `<div class="settings-subscription" data-subscription="${escapeHtml(plan.id)}" data-subscription-method="${escapeHtml(
        plan.method || "",
      )}" data-subscription-status="${connected ? "connected" : "not_connected"}" data-key-present="${
        keyPresent ? "true" : "false"
      }">
        <div>
          <strong>${escapeHtml(plan.display_name || plan.name || plan.id)}</strong>
          <span class="settings-hint">${escapeHtml(plan.plans || "")}</span>
          <span class="settings-hint">${escapeHtml(planNote(plan))}</span>
        </div>
        <hutch-badge tone="${status.tone}" label="${escapeHtml(status.label)}"></hutch-badge>
      </div>`;
    })
    .join("");
  const fallback =
    "Plan sign-in status needs the daemon engine running. OpenCode Go and Command Code connect with their plan key in Provider keys above; ChatGPT sign-in is not available as a run provider yet; Anthropic does not allow Claude plan sign-in.";
  return `<div class="settings-subscriptions" data-subscription-honest data-subscription-catalog>${
    rows || `<p class="settings-hint">${escapeHtml(fallback)}</p>`
  }</div>`;
}
