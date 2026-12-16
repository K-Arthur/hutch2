import { escapeHtml, icon } from "../util.js";

export function isProposalCard(card) {
  const kind = String(card?.action_class || card?.kind || "").toLowerCase();
  const tool = String(card?.tool || "").toLowerCase();
  return kind === "skill_proposal" || tool.includes("propose_skill") || tool.includes("skill_proposal");
}

export function renderProposalCard(card, notice = "") {
  const title = card.title || "Save a skill and memory";
  const target = card.what || card.target || "SKILL.md";
  const diffText = card.preview || "";
  return `<article class="proposal-card" tabindex="0" data-approval-card="true" data-approval-id="${escapeHtml(card.id)}">
    <header class="proposal-head">
      <span class="proposal-icon">${icon("sparkle", "sm")}</span>
      <div>
        <h3 class="proposal-title">${escapeHtml(title)}</h3>
        <p class="proposal-sub">Nothing is saved until you approve.</p>
      </div>
      <hutch-badge state="needs-you" label="Needs you"></hutch-badge>
    </header>
    <div class="proposal-meta">SKILL · <span class="mono">${escapeHtml(target)}</span></div>
    <pre class="proposal-diff">${escapeHtml(diffText)}</pre>
    ${notice ? `<p class="notice" role="alert">${escapeHtml(notice)}</p>` : ""}
    <footer class="proposal-actions">
      <hutch-button kind="primary" size="md" data-proposal-decide="approve_once" data-approval-id="${escapeHtml(card.id)}">Approve</hutch-button>
      <button class="row-action" type="button" data-proposal-decide="deny" data-approval-id="${escapeHtml(card.id)}">Deny</button>
    </footer>
  </article>`;
}
