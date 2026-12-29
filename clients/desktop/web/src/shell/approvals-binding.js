import { permissionDialogHtml } from "./approval-permission-dialog.js";
import { standingRuleFor } from "./approval-format.js";

function closePermissionDialog(restoreFocus) {
  const dialog = document.querySelector("[data-permission-dialog]");
  if (dialog) dialog.remove();
  if (restoreFocus) restoreFocus.focus?.();
}

export function openApprovalScopeDialog(card, trigger, onDecision) {
  openPermissionDialog(card, trigger, onDecision);
}

function openPermissionDialog(card, trigger, onDecision) {
  closePermissionDialog(null);
  const host = document.createElement("div");
  host.innerHTML = permissionDialogHtml(card);
  const dialog = host.firstElementChild;
  document.body.appendChild(dialog);
  const first = dialog.querySelector("[data-dialog-decision]");
  first?.focus();
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog || event.target.closest("[data-dialog-close]")) {
      closePermissionDialog(trigger);
      return;
    }
    const choice = event.composedPath().find((node) => node?.dataset?.dialogDecision);
    if (!choice) return;
    const decision = choice.dataset.dialogDecision;
    closePermissionDialog(trigger);
    onDecision(decision, decision === "approve_class" ? standingRuleFor(card) : null);
  });
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closePermissionDialog(trigger);
    }
  });
}

export function bindApprovals(main, ctx) {
  const view = main.querySelector("[data-approvals-view]");
  if (!view) return;
  const practice = ctx.route.query.get("practice") === "1";
  const inFlight = new Set();
  const cards = () => ctx.data?.approvals?.cards || [];
  const applyDecision = async (approvalId, decision, standingRule = null) => {
    if (!approvalId || !decision || inFlight.has(approvalId)) return;
    if (decision === "approve_class" && !standingRule) return;
    inFlight.add(approvalId);
    try {
      const result = await ctx.api.decideApprovalResult(
        approvalId,
        decision,
        practice,
        standingRule,
      );
      const notices = (ctx.state.approvalNotices ||= {});
      if (result?.ok) {
        delete notices[approvalId];
      } else {
        const error = result?.error || {};
        notices[approvalId] = {
          code: error.code || "refused",
          message: error.message || "The decision was refused.",
        };
      }
      await ctx.refreshRoute();
      const card = main.querySelector(`[data-approval-card="${CSS.escape(approvalId)}"]`);
      card?.focus?.({ preventScroll: false });
    } catch (error) {
      ctx.showError(error);
    } finally {
      inFlight.delete(approvalId);
    }
  };
  const decide = (approvalId, decision, trigger) => {
    if (decision === "approve_class") {
      const card = cards().find((item) => item.id === approvalId);
      if (card) {
        openPermissionDialog(card, trigger, (choice, rule) =>
          applyDecision(approvalId, choice, rule),
        );
      }
      return;
    }
    applyDecision(approvalId, decision);
  };
  view.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const batch = path.find((node) => node?.dataset?.batchSetting);
    if (batch) {
      if (inFlight.has("__batch__")) return;
      inFlight.add("__batch__");
      try {
        await ctx.api.setApprovalSettings(batch.dataset.batchSetting === "on");
        ctx.state.approvalNotices = {};
        await ctx.refreshRoute();
      } catch (error) {
        ctx.showError(error);
      } finally {
        inFlight.delete("__batch__");
      }
      return;
    }
    const full = path.find((node) => node?.dataset && "showFull" in node.dataset);
    if (full) {
      const panel = full.closest(".approval-panel") || view;
      const preview = panel.querySelector("[data-preview-full]");
      const more = panel.querySelector("[data-preview-more]");
      const expanded = full.getAttribute("aria-expanded") === "true";
      full.setAttribute("aria-expanded", String(!expanded));
      full.textContent = expanded ? "Show full command" : "Hide full command";
      if (preview) preview.hidden = expanded;
      if (more) more.hidden = !expanded;
      return;
    }
    const retry = path.find((node) => node?.dataset?.approvalsRetry !== undefined);
    if (retry) {
      await ctx.refreshRoute();
      return;
    }
    const grant = path.find((node) => node?.dataset?.grantEnd !== undefined);
    if (grant) {
      if (inFlight.has("__grant__")) return;
      inFlight.add("__grant__");
      try {
        await ctx.api.abcRequest(
          "POST",
          `/v1/computer/grants/${encodeURIComponent(grant.dataset.grantEnd)}/end`,
          {},
        );
        await ctx.refreshRoute();
      } catch (error) {
        ctx.showError(error);
      } finally {
        inFlight.delete("__grant__");
      }
      return;
    }
    const target = path.find((node) => node?.dataset?.decision);
    if (target) {
      const card = path.find((node) => node?.dataset?.approvalCard);
      const id = card?.dataset?.approvalCard || ctx.route.query.get("approval") || "";
      decide(id, target.dataset.decision, target);
    }
  });
  view.addEventListener("hutch-approval", async (event) => {
    const { approvalId, decision } = event.detail || {};
    decide(approvalId, decision, null);
  });
  const focused = view.querySelector('[data-approval-card][data-focused="true"]');
  if (focused) focused.scrollIntoView({ block: "start" });
}
