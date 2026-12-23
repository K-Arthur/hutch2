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
    if (!signedIn) return { tone: "neutral", label: "Not signed in" };
    const email = plan.status?.email ? ` as ${plan.status.email}` : "";
    return { tone: "success", label: `Signed in${email}` };
  }
  return signedIn
    ? { tone: "success", label: "Plan key connected" }
    : { tone: "neutral", label: "Not connected" };
}

function planNote(plan) {
  if (plan.method === "prohibited") return plan.reason || "Not allowed.";
  if (plan.method === "oauth") {
    return "Sign-in runs in your browser through the daemon's PKCE flow and is stored by the daemon. Hutch cannot run tasks on a ChatGPT plan yet; use an API key or local model for runs.";
  }
  return "Connect with the plan key in Provider keys above. Hutch checks the key against the plan and runs a real test call.";
}

function attemptHtml(plan, attempt) {
  if (!attempt) return "";
  if (attempt.status === "pending") {
    return `<span class="settings-hint" data-subscription-attempt="pending">Waiting for the browser callback (expires ${escapeHtml(
      new Date(Number(attempt.expires_at) * 1000).toLocaleTimeString(),
    )}).</span>`;
  }
  if (["failed", "expired", "cancelled"].includes(attempt.status)) {
    return `<span class="settings-status error" data-subscription-attempt="${escapeHtml(
      attempt.status,
    )}">Sign-in ${escapeHtml(attempt.status)}${attempt.error ? `: ${escapeHtml(attempt.error)}` : "."}</span>`;
  }
  return "";
}

function planActions(plan, status, ui) {
  if (plan.method === "prohibited") return "";
  if (plan.method !== "oauth") return "";
  const busy = ui.busy?.subscription === plan.id;
  const attempt = ui.subscriptionAttempts?.[plan.id];
  if (attempt?.status === "pending") {
    return `<div class="settings-actions">
      <hutch-button kind="secondary" size="sm" data-subscription-cancel-sign-in="${escapeHtml(
        plan.id,
      )}" ${busy ? "loading disabled" : ""}>Cancel sign-in</hutch-button>
    </div>`;
  }
  if (status.tone === "success") {
    return `<div class="settings-actions">
      <hutch-button kind="secondary" size="sm" data-subscription-sign-out="${escapeHtml(
        plan.id,
      )}" ${busy ? "loading disabled" : ""}>Sign out</hutch-button>
    </div>`;
  }
  return `<div class="settings-actions">
    <hutch-button kind="secondary" size="sm" data-subscription-sign-in="${escapeHtml(
      plan.id,
    )}" ${busy ? "loading disabled" : ""}>Sign in with ChatGPT</hutch-button>
  </div>`;
}

export function renderSubscriptions(catalog, providers = [], ui = {}) {
  const plans = subscriptionList(catalog);
  const rows = plans
    .map((plan) => {
      const status = planStatus(plan);
      const connected = status.tone === "success";
      const provider =
        providers.find((item) => item.id === plan.id) ||
        providers.find((item) => item.id === plan.setup_provider);
      const keyPresent = Boolean(provider?.key_present);
      const attempt = ui.subscriptionAttempts?.[plan.id];
      return `<div class="settings-subscription" data-subscription="${escapeHtml(plan.id)}" data-subscription-method="${escapeHtml(
        plan.method || "",
      )}" data-subscription-status="${connected ? "connected" : "not_connected"}" data-key-present="${
        keyPresent ? "true" : "false"
      }">
        <div>
          <strong>${escapeHtml(plan.display_name || plan.name || plan.id)}</strong>
          <span class="settings-hint">${escapeHtml(plan.plans || "")}</span>
          <span class="settings-hint">${escapeHtml(planNote(plan))}</span>
          ${attemptHtml(plan, attempt)}
        </div>
        <div class="settings-subscription-side">
          <hutch-badge tone="${status.tone}" label="${escapeHtml(status.label)}"></hutch-badge>
          ${planActions(plan, status, ui)}
        </div>
      </div>`;
    })
    .join("");
  const fallback =
    "Plan sign-in status needs the daemon engine running. OpenCode Go and Command Code connect with their plan key in Provider keys above; ChatGPT sign-in is not available as a run provider yet; Anthropic does not allow Claude plan sign-in.";
  return `<div class="settings-subscriptions" data-subscription-honest data-subscription-catalog>${
    rows || `<p class="settings-hint">${escapeHtml(fallback)}</p>`
  }</div>`;
}
